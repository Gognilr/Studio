use std::fs;
use std::path::PathBuf;
use studio_domain::{
    sha256_hex, DraftChapter, DraftCoreItem, DraftCourse, DraftUnit, UnitKind, VoiceTone,
};
use studio_store::{ProjectMetadataFile, StoreError, StudioStore};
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
async fn identical_draft_does_not_advance_sequence_or_rewrite_mirrors() {
    let root = tempdir().unwrap();
    let store = StudioStore::open(root.path()).await.unwrap().store;
    let draft = sample_draft("稳定保存");
    let proj = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    let dir = store
        .data_root()
        .join("projects")
        .join(&proj.id)
        .join("versions")
        .join("v0001");
    let before = fs::read(dir.join("draft.receipt.json")).unwrap();
    for _ in 0..3 {
        assert_eq!(store.save_draft(&proj.id, 1, 1, &draft).await.unwrap(), 1);
    }
    assert_eq!(fs::read(dir.join("draft.receipt.json")).unwrap(), before);
    let changed = sample_draft("新标题");
    assert_eq!(store.save_draft(&proj.id, 1, 1, &changed).await.unwrap(), 2);
    assert!(store.save_draft(&proj.id, 1, 1, &draft).await.is_err());
    assert_eq!(store.save_draft(&proj.id, 1, 2, &draft).await.unwrap(), 3);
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
    assert!(matches!(
        reopened
            .store
            .set_project_archived("unused", Some("before"), true)
            .await,
        Err(StoreError::ReadOnlyHigherSchema { .. })
    ));

    let initial = sample_draft("只读拒绝写入");
    let err = reopened
        .store
        .create_project(&initial.title, &initial.source_sha256, &initial)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::ReadOnlyHigherSchema { .. }));
}

async fn setup_project() -> (tempfile::TempDir, StudioStore, String, DraftCourse) {
    let dir = tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let draft = sample_draft("已提交原稿");
    let project = store
        .create_project(&draft.title, &draft.source_sha256, &draft)
        .await
        .unwrap();
    (dir, store, project.id, draft)
}

fn rev_dir(store: &StudioStore, id: &str) -> PathBuf {
    store.project_dir(id).join("versions/v0001")
}

fn read_meta(store: &StudioStore, id: &str) -> ProjectMetadataFile {
    serde_json::from_slice(&fs::read(store.project_dir(id).join("project.json")).unwrap()).unwrap()
}

