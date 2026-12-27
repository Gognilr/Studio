//! Bind native worker claims or explicit preflight-only blockers to the exact saved draft.
use super::*;
use studio_domain::{sha256_hex, validate_draft};

const BLOCKER: &str = "FULL_RENDER_UNAVAILABLE";

impl JobManager {
    pub async fn production_preflight(
        &self,
        request_id: &str,
        project_id: &str,
        revision: u32,
        draft_seq: u32,
    ) -> Result<(JobSnapshot, Option<JobEvent>), JobError> {
        self.claim_production(request_id, project_id, revision, draft_seq, false)
            .await
    }

    /// Only the native executor calls this. An initial event is returned to exactly one
    /// caller; polling, double-clicks and replay never launch a second worker.
    pub async fn queue_production(
        &self,
        request_id: &str,
        project_id: &str,
        revision: u32,
        draft_seq: u32,
    ) -> Result<(JobSnapshot, Option<JobEvent>), JobError> {
        self.claim_production(request_id, project_id, revision, draft_seq, true)
            .await
    }

    async fn claim_production(
        &self,
        request_id: &str,
        project_id: &str,
        revision: u32,
        draft_seq: u32,
        worker: bool,
    ) -> Result<(JobSnapshot, Option<JobEvent>), JobError> {
        if self.store.is_read_only()
            || request_id.trim().is_empty()
            || project_id.is_empty()
            || !project_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || revision == 0
            || draft_seq == 0
        {
            return Err(JobError::InvalidJob);
        }
        let (draft, seq) = self.store.load_verified_draft(project_id, revision).await?;
        if seq != draft_seq {
            return Err(JobError::StaleCandidate);
        }
        if validate_draft(&draft).is_err() || draft.units.is_empty() {
            return Err(JobError::InvalidJob);
        }
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        // The same revision can still receive edits. Recheck the sequence and
        // source *inside* the transaction that publishes the event.
        let plan = sqlx::query_scalar::<_, String>(
            "SELECT r.plan_sha FROM projects p
             JOIN revisions r ON p.id=r.project_id AND p.active_rev=r.rev
             WHERE p.id=?1 AND p.active_rev=?2 AND r.draft_seq=?3
               AND p.archived_at IS NULL AND p.source_sha=?4",
        )
        .bind(project_id)
        .bind(i64::from(revision))
        .bind(i64::from(seq))
        .bind(&draft.source_sha256)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(JobError::StaleCandidate)?;
        let key = format!("req:{request_id}");
        let input = sha256_hex(&serde_json::to_vec(&(
            project_id,
            revision,
            seq,
            "full_render",
            plan,
        ))?);
        let existing = sqlx::query(
            "SELECT j.id,u.input_sha FROM jobs j
             LEFT JOIN job_units u ON j.id=u.job_id AND u.stage='preflight'
               AND u.unit_id='course' AND u.attempt=j.attempt
             WHERE j.dedup_key=?1",
        )
        .bind(&key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = existing {
            if row.try_get::<Option<String>, _>("input_sha")?.as_deref() != Some(&input) {
                return Err(JobError::DedupConflict);
            }
            let id: String = row.try_get("id")?;
            tx.commit().await?;
            return Ok((self.snapshot(&id).await?, None));
        }
        if worker {
            if let Some(existing) = sqlx::query_scalar::<_, String>(
                "SELECT j.id FROM jobs j JOIN job_units u ON j.id=u.job_id AND u.stage='preflight'
                 AND u.unit_id='course' AND j.attempt=u.attempt
                 WHERE j.kind='full_render' AND j.project_id=?1 AND j.rev=?2 AND u.input_sha=?3
                 AND j.ended_at IS NULL ORDER BY j.started_at DESC LIMIT 1",
            )
            .bind(project_id)
            .bind(i64::from(revision))
            .bind(&input)
            .fetch_optional(&mut *tx)
            .await?
            {
                tx.commit().await?;
                return Ok((self.snapshot(&existing).await?, None));
            }
        }
        let status = if worker { "queued" } else { "blocked" };
        let first = if worker { "production_queued" } else { BLOCKER };
        let error = (!worker).then_some(BLOCKER);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let event = JobEvent {
            v: IPC_PROTOCOL_VERSION,
            job_id: id.clone(),
            project_id: project_id.to_owned(),
            revision,
            seq: 1,
            stage: "preflight".into(),
            status: status.into(),
            unit_id: None,
            done: 0,
            total: Some(u32::try_from(draft.units.len()).map_err(|_| JobError::InvalidJob)?),
            event: first.into(),
            at_ms: now.timestamp_millis(),
        };
        sqlx::query(
            "INSERT INTO jobs (id, project_id, rev, kind, state, attempt,
                dedup_key, last_seq, error_code, started_at, ended_at)
             VALUES (?1,?2,?3,'full_render',?7,1,?4,1,?5,?6,?8)",
        )
        .bind(&id)
        .bind(project_id)
        .bind(i64::from(revision))
        .bind(&key)
        .bind(error)
        .bind(now.to_rfc3339())
        .bind(status)
        .bind((!worker).then(|| now.to_rfc3339()))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO job_units (job_id,stage,unit_id,attempt,ord,input_sha,state,reason)
                     VALUES (?1,'preflight','course',1,?2,?3,?5,?4)",
        )
        .bind(&id)
        .bind(i64::from(seq))
        .bind(input)
        .bind(error)
        .bind(status)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO events (job_id,seq,project_id,revision,event_type,safe_payload,created_at)
                     VALUES (?1,1,?2,?3,?4,?5,?6)",
        )
        .bind(&id)
        .bind(project_id)
        .bind(i64::from(revision))
        .bind(first)
        .bind(serde_json::to_string(&event)?)
        .bind(now.to_rfc3339())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((self.snapshot(&id).await?, Some(event)))
    }

    /// Caller must own the exclusive OS production-worker lock. A dead process cannot resume
    /// a native child or retain a human signature. Close interrupted jobs with a real
    /// terminal event before accepting new work (inputs and completed units survive).
    pub async fn recover_orphaned_production(&self) -> Result<usize, JobError> {
        if self.store.is_read_only() {
            return Ok(0);
        }
        let ids = sqlx::query_scalar::<_, String>(
            "SELECT id FROM jobs WHERE kind='full_render' AND ended_at IS NULL",
        )
        .fetch_all(self.store.pool())
        .await?;
        for id in &ids {
            let events = self.events_after(id, 0).await?;
            let last = events.last();
            self.record_event(
                id,
                last.map_or("preflight", |e| e.stage.as_str()),
                "failed",
                last.and_then(|e| e.unit_id.as_deref()),
                last.map_or(0, |e| e.done),
                last.and_then(|e| e.total),
                "PRODUCTION_INTERRUPTED",
            )
            .await?;
        }
        Ok(ids.len())
    }

    /// Reopen a failed task as a history record only, never as a live worker or media receipt.
    pub async fn latest_failed_production(
        &self,
        project: &str,
        rev: u32,
        seq: u32,
    ) -> Option<JobSnapshot> {
        let id=sqlx::query_scalar::<_,String>("SELECT j.id FROM jobs j JOIN job_units u ON u.job_id=j.id AND u.stage='preflight' AND u.unit_id='course' AND u.attempt=j.attempt WHERE j.project_id=?1 AND j.rev=?2 AND j.kind='full_render' AND u.ord=?3 ORDER BY j.started_at DESC,j.rowid DESC LIMIT 1")
            .bind(project).bind(i64::from(rev)).bind(i64::from(seq)).fetch_optional(self.store.pool()).await.ok()??;
        self.current_production_job(&id, project, rev, seq)
            .await
            .ok()
            .filter(|j| j.state == "failed")
    }
    /// Reject cross-project, obsolete and same-revision-but-edited receipts.
    pub async fn current_production_job(
        &self,
        id: &str,
        project_id: &str,
        revision: u32,
        seq: u32,
    ) -> Result<JobSnapshot, JobError> {
        let (input, plan) = sqlx::query_as::<_, (String, String)>(
            "SELECT u.input_sha,r.plan_sha FROM jobs j
             JOIN projects p ON j.project_id=p.id AND j.rev=p.active_rev
             JOIN revisions r ON p.id=r.project_id AND r.rev=p.active_rev
             JOIN job_units u ON u.job_id=j.id AND u.stage='preflight'
               AND u.unit_id='course' AND u.attempt=j.attempt
             WHERE j.id=?1 AND p.id=?2 AND j.rev=?3 AND r.draft_seq=?4
               AND p.archived_at IS NULL AND j.kind='full_render'",
        )
        .bind(id)
        .bind(project_id)
        .bind(i64::from(revision))
        .bind(i64::from(seq))
        .fetch_optional(self.store.pool())
        .await?
        .ok_or(JobError::StaleCandidate)?;
        if input
            != sha256_hex(&serde_json::to_vec(&(
                project_id,
                revision,
                seq,
                "full_render",
                plan,
            ))?)
        {
            return Err(JobError::StaleCandidate);
        }
        self.snapshot(id).await
    }
}
