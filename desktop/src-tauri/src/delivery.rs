//! Native-only production boundary. A JS caller may request a worker, fetch
//! persisted events, recheck a native result or select an authorized output
//! token. It cannot supply file paths, hashes, decoder flags or signatures.
use super::*;
use std::collections::HashMap;
use studio_export::{media_bundle_sha256, MachineReview, MediaPlan};
use studio_jobs::FileTokenPurpose;
#[cfg(test)]
use studio_jobs::JobError;

pub(crate) fn scope<T>(req: &IpcRequest<T>) -> Option<(&str, u32, u32)> {
    let project = req.project_id.as_deref()?;
    let rev = req.base_revision?;
    let seq = req.draft_seq?;
    (req.v == IPC_PROTOCOL_VERSION
        && project::valid_id(project)
        && rev > 0
        && seq > 0
        && project::valid_id(&req.request_id))
    .then_some((project, rev, seq))
}
pub(crate) fn stale<T>() -> IpcResponse<T> {
    IpcResponse::failure(
        "REVISION_CONFLICT",
        "项目版本、草稿或任务不匹配，请重新检查制作条件。",
        false,
        None,
    )
}
pub(crate) fn unavailable<T>() -> IpcResponse<T> {
    IpcResponse::failure(
        "FULL_RENDER_UNAVAILABLE",
        "没有当前版本可核验的成片及机器检查回执，请先完成制作。",
        false,
        None,
    )
}

#[cfg(test)]
pub async fn start(
    jobs: &JobManager,
    req: IpcRequest<JobStartBody>,
) -> (IpcResponse<JobSnapshot>, Option<JobEvent>) {
    let Some((id, rev, seq)) = scope(&req) else {
        return (stale(), None);
    };
    if req.body.kind != "full_render" {
        return (
            IpcResponse::failure("UNSUPPORTED_JOB", "此任务没有可用执行器。", false, None),
            None,
        );
    }
    match jobs
        .production_preflight(&req.request_id, id, rev, seq)
        .await
    {
        Ok((snap, event)) => (IpcResponse::success(snap, Some(rev), Some(seq)), event),
        Err(JobError::StaleCandidate) => (stale(), None),
        Err(JobError::DedupConflict) => (
            IpcResponse::failure("DEDUP_CONFLICT", "请求已用于另一版本。", false, None),
            None,
        ),
        Err(_) => (
            IpcResponse::failure(
                "JOB_START_FAILED",
                "无法验证已保存的讲稿或记录任务，请检查项目与存储状态。",
                false,
                None,
            ),
            None,
        ),
    }
}

pub async fn events(
    jobs: &JobManager,
    req: IpcRequest<JobEventsBody>,
) -> IpcResponse<Vec<JobEvent>> {
    let Some((id, rev, seq)) = scope(&req) else {
        return stale();
    };
    let job = &req.body.job_id;
    let Ok(snapshot) = jobs.current_production_job(job, id, rev, seq).await else {
        return stale();
    };
    let after = req.body.after_seq;
    if after > snapshot.last_seq {
        return stale();
    }
    match jobs.events_after(job, after).await {
        Ok(events)
            if events.len() as u64 >= snapshot.last_seq - after
                && events.iter().enumerate().all(|(i, e)| {
                    e.v == IPC_PROTOCOL_VERSION
                        && e.project_id == id
                        && e.job_id == *job
                        && e.revision == rev
                        && e.seq == after + i as u64 + 1
                }) =>
        {
            IpcResponse::success(events, Some(rev), Some(seq))
        }
        _ => IpcResponse::failure("JOB_EVENTS_FAILED", "制作事件缺失或版本不符。", true, None),
    }
}

// Only the native worker may publish renders; a fresh process must rebuild or
// verify actual candidates. Project data or a webview cannot restore approvals.
#[derive(Default)]
pub struct NativeReceipts(pub(crate) Mutex<HashMap<String, Render>>);

pub(crate) struct Render {
    pub plan: MediaPlan,
    pub files: Vec<(String, PathBuf)>,
    pub probes: QcCheckInput,
    pub machine: MachineReview,
    pub primary: Option<PrimaryReviewAttestation>,
    pub opened: bool,
    pub frames: std::collections::BTreeMap<String, Vec<studio_media::native_render::ReviewPoint>>,
}
impl Render {
    pub(crate) fn check(&self, id: &str, rev: u32, seq: u32, job: &str) -> Option<QcReport> {
        let p = &self.plan;
        let q = &self.machine;
        if p.project_id != id
            || p.revision != rev
            || p.draft_seq != seq
            || p.job_id != job
            || !q.passed
            || q.unresolved_blockers != 0
            || q.receipt_id.trim().is_empty()
            || q.checked_scene_ids != p.scene_ids
            || p.scene_ids != self.probes.expected_unit_ids
            || p.course_plan_sha256 != self.probes.expected_plan_sha256
            || media_bundle_sha256(p, &self.files).ok()? != q.media_bundle_sha256
        {
            return None;
        }
        let srt = &self.files.iter().find(|(name, _)| name == "course.srt")?.1;
        if std::fs::read_to_string(srt).ok()? != self.probes.srt_content {
            return None;
        }
        run_machine_qc(&self.probes).ok()
    }