#[tokio::test]
async fn blocked_receipt_does_not_replace_old_draft_or_report_success() {
    let (dir, store, id, old) = setup_project().await;
    let rev = rev_dir(&store, &id);
    let receipt = rev.join("draft.receipt.json");
    let old_bytes = fs::read(rev.join("draft.json")).unwrap();
    fs::rename(&receipt, rev.join("original-receipt")).unwrap();
    fs::create_dir(&receipt).unwrap(); // simulate a blocked rename, even as admin
    assert!(store
        .save_draft(&id, 1, 1, &sample_draft("不可见的新稿"))
        .await
        .is_err());
    let loaded = store.load_verified_draft(&id, 1).await.unwrap();
    assert_eq!(loaded, (old.clone(), 1));
    assert_eq!(fs::read(rev.join("draft.json")).unwrap(), old_bytes);
    assert!(receipt.is_dir());
    store.pool().close().await;
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    assert_eq!(
        reopened.load_verified_draft(&id, 1).await.unwrap(),
        (old, 1)
    );
    fs::remove_dir(&receipt).unwrap();
    let fresh = sample_draft("重试成功");
    assert_eq!(reopened.save_draft(&id, 1, 1, &fresh).await.unwrap(), 2);
    assert_eq!(
        reopened.load_verified_draft(&id, 1).await.unwrap(),
        (fresh, 2)
    );
    assert!(!fs::read_dir(rev)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
}

#[tokio::test]
async fn pre_migration_backup_is_a_standalone_snapshot_including_live_wal() {
    let (dir, store, id, _) = setup_project().await;
    let mut db = store.pool().acquire().await.unwrap();
    sqlx::query("PRAGMA wal_autocheckpoint = 0")
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(&mut *db)
        .await
        .unwrap();
    sqlx::query("UPDATE projects SET title = '仅在 WAL 内已提交' WHERE id = ?1")
        .bind(&id)
        .execute(&mut *db)
        .await
        .unwrap();
    let new_draft = sample_draft("仅在 WAL 内新增");
    let inserted = store
        .create_project(&new_draft.title, &new_draft.source_sha256, &new_draft)
        .await
        .unwrap();
    assert!(
        fs::metadata(dir.path().join("library.sqlite-wal"))
            .unwrap()
            .len()
            > 0
    );
    let other = StudioStore::open(dir.path()).await.unwrap().store;
    let backups: Vec<_> = fs::read_dir(dir.path().join("backups"))
        .unwrap()
        .flatten()
        .filter(|p| p.path().extension().is_some_and(|s| s == "bak"))
        .collect();
    assert_eq!(backups.len(), 1);
    let restored = tempdir().unwrap();
    fs::copy(backups[0].path(), restored.path().join("library.sqlite")).unwrap();
    let recovery = StudioStore::open(restored.path()).await.unwrap().store;
    let projects = recovery.list_projects(false).await.unwrap();
    assert_eq!(projects.len(), 2);
    assert!(projects
        .iter()
        .any(|project| project.id == id && project.title == "仅在 WAL 内已提交"));
    assert!(projects.contains(&inserted));
    assert_eq!(
        sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_one(recovery.pool())
            .await
            .unwrap(),
        "ok"
    );
    other.pool().close().await;
    drop(db);
}

#[tokio::test]
async fn fork_updates_project_json_and_rejects_a_stale_writer_even_if_old_rev_is_draft() {
    let (dir, store, id, old) = setup_project().await;
    let original_meta = read_meta(&store, &id);
    assert_eq!(store.fork_revision(&id, 1).await.unwrap(), 2);
    let current = &store.list_projects(false).await.unwrap()[0];
    let meta = read_meta(&store, &id);
    assert_eq!(meta.active_revision, current.active_rev);
    assert_eq!(meta.updated_at, current.updated_at);
    assert!(matches!(
        store.save_draft(&id, 1, 1, &sample_draft("旧窗口")).await,
        Err(StoreError::RevisionConflict {
            actual_rev: 2,
            actual_seq: 1,
            ..
        })
    ));
    assert_eq!(
        store.load_verified_draft(&id, 1).await.unwrap(),
        (old.clone(), 1)
    );
    // Emulate legacy versions that only updated SQLite on fork.
    fs::write(
        store.project_dir(&id).join("project.json"),
        serde_json::to_vec(&original_meta).unwrap(),
    )
    .unwrap();
    store.pool().close().await;
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    assert_eq!(read_meta(&reopened, &id).active_revision, 2);
    assert_eq!(
        reopened.load_verified_draft(&id, 2).await.unwrap(),
        (old, 1)
    );
}

#[tokio::test]
async fn staged_fork_crash_boundaries_and_retry() {
    // The child exits without unwinding, releasing neither the SQLite transaction nor the pool.
    const MODE: &str = "STUDIO_TEST_FIX01_CRASH_PHASE";
    if let Ok(phase) = std::env::var(MODE) {
        let root = std::env::var_os("STUDIO_TEST_FIX01_ROOT").unwrap();
        let store = StudioStore::open(&root).await.unwrap().store;
        let id = studio_id(&store).await;
        let result = store
            .fork_current_with(&id, 1, 1, None, |_, dir, _| {
                studio_store::atomic_write(
                    &dir.join("editor.seq1.json"),
                    b"synthetic complete sidecar",
                )?;
                if phase == "before" {
                    std::process::exit(71);
                }
                Ok(())
            })
            .await
            .unwrap();
        assert!(result > 1);
        std::process::exit(72);
    }
    async fn studio_id(s: &StudioStore) -> String {
        s.list_projects(false).await.unwrap()[0].id.clone()
    }
    for (phase, code) in [("before", 71), ("after", 72)] {
        let (dir, store, id, draft) = setup_project().await;
        let failed = store
            .fork_current_with(&id, 1, 1, None, |_, d, _| {
                let path = d.join("editor.seq1.json");
                fs::create_dir(&path)?;
                studio_store::atomic_write(&path, b"cannot overwrite directory")
            })
            .await;
        assert!(failed.is_err());
        assert_eq!(read_meta(&store, &id).active_revision, 1);
        store.pool().close().await;
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "staged_fork_crash_boundaries_and_retry",
                "--nocapture",
            ])
            .env(MODE, phase)
            .env("STUDIO_TEST_FIX01_ROOT", dir.path())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(code));
        let reopened = StudioStore::open(dir.path()).await.unwrap().store;
        let mut rev = read_meta(&reopened, &id).active_revision;
        if phase == "before" {
            assert_eq!(rev, 1);
            assert!(reopened.load_verified_draft(&id, 2).await.is_err());
            rev = reopened
                .fork_current_with(&id, 1, 1, None, |_, d, _| {
                    studio_store::atomic_write(
                        &d.join("editor.seq1.json"),
                        b"synthetic complete sidecar",
                    )
                })
                .await
                .unwrap();
        } else {
            assert!(rev > 1);
        }
        assert_eq!(
            reopened.load_verified_draft(&id, rev).await.unwrap(),
            (draft.clone(), 1)
        );
        assert_eq!(
            fs::read(
                reopened
                    .project_dir(&id)
                    .join(format!("versions/v{rev:04}/editor.seq1.json"))
            )
            .unwrap(),
            b"synthetic complete sidecar"
        );
        assert_eq!(
            reopened
                .save_draft(&id, rev, 1, &sample_draft("copy only"))
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            reopened.load_verified_draft(&id, 1).await.unwrap(),
            (draft, 1)
        );
        reopened.pool().close().await;
    }
}

