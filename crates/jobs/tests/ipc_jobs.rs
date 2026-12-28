use studio_domain::{
    sha256_hex, DraftChapter, DraftCoreItem, DraftCourse, DraftUnit, UnitKind, VoiceTone,
};
use studio_jobs::{
    EngineAdapter, FileRefRegistry, FileTokenPurpose, JobError, JobManager,
    ProductionEngineAdapter, TokenError,
};
use studio_store::StudioStore;
use tempfile::tempdir;

fn dummy_draft() -> DraftCourse {
    DraftCourse {
        schema_version: 1,
        title: "任务恢复测试".to_string(),
        audience: "新员工".to_string(),
        source_sha256: sha256_hex(b"pptx"),
        page_count: 1,
        chapters: vec![DraftChapter {
            id: 1,
            title: "一".to_string(),
        }],
        core_items: vec![DraftCoreItem {
            id: "c1".to_string(),
            page: 1,
            text: "要点".to_string(),
            source_id: None,
            quote: None,
        }],
        units: vec![DraftUnit {
            id: "p0001_u001".to_string(),
            page: 1,
            chapter: 1,
            kind: UnitKind::Lecture,
            narration: "测试".to_string(),
            tts_input: None,
            core_ids: vec!["c1".to_string()],
            reference: VoiceTone::Neutral,
            speed: 0.98,
            temperature: 0.85,
            pause_after_ms: 400,
            thinking_ms: 0,
            seed: 42,
            locked: false,
            question_id: None,
            card: None,
            visual: None,
        }],
        critical_phrases: vec![],
        protected_terms: vec![],
    }
}

#[tokio::test]
async fn duplicate_job_start_is_idempotent_and_payload_mismatch_conflicts() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = dummy_draft();
    let proj = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();

    let mgr = JobManager::new(store);
    let (j1, replayed1) = mgr
        .start_job("req-100", &proj.id, 1, "sample")
        .await
        .unwrap();
    assert!(!replayed1);

    // Exact replay returns same job without spawning a second run.
    let (j2, replayed2) = mgr
        .start_job("req-100", &proj.id, 1, "sample")
        .await
        .unwrap();
    assert!(replayed2);
    assert_eq!(j1.job_id, j2.job_id);

    // Same request_id with different kind returns DEDUP_CONFLICT.
    let conflict = mgr
        .start_job("req-100", &proj.id, 1, "produce")
        .await
        .unwrap_err();
    assert!(matches!(conflict, JobError::DedupConflict));

    // Monotonic seq and gap replay
    let e1 = mgr
        .record_event(
            &j1.job_id,
            "voice",
            "running",
            Some("p0001_u001"),
            1,
            Some(1),
            "unit_ready",
        )
        .await
        .unwrap();
    let e2 = mgr
        .record_event(
            &j1.job_id,
            "render",
            "succeeded",
            None,
            1,
            Some(1),
            "job_done",
        )
        .await
        .unwrap();
    assert_eq!(e1.seq, 1);
    assert_eq!(e2.seq, 2);

    let replayed_events = mgr.events_after(&j1.job_id, 1).await.unwrap();
    assert_eq!(replayed_events.len(), 1);
    assert_eq!(replayed_events[0].seq, 2);
}

#[test]
fn file_token_rejects_expired_cross_project_and_escaping_paths() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let ok_file = root.path().join("slide_001.png");
    let bad_file = outside.path().join("secret.txt");
    std::fs::write(&ok_file, b"png").unwrap();
    std::fs::write(&bad_file, b"secret").unwrap();

    let reg = FileRefRegistry::new();
    // Escaping path rejected
    let esc = reg.register(
        &bad_file,
        Some(root.path()),
        FileTokenPurpose::MediaReadOnly,
        Some("proj-a".to_string()),
        60,
    );
    assert!(matches!(esc, Err(TokenError::UnsafePath(_))));

    // Valid token enforces project scope and purpose
    let tok = reg
        .register(
            &ok_file,
            Some(root.path()),
            FileTokenPurpose::MediaReadOnly,
            Some("proj-a".to_string()),
            60,
        )
        .unwrap();
    assert!(reg
        .resolve(&tok, FileTokenPurpose::MediaReadOnly, Some("proj-a"))
        .is_ok());
    assert!(matches!(
        reg.resolve(&tok, FileTokenPurpose::MediaReadOnly, Some("proj-b")),
        Err(TokenError::ScopeMismatch)
    ));
    assert!(matches!(
        reg.resolve(&tok, FileTokenPurpose::ExportDir, Some("proj-a")),
        Err(TokenError::ScopeMismatch)
    ));

    // Expired token rejected
    let expired_tok = reg
        .register(
            &ok_file,
            Some(root.path()),
            FileTokenPurpose::MediaReadOnly,
            Some("proj-a".to_string()),
            -1,
        )
        .unwrap();
    assert!(matches!(
        reg.resolve(
            &expired_tok,
            FileTokenPurpose::MediaReadOnly,
            Some("proj-a")
        ),
        Err(TokenError::Expired)
    ));

    // Production adapter never claims fixture
    let prod = ProductionEngineAdapter;
    assert!(!prod.is_fixture());
}