    fn deliver(
        &self,
        tokens: &FileRefRegistry,
        body: &ExportDeliverBody,
        publish: impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
    ) -> Option<ExportDeliverResult> {
        if body.qc_receipt_id != self.machine.receipt_id {
            return None;
        }
        let target = tokens
            .resolve(
                &body.output_dir_token,
                FileTokenPurpose::ExportDir,
                Some(&self.plan.project_id),
            )
            .ok()?;
        if !target.is_dir() || target.canonicalize().ok()? != target {
            return None;
        }
        let payload_bytes = self
            .files
            .iter()
            .try_fold(0u64, |n, (_, p)| n.checked_add(p.metadata().ok()?.len()))?;
        let _destination_reservation =
            crate::volume_budget::Lease::take(&target, payload_bytes.checked_add(1024 * 1024)?)
                .ok()?;
        let (target_dir, index) = studio_export::deliver_bundle_guarded(
            &ExportRequest {
                plan: self.plan.clone(),
                source_files: self.files.clone(),
                bundle_name: body.bundle_name.clone(),
                output_parent_dir: target,
                collision_policy: body.collision_policy,
                confirmed_index_sha256: body.confirmed_index_sha256.clone(),
                machine_review: self.machine.clone(),
                primary_review: self.primary.clone()?,
            },
            publish,
        )
        .ok()?;
        Some(ExportDeliverResult {
            files_verified: false,
            job_id: body.job_id.clone(),
            qc_receipt_id: body.qc_receipt_id.clone(),
            history_recorded: false,
            target_dir: target_dir.to_string_lossy().into_owned(),
            index,
        })
    }
}

pub(crate) async fn current<'a, T>(
    jobs: &JobManager,
    req: &'a IpcRequest<T>,
    job: &str,
) -> Option<(&'a str, u32, u32)> {
    let (id, rev, seq) = scope(req)?;
    let snapshot = jobs.current_production_job(job, id, rev, seq).await.ok()?;
    (snapshot.state == "succeeded" && snapshot.error_code.is_none()).then_some((id, rev, seq))
}