async fn install_commit_failure(store: &StudioStore, condition: &str) {
    // An immediately successful UPDATE but deferred foreign-key violation at COMMIT.
    let sql = format!(
        "CREATE TABLE commit_failure(
        project TEXT REFERENCES projects(id) DEFERRABLE INITIALLY DEFERRED);
        CREATE TRIGGER fail_commit AFTER UPDATE ON projects WHEN {condition}
        BEGIN INSERT INTO commit_failure VALUES ('does-not-exist'); END;"
    );
    sqlx::raw_sql(&sql).execute(store.pool()).await.unwrap();
}

#[tokio::test]
async fn editing_checkpoint_obeys_original_db_pointer_and_old_journal_format() {
    let (_tmp, store, id, old) = setup_project().await;
    let dir = rev_dir(&store, &id);
    let next = sample_draft("new");
    let edit = "synthetic unsigned edit";
    // Error before the editing checkpoint, then an error at SQLite publication.
    fs::create_dir(dir.join("editor.recovery.slot0.json")).unwrap();
    assert!(store
        .save_draft_edit(&id, 1, 1, &next, true, Some(edit.into()))
        .await
        .is_err());
    assert_eq!(
        store.load_verified_draft(&id, 1).await.unwrap(),
        (old.clone(), 1)
    );
    fs::remove_dir(dir.join("editor.recovery.slot0.json")).unwrap();
    install_commit_failure(&store, "1").await;
    assert!(store
        .save_draft_edit(&id, 1, 1, &next, true, Some(edit.into()))
        .await
        .is_err());
    assert_eq!(store.load_verified_draft(&id, 1).await.unwrap(), (old, 1));
    assert_eq!(store.edit_generation(&id, 1, 1).unwrap().1, None);
    let journal: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("draft.slot0.json")).unwrap()).unwrap();
    let keys = journal.as_object().unwrap();
    assert!(keys.len() == 2 && keys.contains_key("draft_json") && keys.contains_key("receipt"));
    // The orphan is invisible to project_open because SQLite never points at 2.
    assert_eq!(
        store.edit_generation(&id, 1, 2).unwrap().1.as_deref(),
        Some(edit)
    );
    let other = fs::read(dir.join("editor.recovery.slot0.json")).unwrap();
    fs::write(dir.join("editor.recovery.slot1.json"), other).unwrap();
    assert_eq!(store.edit_generation(&id, 1, 1).unwrap().1, None);
}