#[tokio::test]
async fn production_check_is_auditable_not_a_phantom_render_and_ignores_stale_requests() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let mut draft = dummy_draft();
    let p = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let manager = JobManager::new(store.clone());
    assert!(matches!(
        manager.production_preflight("wrong", &p.id, 1, 2).await,
        Err(JobError::StaleCandidate)
    ));
    let (job, event) = manager
        .production_preflight("check", &p.id, 1, 1)
        .await
        .unwrap();
    assert_eq!(job.state, "blocked");
    assert_eq!(job.error_code.as_deref(), Some("FULL_RENDER_UNAVAILABLE"));
    let event = event.unwrap();
    assert_eq!(event.seq, job.last_seq);
    assert_eq!((event.done, event.total), (0, Some(1)));
    assert_eq!(
        manager.events_after(&job.job_id, 0).await.unwrap(),
        vec![event]
    );
    let (repeat, ev) = manager
        .production_preflight("check", &p.id, 1, 1)
        .await
        .unwrap();
    assert_eq!(repeat, job);
    assert!(ev.is_none());
    assert_eq!(
        manager
            .current_production_job(&job.job_id, &p.id, 1, 1)
            .await
            .unwrap(),
        job
    );
    assert!(manager
        .current_production_job(&job.job_id, "other", 1, 1)
        .await
        .is_err());
    assert!(matches!(
        manager
            .record_event(
                &job.job_id,
                "render",
                "succeeded",
                None,
                1,
                Some(1),
                "job_done"
            )
            .await,
        Err(JobError::Terminal)
    ));
    draft.units[0].narration = "changed".into();
    store.save_draft(&p.id, 1, 1, &draft).await.unwrap();
    for requested in [1, 2] {
        assert!(manager
            .current_production_job(&job.job_id, &p.id, 1, requested)
            .await
            .is_err());
    }
    assert!(matches!(
        manager.production_preflight("check", &p.id, 1, 2).await,
        Err(JobError::DedupConflict)
    ));
    store.fork_revision(&p.id, 1).await.unwrap();
    assert!(matches!(
        manager.production_preflight("old-rev", &p.id, 1, 2).await,
        Err(JobError::StaleCandidate)
    ));
    store.archive_project(&p.id).await.unwrap();
    assert!(manager
        .production_preflight("archived", &p.id, 2, 1)
        .await
        .is_err());
}

#[tokio::test]
async fn native_render_single_claim_revision_and_interrupted_recovery() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = dummy_draft();
    let p = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let (a, b) = tokio::join!(
        jobs.queue_production("click-a", &p.id, 1, 1),
        jobs.queue_production("click-b", &p.id, 1, 1)
    );
    let ((a, ea), (b, eb)) = (a.unwrap(), b.unwrap());
    assert_eq!(a.job_id, b.job_id);
    assert_ne!(ea.is_some(), eb.is_some());
    assert_eq!(a.state, "queued");
    jobs.record_event(&a.job_id, "input", "running", None, 0, Some(1), "preparing")
        .await
        .unwrap();
    assert_eq!(jobs.recover_orphaned_production().await.unwrap(), 1);
    assert_eq!(jobs.recover_orphaned_production().await.unwrap(), 0);
    assert_eq!(jobs.snapshot(&a.job_id).await.unwrap().state, "failed");
    let next = jobs.queue_production("retry", &p.id, 1, 1).await.unwrap().0;
    assert_ne!(next.job_id, a.job_id);
    store.save_draft(&p.id, 1, 1, &draft).await.unwrap();
    assert!(jobs
        .current_production_job(&next.job_id, &p.id, 1, 2)
        .await
        .is_err());
}

