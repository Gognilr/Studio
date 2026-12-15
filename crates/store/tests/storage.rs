use studio_domain::{
    sha256_hex, DraftChapter, DraftCoreItem, DraftCourse, DraftUnit, UnitKind, VoiceTone,
};
use studio_store::{StoreError, StudioStore};
use tempfile::tempdir;

fn sample_draft(title: &str) -> DraftCourse {
    DraftCourse {
        schema_version: 1,
        title: title.to_string(),
        audience: "新员工".to_string(),
        source_sha256: sha256_hex(b"sample-pptx-bytes"),
        page_count: 1,
        chapters: vec![DraftChapter {
            id: 1,
            title: "第一章".to_string(),
        }],
        core_items: vec![DraftCoreItem {
            id: "k1".to_string(),
            page: 1,
            text: "核心要点".to_string(),
            source_id: None,
            quote: None,
        }],
        units: vec![DraftUnit {
            id: "p0001_u001".to_string(),
            page: 1,
            chapter: 1,
            kind: UnitKind::Lecture,
            narration: "第一句测试讲稿。".to_string(),
            tts_input: None,
            core_ids: vec!["k1".to_string()],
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
async fn concurrent_same_seq_save_allows_only_one_winner() {
    let dir = tempdir().unwrap();
    let opened = StudioStore::open(dir.path()).await.unwrap();
    let store = opened.store;

    let initial = sample_draft("并发保存测试");
    let proj = store
        .create_project(&initial.title, &initial.source_sha256, &initial)
        .await
        .unwrap();

    let mut d1 = initial.clone();
    d1.units[0].narration = "窗口 A 改稿".to_string();
    let mut d2 = initial.clone();
    d2.units[0].narration = "窗口 B 改稿".to_string();

    let (r1, r2) = tokio::join!(
        store.save_draft(&proj.id, 1, 1, &d1),
        store.save_draft(&proj.id, 1, 1, &d2)
    );

    let ok_count = [r1.is_ok(), r2.is_ok()].into_iter().filter(|&x| x).count();
    let conflict_count = [&r1, &r2]
        .into_iter()
        .filter(|r| matches!(r, Err(StoreError::RevisionConflict { .. })))
        .count();
    assert_eq!(ok_count, 1, "exactly one concurrent save must win");
    assert_eq!(conflict_count, 1, "losing save must get REVISION_CONFLICT");
}

#[tokio::test]
async fn crash_orphaned_staging_preserves_last_committed_draft() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let initial = sample_draft("崩溃恢复测试");
    let proj = store
        .create_project(&initial.title, &initial.source_sha256, &initial)
        .await
        .unwrap();

    // Simulate a crash after writing staging file but before DB commit.
    let staging = store
        .project_dir(&proj.id)
        .join("versions/v0001/draft.seq2.staging.json");
    std::fs::write(&staging, b"{corrupted partial write").unwrap();

    let (loaded, seq) = store.load_verified_draft(&proj.id, 1).await.unwrap();
    assert_eq!(seq, 1);
    assert_eq!(loaded.units[0].narration, "第一句测试讲稿。");
    assert!(
        !staging.exists(),
        "orphaned staging file should be cleaned on recovery"
    );
}

#[tokio::test]
async fn freeze_blocks_inplace_edit_and_fork_creates_new_revision() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let initial = sample_draft("冻结与分支");
    let proj = store
        .create_project(&initial.title, &initial.source_sha256, &initial)
        .await
        .unwrap();

    let digest = store.freeze_revision(&proj.id, 1).await.unwrap();
    assert_eq!(digest.len(), 64);

    let err = store
        .save_draft(&proj.id, 1, 1, &initial)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::FrozenRevision(1)));

    let new_rev = store.fork_revision(&proj.id, 1).await.unwrap();
    assert_eq!(new_rev, 2);

    let mut edited = initial.clone();
    edited.units[0].narration = "第二版改稿".to_string();
    let seq = store.save_draft(&proj.id, 2, 1, &edited).await.unwrap();
    assert_eq!(seq, 2);
}

#[tokio::test]
async fn higher_schema_version_opens_read_only_and_refuses_writes() {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    sqlx::query("UPDATE schema_meta SET schema_version = 99 WHERE id = 1")
        .execute(store.pool())
        .await
        .unwrap();
    drop(store);

    let reopened = StudioStore::open(dir.path()).await.unwrap();
    assert!(reopened.read_only);
    assert_eq!(reopened.schema_version, 99);

    let initial = sample_draft("只读拒绝写入");
    let err = reopened
        .store
        .create_project(&initial.title, &initial.source_sha256, &initial)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::ReadOnlyHigherSchema { .. }));
}