#[tokio::test]
async fn failed_database_commit_does_not_publish_a_new_seq_or_fork() {
    let (dir, store, id, old) = setup_project().await;
    install_commit_failure(&store, "1").await;
    let failed = store.save_draft(&id, 1, 1, &sample_draft("未提交")).await;
    assert!(matches!(failed, Err(StoreError::Sqlx(_))));
    assert_eq!(
        store.load_verified_draft(&id, 1).await.unwrap(),
        (old.clone(), 1)
    );
    assert!(matches!(
        store.fork_revision(&id, 1).await,
        Err(StoreError::Sqlx(_))
    ));
    assert_eq!(read_meta(&store, &id).active_revision, 1);
    store.pool().close().await;
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    assert_eq!(
        reopened.load_verified_draft(&id, 1).await.unwrap(),
        (old, 1)
    );
    assert!(reopened.load_verified_draft(&id, 2).await.is_err());
    assert_eq!(read_meta(&reopened, &id).active_revision, 1);
}

#[tokio::test]
async fn external_change_is_never_saved_frozen_or_forked_as_committed() {
    let (_dir, store, id, old) = setup_project().await;
    let path = rev_dir(&store, &id).join("draft.json");
    let edit = serde_json::to_vec_pretty(&sample_draft("外部改动")).unwrap();
    fs::write(&path, &edit).unwrap();
    assert!(matches!(
        store.save_draft(&id, 1, 1, &old).await,
        Err(StoreError::RevisionConflict { .. })
    ));
    assert!(store.freeze_revision(&id, 1).await.is_err());
    assert!(store.fork_revision(&id, 1).await.is_err());
    assert_eq!(fs::read(path).unwrap(), edit);
}

#[cfg(windows)]
#[tokio::test]
async fn real_windows_locks_preserve_receipt_draft_and_project_pointer() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, store, id, old) = setup_project().await;
    let rev = rev_dir(&store, &id);
    let receipt = rev.join("draft.receipt.json");
    let before = fs::read(&receipt).unwrap();
    // Windows FILE_SHARE_READ | FILE_SHARE_WRITE, without FILE_SHARE_DELETE.
    for path in [receipt.clone(), rev.join("draft.json")] {
        let lock = fs::File::options()
            .read(true)
            .share_mode(3)
            .open(path)
            .unwrap();
        assert!(matches!(
            store.save_draft(&id, 1, 1, &sample_draft("被占用")).await,
            Err(StoreError::Io(_))
        ));
        drop(lock);
        assert_eq!(fs::read(&receipt).unwrap(), before);
        assert_eq!(
            store.load_verified_draft(&id, 1).await.unwrap(),
            (old.clone(), 1)
        );
    }
    let meta_lock = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(store.project_dir(&id).join("project.json"))
        .unwrap();
    assert!(matches!(
        store.fork_revision(&id, 1).await,
        Err(StoreError::Io(_))
    ));
    drop(meta_lock);
    assert_eq!(store.list_projects(false).await.unwrap()[0].active_rev, 1);
    assert_eq!(read_meta(&store, &id).active_revision, 1);
    assert_eq!(store.load_verified_draft(&id, 1).await.unwrap(), (old, 1));
}

#[tokio::test]
async fn pre_journal_store_survives_failed_first_save_then_retries() {
    for missing_db_digest in [false, true] {
        let (dir, store, id, old) = setup_project().await;
        let rev = rev_dir(&store, &id);
        fs::remove_file(rev.join("draft.slot1.json")).unwrap();
        if missing_db_digest {
            sqlx::query("UPDATE revisions SET plan_sha = NULL")
                .execute(store.pool())
                .await
                .unwrap();
        }
        install_commit_failure(&store, "1").await;
        assert!(store
            .save_draft(&id, 1, 1, &sample_draft("未提交"))
            .await
            .is_err());
        store.pool().close().await;
        let reopened = StudioStore::open(dir.path()).await.unwrap().store;
        assert_eq!(
            reopened.load_verified_draft(&id, 1).await.unwrap(),
            (old, 1)
        );
        sqlx::query("DROP TRIGGER fail_commit")
            .execute(reopened.pool())
            .await
            .unwrap();
        for seq in 1..=5 {
            let next = sample_draft(&format!("保存第{seq}次"));
            assert_eq!(
                reopened.save_draft(&id, 1, seq, &next).await.unwrap(),
                seq + 1
            );
            assert_eq!(
                reopened.load_verified_draft(&id, 1).await.unwrap(),
                (next, seq + 1)
            );
        }
        let slots = fs::read_dir(rev)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("draft.slot")
            })
            .count();
        assert_eq!(slots, 2);
    }
}