#[tokio::test]
async fn reopened_library_interrupts_old_job_and_never_promotes_old_sql_success() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = dummy_draft();
    let p = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let before = jobs
        .queue_production("before-restart", &p.id, 1, 1)
        .await
        .unwrap()
        .0;
    jobs.record_event(
        &before.job_id,
        "render",
        "running",
        None,
        1,
        Some(1),
        "unit_done",
    )
    .await
    .unwrap();
    drop(jobs);
    store.pool().close().await;
    drop(store);
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    let jobs = JobManager::new(reopened.clone());
    assert_eq!(jobs.recover_orphaned_production().await.unwrap(), 1);
    assert_eq!(jobs.recover_orphaned_production().await.unwrap(), 0);
    let interrupted = jobs.snapshot(&before.job_id).await.unwrap();
    assert_eq!(interrupted.state, "failed");
    let events = jobs.events_after(&before.job_id, 0).await.unwrap();
    assert_eq!(events.last().unwrap().event, "PRODUCTION_INTERRUPTED");
    // Replaying the old id is never a new work authorization.
    assert!(jobs
        .queue_production("before-restart", &p.id, 1, 1)
        .await
        .unwrap()
        .1
        .is_none());
    let retry = jobs
        .queue_production("after-restart", &p.id, 1, 1)
        .await
        .unwrap();
    assert!(retry.1.is_some());
    assert_ne!(retry.0.job_id, before.job_id);
    assert_eq!(retry.0.state, "queued");
}

#[tokio::test]
async fn s06_local_render_timing_window_survives_database_reopen() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = dummy_draft();
    let p = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let old = jobs
        .start_job("s06-old", &p.id, 1, "sample")
        .await
        .unwrap()
        .0;
    let cur = jobs
        .start_job("s06-now", &p.id, 1, "sample")
        .await
        .unwrap()
        .0;
    for i in 1..=23u32 {
        let unit = format!("fixture-{i}");
        let a = jobs
            .record_event(
                &old.job_id,
                "render",
                "running",
                Some(&unit),
                i - 1,
                Some(24),
                "processing_unit",
            )
            .await
            .unwrap();
        let k = if i <= 21 {
            "unit_computed"
        } else {
            "unit_reused"
        };
        let b = jobs
            .record_event(
                &old.job_id,
                "render",
                "running",
                Some(&unit),
                i,
                Some(24),
                k,
            )
            .await
            .unwrap();
        let start = i64::from(i) * 100000;
        let delta = if i == 17 { 9999 } else { i64::from(i) };
        // Controlled test clock: replace the durable timestamp, no product clock hook.
        for (e, t) in [(a, start), (b, start + delta)] {
            sqlx::query("UPDATE events SET safe_payload=json_set(safe_payload,'$.at_ms',?1),created_at=?2 WHERE job_id=?3 AND seq=?4")
                .bind(t).bind(format!("{t:012}")).bind(&old.job_id).bind(e.seq as i64).execute(store.pool()).await.unwrap();
        }
    }
    let _ = jobs
        .record_event(
            &old.job_id,
            "render",
            "running",
            Some("paused"),
            23,
            Some(24),
            "processing_unit",
        )
        .await
        .unwrap();
    let _ = jobs
        .record_event(
            &old.job_id,
            "render",
            "paused",
            Some("paused"),
            23,
            Some(24),
            "paused_at_boundary",
        )
        .await
        .unwrap();
    let _ = jobs
        .record_event(
            &old.job_id,
            "render",
            "running",
            Some("paused"),
            24,
            Some(24),
            "unit_computed",
        )
        .await
        .unwrap();
    drop(jobs);
    store.pool().close().await;
    drop(store);
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    let jobs = JobManager::new(reopened);
    let want = (2..=21i64)
        .map(|x| if x == 17 { 9999 } else { x })
        .collect::<Vec<_>>();
    assert_eq!(
        jobs.prior_render_samples(&p.id, &cur.job_id, "unit_computed")
            .await
            .unwrap(),
        want
    );
    assert_eq!(
        jobs.prior_render_samples(&p.id, &cur.job_id, "unit_reused")
            .await
            .unwrap(),
        vec![22, 23]
    );
    assert!(jobs
        .prior_render_samples("other-project", &cur.job_id, "unit_computed")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn terminal_write_failure_retains_exact_job_until_receipt_recovers() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let d = dummy_draft();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let (j, first) = jobs.queue_production("start", &p.id, 1, 1).await.unwrap();
    assert!(first.is_some());
    jobs.record_event(
        &j.job_id,
        "render",
        "running",
        None,
        0,
        Some(1),
        "rendering",
    )
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER fixture_fail_terminal BEFORE UPDATE ON jobs WHEN NEW.ended_at IS NOT NULL BEGIN SELECT RAISE(ABORT,'fictional disk fault'); END").execute(store.pool()).await.unwrap();
    let pending = AtomicBool::new(false);
    let observe = async {
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        let (same, claim) = jobs.queue_production("repeat", &p.id, 1, 1).await.unwrap();
        assert_eq!(same.job_id, j.job_id);
        assert!(claim.is_none());
        assert_eq!(same.state, "running");
        eprintln!(
            "fixture id={} while_write_denied={} seq={} fresh_launch=false pending={}",
            same.job_id,
            same.state,
            same.last_seq,
            pending.load(Ordering::Acquire)
        );
        sqlx::query("DROP TRIGGER fixture_fail_terminal")
            .execute(store.pool())
            .await
            .unwrap();
    };
    let (end, _) = tokio::join!(
        jobs.finish_worker(
            &j.job_id,
            "render",
            "cancelled",
            None,
            0,
            Some(1),
            "cancelled_at_boundary",
            &pending
        ),
        observe
    );
    let end = end.expect("original worker must not disappear on a transient terminal write fault");
    assert_eq!((end.seq, end.status.as_str()), (3, "cancelled"));
    assert_eq!(jobs.events_after(&j.job_id, 2).await.unwrap().len(), 1);
    eprintln!(
        "fixture id={} recovered={} seq={}",
        j.job_id, end.status, end.seq
    );
}