pub async fn recheck(
    jobs: &JobManager,
    receipts: &NativeReceipts,
    req: IpcRequest<MachineQcBody>,
) -> IpcResponse<QcReport> {
    let job = &req.body.job_id;
    let Some((id, rev, seq)) = current(jobs, &req, job).await else {
        return unavailable();
    };
    let Ok(mut guard) = receipts.0.lock() else {
        return unavailable();
    };
    let Some(render) = guard.get_mut(job) else {
        return unavailable();
    };
    render.primary = None;
    render.opened = false;
    render.machine.receipt_id = format!(
        "qc-{}-{}",
        job,
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    // Previous playback and sign-off cannot satisfy this explicit recheck.
    match render.check(id, rev, seq, job) {
        Some(report) => IpcResponse::success(report, Some(rev), Some(seq)),
        None => IpcResponse::failure(
            "QC_BLOCKED",
            "机检未通过，先修复产物与回执，再重新检查。",
            false,
            None,
        ),
    }
}

pub async fn export_guarded(
    jobs: &JobManager,
    receipts: &NativeReceipts,
    tokens: &FileRefRegistry,
    req: IpcRequest<ExportDeliverBody>,
    publish: impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
) -> IpcResponse<ExportDeliverResult> {
    let job = &req.body.job_id;
    let Some((id, rev, seq)) = current(jobs, &req, job).await else {
        return unavailable();
    };
    let Ok(mut guard) = receipts.0.lock() else {
        return unavailable();
    };
    let Some(render) = guard.get_mut(job) else {
        return unavailable();
    };
    if render.check(id, rev, seq, job).is_none() {
        render.primary = None;
        return IpcResponse::failure(
            "QC_BLOCKED",
            "产物或回执已变化，请重新检查并主审。",
            false,
            None,
        );
    }
    match render.deliver(tokens, &req.body, publish) {
        Some(result) => IpcResponse::success(result, Some(rev), Some(seq)),
        None => IpcResponse::failure(
            "EXPORT_BLOCKED",
            "无法交付，请核对最新主审、输出目录与覆盖确认。",
            false,
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request<T>(project: &str, body: T) -> IpcRequest<T> {
        IpcRequest {
            v: 1,
            request_id: "req-1".into(),
            project_id: Some(project.into()),
            base_revision: Some(1),
            draft_seq: Some(1),
            body,
        }
    }

    #[tokio::test]
    async fn real_sqlite_preflight_reports_block_and_cannot_grant_a_delivery() {
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let root = parent.join(format!(
            "studio-delivery-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&root).unwrap();
        let store = StudioStore::open(&root).await.unwrap().store;
        let jobs = JobManager::new(store.clone());
        let native = NativeReceipts::default();
        let tokens = FileRefRegistry::new();
        let draft: DraftCourse = serde_json::from_value(json!({
            "schema_version":1, "title":"合成课程", "audience":"测试", "source_sha256":"a".repeat(64), "page_count":1,
            "chapters":[{"id":1,"title":"开篇"}], "core_items":[{"id":"k1","page":1,"text":"要点"}],
            "units":[{"id":"intro","page":1,"chapter":1,"kind":"lecture","narration":"开场","core_ids":["k1"]}]
        })).unwrap();
        let project = store
            .create_project(&draft.title, &draft.source_sha256, &draft)
            .await
            .unwrap();
        let id = &project.id;
        let (answer, ev) = start(
            &jobs,
            request(
                id,
                JobStartBody {
                    kind: "full_render".into(),
                },
            ),
        )
        .await;
        let IpcResponse::Ok {
            data: job,
            revision: Some(1),
            draft_seq: Some(1),
            ..
        } = answer
        else {
            panic!("wrong lock or missing preflight")
        };
        assert_eq!(job.state, "blocked");
        let get = || {
            request(
                id,
                JobEventsBody {
                    job_id: job.job_id.clone(),
                    after_seq: 0,
                },
            )
        };
        let IpcResponse::Ok { data: stream, .. } = events(&jobs, get()).await else {
            panic!("no event")
        };
        assert_eq!(stream, vec![ev.unwrap()]);
        let qc = recheck(
            &jobs,
            &native,
            request(
                id,
                MachineQcBody {
                    job_id: job.job_id.clone(),
                },
            ),
        )
        .await;
        assert!(matches!(qc,IpcResponse::Err{error,..} if error.code=="FULL_RENDER_UNAVAILABLE"));
        let target = tokens
            .register(
                &root,
                None,
                FileTokenPurpose::ExportDir,
                Some(id.clone()),
                60,
            )
            .unwrap();
        let out = export_guarded(
            &jobs,
            &native,
            &tokens,
            request(
                id,
                ExportDeliverBody {
                    job_id: job.job_id.clone(),
                    bundle_name: "must-not-exist".into(),
                    output_dir_token: target,
                    collision_policy: CollisionPolicy::NewVersion,
                    confirmed_index_sha256: None,
                    qc_receipt_id: "forged".into(),
                },
            ),
            |a, b| std::fs::rename(a, b),
        )
        .await;
        assert!(matches!(out,IpcResponse::Err{error,..} if error.code=="FULL_RENDER_UNAVAILABLE"));
        assert!(!root.join("must-not-exist").exists());
        // A no-op save retains the existing stream; only a true content change retires it.
        assert_eq!(store.save_draft(id, 1, 1, &draft).await.unwrap(), 1);
        assert!(matches!(events(&jobs, get()).await, IpcResponse::Ok { .. }));
        let mut changed = draft.clone();
        changed.units[0].narration.push_str(" (updated)");
        assert_eq!(store.save_draft(id, 1, 1, &changed).await.unwrap(), 2);
        assert!(
            matches!(events(&jobs,get()).await,IpcResponse::Err{error,..} if error.code=="REVISION_CONFLICT")
        );
        store.pool().close().await;
        assert_eq!(root.canonicalize().unwrap(), root);
        assert_eq!(root.parent().unwrap(), parent);
        drop(jobs);
        drop(store);
        // Windows may hold the WAL handle briefly after pool.close() returns.
        for attempt in 0..=10 {
            match std::fs::remove_dir_all(&root) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if attempt < 10 && matches!(e.raw_os_error(), Some(32 | 145)) => {
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                }
                Err(e) => panic!("synthetic project cleanup failed: {e}"),
            }
        }
    }

    #[test]
    fn webview_cannot_claim_decoding_or_grant_itself_an_export() {
        let old_qc =
            json!({"job_id":"j","video_decodable":true,"expected_unit_ids":[],"srt_content":"x"});
        assert!(serde_json::from_value::<MachineQcBody>(old_qc).is_err());
        let body = json!({"job_id":"j","bundle_name":"course","output_dir_token":"t","collision_policy":"new_version","qc_receipt_id":"q1"});
        let mut forged = body.clone();
        forged["primary_review"] = json!({"approved":true});
        assert!(serde_json::from_value::<ExportDeliverBody>(forged).is_err());
        assert!(serde_json::from_value::<ExportDeliverBody>(body).is_ok());
        let mut req = IpcRequest {
            v: 1,
            request_id: "r".into(),
            project_id: Some("p".into()),
            base_revision: Some(1),
            draft_seq: Some(2),
            body: JobStartBody {
                kind: "full_render".into(),
            },
        };
        assert!(scope(&req).is_some());
        req.base_revision = None;
        assert!(scope(&req).is_none());
    }
}