#[tokio::test]
async fn reopened_uncommitted_mirrors_roll_back_by_sequence_and_digest() {
    let (dir, store, id, old) = setup_project().await;
    let rev = rev_dir(&store, &id);
    let receipt = rev.join("draft.receipt.json");
    let bytes = fs::read(rev.join("draft.json")).unwrap();
    let old_receipt = fs::read(&receipt).unwrap();
    store
        .save_draft(&id, 1, 1, &sample_draft("已落盘但提交前中断"))
        .await
        .unwrap();
    // Recreate the exact on-disk boundary at crash: both new files published,
    // but SQLite's durable pointer is still the previous committed tuple.
    sqlx::query("UPDATE revisions SET draft_seq=1, plan_sha=?1")
        .bind(sha256_hex(&bytes))
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    let reopened = StudioStore::open(dir.path()).await.unwrap().store;
    assert_eq!(
        reopened.load_verified_draft(&id, 1).await.unwrap(),
        (old, 1)
    );
    assert_eq!(fs::read(rev.join("draft.json")).unwrap(), bytes);
    assert_eq!(fs::read(receipt).unwrap(), old_receipt);
    assert_eq!(
        reopened.freeze_revision(&id, 1).await.unwrap(),
        sha256_hex(&bytes)
    );
}

#[tokio::test]
async fn read_only_load_never_repairs_mirrors_or_deletes_staging() {
    let (dir, store, id, old) = setup_project().await;
    let rev = rev_dir(&store, &id);
    let staging = rev.join("draft.seq2.staging.json");
    let user_file = rev.join("my-notes.staging.json");
    fs::write(&user_file, "keep").unwrap();
    store.load_verified_draft(&id, 1).await.unwrap();
    assert_eq!(fs::read_to_string(user_file).unwrap(), "keep");
    fs::write(&staging, "keep").unwrap();
    fs::remove_file(rev.join("draft.receipt.json")).unwrap();
    sqlx::query("UPDATE schema_meta SET schema_version = 99")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    let ro = StudioStore::open(dir.path()).await.unwrap().store;
    assert!(!ro.is_editable_revision(&id, 1).await.unwrap());
    assert_eq!(ro.load_verified_draft(&id, 1).await.unwrap(), (old, 1));
    assert_eq!(fs::read_to_string(staging).unwrap(), "keep");
    assert!(!rev.join("draft.receipt.json").exists());
    assert!(!dir.path().join("backups").exists());
}

#[tokio::test]
async fn editable_hint_matches_actual_active_frozen_and_archived_guards() {
    let (_dir, store, id, old) = setup_project().await;
    assert!(!store.is_editable_revision("missing", 1).await.unwrap());
    assert!(store.is_editable_revision(&id, 1).await.unwrap());
    assert!(!store.is_editable_revision(&id, 2).await.unwrap());
    assert!(matches!(
        store.save_draft(&id, 1, 2, &old).await,
        Err(StoreError::RevisionConflict { actual_seq: 1, .. })
    ));
    store.freeze_revision(&id, 1).await.unwrap();
    assert!(!store.is_editable_revision(&id, 1).await.unwrap());
    let orphan = store.project_dir(&id).join("versions/v0002");
    fs::create_dir(&orphan).unwrap();
    fs::write(orphan.join("draft.json"), "keep").unwrap();
    let rev = store.fork_revision(&id, 1).await.unwrap();
    assert_eq!(rev, 3);
    assert_eq!(
        fs::read_to_string(orphan.join("draft.json")).unwrap(),
        "keep"
    );
    assert!(store.is_editable_revision(&id, rev).await.unwrap());
    store.archive_project(&id).await.unwrap();
    assert!(!store.is_editable_revision(&id, rev).await.unwrap());
    assert!(store.save_draft(&id, rev, 1, &old).await.is_err());
    assert_eq!(store.load_verified_draft(&id, rev).await.unwrap(), (old, 1));
}