#[tokio::test]
async fn historical_status_is_exact_and_never_makes_old_media_current() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let mut d = dummy_draft();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let (job, _) = jobs.queue_production("start", &p.id, 1, 1).await.unwrap();
    d.units[0].narration.push_str("changed");
    store.save_draft(&p.id, 1, 1, &d).await.unwrap();
    assert!(matches!(
        jobs.queue_production("different-draft", &p.id, 1, 2).await,
        Err(JobError::PreviousWorkerActive)
    ));
    for (id, r, s) in [
        ("foreign", 1, 1),
        (p.id.as_str(), 2, 1),
        (p.id.as_str(), 1, 2),
    ] {
        assert!(jobs
            .owned_production_status(&job.job_id, id, r, s)
            .await
            .is_err());
    }
    assert!(jobs
        .current_production_job(&job.job_id, &p.id, 1, 1)
        .await
        .is_err());
    assert_eq!(
        jobs.owned_production_status(&job.job_id, &p.id, 1, 1)
            .await
            .unwrap()
            .state,
        "queued"
    );
}

#[tokio::test]
async fn r205_committed_claim_survives_lost_reply_and_other_starts_cannot_adopt_it() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = dummy_draft();
    let p = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    // Exactly the boundary used before emitting an event/spawning the renderer. Drop the
    // returned response instead of simulating a second worker. Count launch permits.
    let (j, first) = jobs
        .queue_owned_production("attempt-a", &p.id, 1, 1)
        .await
        .unwrap();
    let mut launched = usize::from(first.is_some());
    let (same, permit) = jobs
        .queue_owned_production("attempt-a", &p.id, 1, 1)
        .await
        .unwrap();
    launched += usize::from(permit.is_some());
    assert_eq!(same.job_id, j.job_id);
    let (owned, row) = jobs
        .reconcile_production_start("attempt-a", &p.id, 1, 1)
        .await
        .unwrap();
    assert!(owned);
    let (row, seq) = row.unwrap();
    assert_eq!((&row.job_id, row.last_seq, seq), (&j.job_id, 1, 1));
    assert!(matches!(
        jobs.reconcile_production_start("attempt-a", &p.id, 1, 2)
            .await,
        Err(JobError::DedupConflict)
    ));
    assert!(matches!(
        jobs.queue_owned_production("other", &p.id, 1, 1).await,
        Err(JobError::PreviousWorkerActive)
    ));
    let mut changed = draft.clone();
    changed.units[0].narration.push_str("（修订）");
    assert_eq!(store.save_draft(&p.id, 1, 1, &changed).await.unwrap(), 2);
    let (owned, row) = jobs
        .reconcile_production_start("other", &p.id, 1, 2)
        .await
        .unwrap();
    assert!(!owned);
    let (blocker, owner_seq) = row.unwrap();
    assert_eq!((&blocker.job_id, owner_seq), (&j.job_id, 1));
    jobs.record_event(
        &j.job_id,
        "render",
        "cancelled",
        None,
        0,
        None,
        "cancelled_at_boundary",
    )
    .await
    .unwrap();
    assert_eq!(
        jobs.reconcile_production_start("other", &p.id, 1, 2)
            .await
            .unwrap(),
        (false, None)
    );
    assert!(jobs
        .queue_owned_production("other", &p.id, 1, 2)
        .await
        .is_err());
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    let again = JobManager::new(reopened);
    let (_, r) = again
        .reconcile_production_start("attempt-a", &p.id, 1, 1)
        .await
        .unwrap();
    let (r, _) = r.unwrap();
    assert_eq!((r.state.as_str(), r.last_seq), ("cancelled", 2));
    assert_eq!(launched, 1);
    let fresh = again
        .queue_owned_production("separate-explicit-click", &p.id, 1, 2)
        .await
        .unwrap();
    assert!(fresh.1.is_some());
    assert_ne!(fresh.0.job_id, r.job_id);
    eprintln!(
        "R2-05 actual SQLite original={} seq={} unique worker permit={} fresh manual retry={}",
        r.job_id, r.last_seq, launched, fresh.0.job_id
    );
}