#[tokio::test]
async fn external_paste_of_a_previous_body_is_not_a_recovery_request() {
    let (_dir, store, id, old) = setup_project().await;
    let path = rev_dir(&store, &id).join("draft.json");
    let previous = fs::read(&path).unwrap();
    store
        .save_draft(&id, 1, 1, &sample_draft("当前提交"))
        .await
        .unwrap();
    fs::write(&path, &previous).unwrap();
    assert!(matches!(
        store.save_draft(&id, 1, 2, &old).await,
        Err(StoreError::RevisionConflict { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), previous);
}

#[tokio::test]
async fn migration_failure_rolls_back_all_ddl_and_preserves_existing_records() {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{Connection, SqliteConnection};
    let dir = tempdir().unwrap();
    let opts = SqliteConnectOptions::new()
        .filename(dir.path().join("library.sqlite"))
        .create_if_missing(true);
    let mut db = SqliteConnection::connect_with(&opts).await.unwrap();
    // The last source_sha index in v1 cannot be built on this old table.
    sqlx::raw_sql(
        "CREATE TABLE projects(id TEXT PRIMARY KEY);
                   INSERT INTO projects VALUES ('before-migration');",
    )
    .execute(&mut db)
    .await
    .unwrap();
    db.close().await.unwrap();
    assert!(matches!(
        StudioStore::open(dir.path()).await,
        Err(StoreError::Sqlx(_))
    ));
    let mut db = SqliteConnection::connect_with(&opts.read_only(true))
        .await
        .unwrap();
    let tables =
        sqlx::query_scalar::<_, String>("SELECT name FROM sqlite_master WHERE type='table'")
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(tables, ["projects"]);
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT id FROM projects")
            .fetch_one(&mut db)
            .await
            .unwrap(),
        "before-migration"
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn archive_restore_preserves_course_bytes_history_and_checks_stale_or_busy_rows() {
    let (_dir, store, id, draft) = setup_project().await;
    let orig = store.list_projects(false).await.unwrap().remove(0);
    let dir = rev_dir(&store, &id);
    let saved = fs::read(dir.join("draft.json")).unwrap();
    let receipt = fs::read(dir.join("draft.receipt.json")).unwrap();

    sqlx::query("INSERT INTO jobs (id,project_id,rev,kind,state,dedup_key,started_at) VALUES ('j',?,1,'render','queued','d','now')")
        .bind(&id).execute(store.pool()).await.unwrap();
    assert!(matches!(
        store
            .set_project_archived(&id, Some(&orig.updated_at), true)
            .await,
        Err(StoreError::ProjectBusy)
    ));
    sqlx::query("UPDATE jobs SET state='succeeded',ended_at='later' WHERE id='j'")
        .execute(store.pool())
        .await
        .unwrap();

    let at = store
        .set_project_archived(&id, Some(&orig.updated_at), true)
        .await
        .unwrap();
    assert!(store.list_projects(false).await.unwrap().is_empty());
    assert_eq!(
        store.list_projects(true).await.unwrap()[0]
            .archived_at
            .as_deref(),
        Some(at.as_str())
    );
    assert!(store.save_draft(&id, 1, 1, &draft).await.is_err());
    assert!(store.freeze_revision(&id, 1).await.is_err());
    assert!(store.fork_revision(&id, 1).await.is_err());
    assert!(matches!(
        store
            .set_project_archived(&id, Some(&orig.updated_at), false)
            .await,
        Err(StoreError::LibraryConflict)
    ));
    store
        .set_project_archived(&id, Some(&at), false)
        .await
        .unwrap();
    let restored = store.list_projects(false).await.unwrap().remove(0);
    assert_eq!(
        (restored.id, restored.active_rev, restored.source_sha),
        (id.clone(), orig.active_rev, orig.source_sha)
    );
    assert_eq!(store.load_verified_draft(&id, 1).await.unwrap(), (draft, 1));
    assert_eq!(fs::read(dir.join("draft.json")).unwrap(), saved);
    assert_eq!(fs::read(dir.join("draft.receipt.json")).unwrap(), receipt);
}