#[tokio::test]
async fn r205_absent_lookup_fences_delayed_start_and_other_project_is_not_adopted() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let mut d = dummy_draft();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    d.source_sha256 = sha256_hex(b"second fixture");
    let q = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    let jobs = JobManager::new(store.clone());
    assert_eq!(
        jobs.reconcile_production_start("delayed", &p.id, 1, 1)
            .await
            .unwrap(),
        (false, None)
    );
    let jobs2 = JobManager::new(StudioStore::open(dir.path()).await.unwrap().store);
    assert!(jobs2
        .queue_owned_production("delayed", &p.id, 1, 1)
        .await
        .is_err());
    let (other, permit) = jobs2
        .queue_owned_production("unrelated", &q.id, 1, 1)
        .await
        .unwrap();
    assert!(permit.is_some());
    assert_eq!(
        jobs.reconcile_production_start("unrelated", &p.id, 1, 1)
            .await
            .unwrap(),
        (false, None)
    );
    let (own, ok) = jobs
        .queue_owned_production("manual", &p.id, 1, 1)
        .await
        .unwrap();
    assert!(ok.is_some());
    assert_ne!(own.job_id, other.job_id);
    eprintln!("R2-05 no-task fenced then reopened: late dispatch count=0; unrelated job={} vs explicit new={}",other.job_id,own.job_id);
}

#[tokio::test]
async fn r205_parallel_lookup_and_claim_have_one_linear_order() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let d = dummy_draft();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    let jobs = JobManager::new(store);
    let (start, status) = tokio::join!(
        jobs.queue_owned_production("crossed", &p.id, 1, 1),
        jobs.reconcile_production_start("crossed", &p.id, 1, 1)
    );
    match status.unwrap() {
        (true, Some((s, 1))) => {
            let (j, permit) = start.unwrap();
            assert_eq!(j.job_id, s.job_id);
            assert!(permit.is_some());
        }
        (false, None) => assert!(matches!(start, Err(JobError::StaleCandidate))),
        result => panic!("non-atomic race: {result:?}"),
    }
}

#[tokio::test]
async fn r205_upgrade_v1_store_adds_fence_without_changing_source_draft() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let d = dummy_draft();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    // Isolated fixture only: represent a v1 library created before R2-05.
    sqlx::query("DROP TABLE production_start_fences")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    let open = StudioStore::open(dir.path()).await.unwrap();
    assert!(!open.read_only);
    let (draft, seq) = open.store.load_verified_draft(&p.id, 1).await.unwrap();
    assert_eq!(seq, 1);
    assert_eq!(draft.source_sha256, d.source_sha256);
    let jobs = JobManager::new(open.store);
    assert_eq!(
        jobs.reconcile_production_start("old-project-missing", &p.id, 1, 1)
            .await
            .unwrap(),
        (false, None)
    );
}
