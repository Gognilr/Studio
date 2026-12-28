//! Local SQLite library store with WAL, atomic temp-file + receipt saves,
//! optimistic locking (`base_revision` + `draft_seq`), schema version guards, and crash recovery.

mod backup;
pub mod delivery_history;
pub mod legacy;
pub mod migration;
mod snapshot;
pub mod voice_draft;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use snapshot::{Access, Snapshot};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use studio_domain::DraftCourse;
use thiserror::Error;
use uuid::Uuid;

pub const CURRENT_SCHEMA_VERSION: i64 = 1;
const MIGRATION_0001: &str = include_str!("../../../resources/migrations/0001_init.sql");

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("REVISION_CONFLICT: expected rev {expected_rev} seq {expected_seq}, actual rev {actual_rev} seq {actual_seq}")]
    RevisionConflict {
        expected_rev: u32,
        expected_seq: u32,
        actual_rev: u32,
        actual_seq: u32,
    },
    #[error(
        "READ_ONLY_HIGHER_SCHEMA: database schema version {found} exceeds supported {supported}"
    )]
    ReadOnlyHigherSchema { found: i64, supported: i64 },
    #[error("FROZEN_REVISION: revision {0} is immutable; fork a new draft revision")]
    FrozenRevision(u32),
    #[error("项目状态已经改变，请刷新项目库后重试。")]
    LibraryConflict,
    #[error("项目仍有未结束的任务，不能归档。")]
    ProjectBusy,
    #[error("NOT_FOUND: {0}")]
    NotFound(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSummary {
    pub id: String,
    pub title: String,
    pub root_ref: String,
    pub source_sha: String,
    pub active_rev: u32,
    pub last_good_rev: Option<u32>,
    pub last_step: String,
    pub last_unit: Option<String>,
    pub updated_at: String,
    pub archived_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectMetadataFile {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub active_revision: u32,
    pub last_good_revision: Option<u32>,
    pub source_sha256: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftReceipt {
    pub project_id: String,
    pub revision: u32,
    pub draft_seq: u32,
    pub draft_sha256: String,
    pub saved_at: String,
}

#[derive(Debug, Clone)]
pub struct StoreOpenResult {
    pub store: StudioStore,
    pub read_only: bool,
    pub schema_version: i64,
}

#[derive(Debug, Clone)]
pub struct StudioStore {
    pool: SqlitePool,
    data_root: PathBuf,
    read_only: bool,
}

/// Write bytes atomically on the same volume via temp file + sync_all + rename.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        Uuid::new_v4().simple()
    );
    let tmp_path = path.with_file_name(tmp_name);
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result.map_err(Into::into)
}

impl StudioStore {
    /// Open or initialize the local SQLite library under `data_root/library.sqlite`.
    /// If an existing DB has a higher `schema_version`, opens in read-only mode and refuses writes.
    pub async fn open(data_root: impl AsRef<Path>) -> Result<StoreOpenResult, StoreError> {
        let data_root = data_root.as_ref().to_path_buf();
        fs::create_dir_all(&data_root)?;
        let db_path = data_root.join("library.sqlite");

        // Pre-check existing schema version before attempting write migrations.
        if db_path.exists() {
            let ro_opts = SqliteConnectOptions::new()
                .filename(&db_path)
                .read_only(true);
            let ro_pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(ro_opts)
                .await?;
            let meta_exists: Option<String> = sqlx::query_scalar(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='schema_meta'",
            )
            .fetch_optional(&ro_pool)
            .await?;
            if meta_exists.is_some() {
                let ver: i64 =
                    sqlx::query_scalar("SELECT schema_version FROM schema_meta WHERE id = 1")
                        .fetch_one(&ro_pool)
                        .await?;
                if ver > CURRENT_SCHEMA_VERSION {
                    return Ok(StoreOpenResult {
                        store: Self {
                            pool: ro_pool,
                            data_root,
                            read_only: true,
                        },
                        read_only: true,
                        schema_version: ver,
                    });
                }
            }
            backup::backup_library(&ro_pool, &data_root).await?;
            ro_pool.close().await;
        }

        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .busy_timeout(std::time::Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::raw_sql(MIGRATION_0001).execute(&mut *tx).await?;
        Self::sync_project_pointers(&data_root, &mut tx, None).await?;
        tx.commit().await?;

        Ok(StoreOpenResult {
            store: Self {
                pool,
                data_root,
                read_only: false,
            },
            read_only: false,
            schema_version: CURRENT_SCHEMA_VERSION,
        })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    fn ensure_writable(&self) -> Result<(), StoreError> {
        if self.read_only {
            return Err(StoreError::ReadOnlyHigherSchema {
                found: CURRENT_SCHEMA_VERSION + 1,
                supported: CURRENT_SCHEMA_VERSION,
            });
        }
        Ok(())
    }

    pub fn project_dir(&self, project_id: &str) -> PathBuf {
        self.data_root.join("projects").join(project_id)
    }

    /// Create a new project with UUID directory, initial revision 1, and atomic `project.json` + `draft.json`.
    pub async fn create_project(
        &self,
        title: &str,
        source_sha: &str,
        initial_draft: &DraftCourse,
    ) -> Result<ProjectSummary, StoreError> {
        self.ensure_writable()?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let root_ref = format!("projects/{id}");
        let proj_dir = self.project_dir(&id);
        let rev_dir = proj_dir.join("versions/v0001");
        for sub in ["sources", "versions/v0001", "jobs", "exports"] {
            fs::create_dir_all(proj_dir.join(sub))?;
        }

        let initial = Snapshot::new(
            &id,
            1,
            1,
            serde_json::to_string_pretty(initial_draft)?,
            &now,
        );
        initial.stage(&rev_dir)?;
        let meta = ProjectMetadataFile {
            schema_version: 1,
            id: id.clone(),
            title: title.to_string(),
            active_revision: 1,
            last_good_revision: None,
            source_sha256: source_sha.to_string(),
            updated_at: now.clone(),
        };
        atomic_write(
            &proj_dir.join("project.json"),
            &serde_json::to_vec_pretty(&meta)?,
        )?;

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO projects (id, title, root_ref, source_sha, active_rev, last_good_rev, last_step, last_unit, updated_at, archived_at)
             VALUES (?1, ?2, ?3, ?4, 1, NULL, 'intake', NULL, ?5, NULL)",
        )
        .bind(&id)
        .bind(title)
        .bind(&root_ref)
        .bind(source_sha)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO revisions (project_id, rev, parent_rev, draft_seq, source_sha, plan_sha, speaker_rev, engine_sha, state, created_at)
             VALUES (?1, 1, NULL, 1, ?2, ?3, NULL, NULL, 'draft', ?4)",
        )
        .bind(&id)
        .bind(source_sha)
        .bind(&initial.receipt.draft_sha256)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(ProjectSummary {
            id,
            title: title.to_string(),
            root_ref,
            source_sha: source_sha.to_string(),
            active_rev: 1,
            last_good_rev: None,
            last_step: "intake".to_string(),
            last_unit: None,
            updated_at: now,
            archived_at: None,
        })
    }

    pub async fn list_projects(
        &self,
        include_archived: bool,
    ) -> Result<Vec<ProjectSummary>, StoreError> {
        let sql = if include_archived {
            "SELECT id, title, root_ref, source_sha, active_rev, last_good_rev, last_step, last_unit, updated_at, archived_at
             FROM projects ORDER BY updated_at DESC"
        } else {
            "SELECT id, title, root_ref, source_sha, active_rev, last_good_rev, last_step, last_unit, updated_at, archived_at
             FROM projects WHERE archived_at IS NULL ORDER BY updated_at DESC"
        };
        let rows = sqlx::query(sql).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|r| ProjectSummary {
                id: r.get("id"),
                title: r.get("title"),
                root_ref: r.get("root_ref"),
                source_sha: r.get("source_sha"),
                active_rev: r.get::<i64, _>("active_rev") as u32,
                last_good_rev: r.get::<Option<i64>, _>("last_good_rev").map(|v| v as u32),
                last_step: r.get("last_step"),
                last_unit: r.get("last_unit"),
                updated_at: r.get("updated_at"),
                archived_at: r.get("archived_at"),
            })
            .collect())
    }

    /// Find existing projects sharing the same `source_sha256` so UI can let user open or fork.
    pub async fn find_by_source_sha(
        &self,
        source_sha: &str,
    ) -> Result<Vec<ProjectSummary>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, title, root_ref, source_sha, active_rev, last_good_rev, last_step, last_unit, updated_at, archived_at
             FROM projects WHERE source_sha = ?1 ORDER BY updated_at DESC",
        )
        .bind(source_sha)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| ProjectSummary {
                id: r.get("id"),
                title: r.get("title"),
                root_ref: r.get("root_ref"),
                source_sha: r.get("source_sha"),
                active_rev: r.get::<i64, _>("active_rev") as u32,
                last_good_rev: r.get::<Option<i64>, _>("last_good_rev").map(|v| v as u32),
                last_step: r.get("last_step"),
                last_unit: r.get("last_unit"),
                updated_at: r.get("updated_at"),
                archived_at: r.get("archived_at"),
            })
            .collect())
    }

    /// Editing is only valid for the currently selected, unarchived draft.
    /// This is a UI hint: save_draft re-checks these constraints under lock.
    pub async fn is_editable_revision(
        &self,
        project_id: &str,
        rev: u32,
    ) -> Result<bool, StoreError> {
        if self.read_only {
            return Ok(false);
        }
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM projects p
             JOIN revisions r ON r.project_id = p.id AND r.rev = p.active_rev
             WHERE p.id = ?1 AND p.active_rev = ?2 AND p.archived_at IS NULL AND r.state = 'draft')"
        ).bind(project_id).bind(i64::from(rev)).fetch_one(&self.pool).await?)
    }

    /// Repair only the indexed pointer on known v1 files (older builds did
    /// not update it on fork). A detached/invalid project must not prevent
    /// opening the other projects or be recreated in an unrelated directory.
    async fn sync_project_pointers(
        root: &Path,
        conn: &mut SqliteConnection,
        only_id: Option<&str>,
    ) -> Result<(), StoreError> {
        let rows = sqlx::query(
            "SELECT id, source_sha, active_rev, last_good_rev, updated_at FROM projects
             WHERE ?1 IS NULL OR id = ?1",
        )
        .bind(only_id)
        .fetch_all(conn)
        .await?;
        for row in rows {
            let id: String = row.try_get("id")?;
            if Uuid::parse_str(&id).is_err() {
                continue;
            }
            let path = root.join("projects").join(&id).join("project.json");
            let Some(mut meta) = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<ProjectMetadataFile>(&bytes).ok())
            else {
                continue;
            };
            let active = row.try_get("active_rev")?;
            let last_good = row.try_get("last_good_rev")?;
            if meta.schema_version != 1
                || meta.id != id
                || meta.source_sha256 != row.try_get::<String, _>("source_sha")?
                || (meta.active_revision == active && meta.last_good_revision == last_good)
            {
                continue;
            }
            meta.active_revision = active;
            meta.last_good_revision = last_good;
            meta.updated_at = row.try_get("updated_at")?;
            // A locked mirror can be retried on the next open; SQLite is authoritative.
            let _ = atomic_write(&path, &serde_json::to_vec_pretty(&meta)?);
        }
        Ok(())
    }

    fn revision_dir(&self, id: &str, rev: u32) -> PathBuf {
        self.project_dir(id).join(format!("versions/v{rev:04}"))
    }

    async fn verified_snapshot(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        rev: u32,
        access: Access,
    ) -> Result<Snapshot, StoreError> {
        let row = sqlx::query(
            "SELECT draft_seq, plan_sha FROM revisions WHERE project_id = ?1 AND rev = ?2",
        )
        .bind(id)
        .bind(i64::from(rev))
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("{id}@v{rev}")))?;
        let seq = row.try_get("draft_seq")?;
        let sha: Option<String> = row.try_get("plan_sha")?;
        Snapshot::committed(
            &self.revision_dir(id, rev),
            id,
            rev,
            seq,
            sha.as_deref(),
            access,
        )
    }

    /// expected_seq is the current sequence, not the one being requested.
    /// SQLite publishes the new sequence only after the other slot is durable.
    pub async fn save_draft(
        &self,
        project_id: &str,
        base_revision: u32,
        expected_seq: u32,
        draft: &DraftCourse,
    ) -> Result<u32, StoreError> {
        self.save_draft_context(project_id, base_revision, expected_seq, draft, false)
            .await
    }

    /// Explicit source rebind / changed production workspace needs a new generation
    /// even when the course text is identical. Ordinary save is idempotent.
    pub async fn save_draft_context(
        &self,
        project_id: &str,
        base_revision: u32,
        expected_seq: u32,
        draft: &DraftCourse,
        context_changed: bool,
    ) -> Result<u32, StoreError> {
        self.save_draft_edit(
            project_id,
            base_revision,
            expected_seq,
            draft,
            context_changed,
            None,
        )
        .await
    }

    /// Inspect a bounded, exact local generation for *editing recovery only*. The
    /// caller still selects the active revision from SQLite and verifies draft/source.
    pub fn edit_generation(
        &self,
        id: &str,
        rev: u32,
        seq: u32,
    ) -> Option<(DraftCourse, Option<String>)> {
        uuid::Uuid::parse_str(id).ok()?;
        let s = snapshot::read_slot(&self.revision_dir(id, rev), id, rev, seq)?;
        let d = serde_json::from_str(&s.draft_json).ok()?;
        let edit = snapshot::read_edit(&self.revision_dir(id, rev), &s.receipt);
        Some((d, edit))
    }

    pub async fn save_draft_edit(
        &self,
        project_id: &str,
        base_revision: u32,
        expected_seq: u32,
        draft: &DraftCourse,
        context_changed: bool,
        edit: Option<String>,
    ) -> Result<u32, StoreError> {
        self.ensure_writable()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let row = sqlx::query(
            "SELECT p.active_rev, p.archived_at, r.draft_seq, r.state, r.plan_sha
             FROM projects p JOIN revisions r ON r.project_id = p.id AND r.rev = p.active_rev
             WHERE p.id = ?1",
        )
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::NotFound(project_id.to_owned()))?;
        let actual_rev = row.try_get("active_rev")?;
        let actual_seq = row.try_get("draft_seq")?;
        let conflict = || StoreError::RevisionConflict {
            expected_rev: base_revision,
            expected_seq,
            actual_rev,
            actual_seq,
        };
        if actual_rev != base_revision || expected_seq != actual_seq {
            return Err(conflict());
        }
        if row.try_get::<String, _>("state")? != "draft"
            || row.try_get::<Option<String>, _>("archived_at")?.is_some()
        {
            return Err(StoreError::FrozenRevision(base_revision));
        }

        let new_seq = actual_seq.checked_add(1).ok_or_else(conflict)?;
        let dir = self.revision_dir(project_id, base_revision);
        let sha: Option<String> = row.try_get("plan_sha")?;
        let committed = |access| {
            Snapshot::committed(
                &dir,
                project_id,
                base_revision,
                actual_seq,
                sha.as_deref(),
                access,
            )
        };
        let current = committed(Access::BeforeSave)?;
        if !context_changed && serde_json::from_str::<DraftCourse>(&current.draft_json)? == *draft {
            tx.commit().await?;
            return Ok(actual_seq);
        }
        let now = Utc::now().to_rfc3339();
        let next = Snapshot::new(
            project_id,
            base_revision,
            new_seq,
            serde_json::to_string_pretty(draft)?,
            &now,
        );
        let res = sqlx::query(
            "UPDATE revisions SET draft_seq = ?1, plan_sha = ?2
             WHERE project_id = ?3 AND rev = ?4 AND draft_seq = ?5 AND state = 'draft'",
        )
        .bind(i64::from(new_seq))
        .bind(&next.receipt.draft_sha256)
        .bind(project_id)
        .bind(i64::from(base_revision))
        .bind(i64::from(expected_seq))
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() != 1 {
            return Err(conflict());
        }
        sqlx::query("UPDATE projects SET updated_at = ?1, title = ?3 WHERE id = ?2")
            .bind(&now)
            .bind(project_id)
            .bind(&draft.title)
            .execute(&mut *tx)
            .await?;
        if let Err(err) = next.stage_edit(&dir, edit.as_deref()) {
            let _ = committed(Access::Recover); // restore a receipt if only its replacement succeeded
            return Err(err);
        }
        if let Err(err) = tx.commit().await {
            // Reacquire the lock and consult the actual pointer; a different
            // writer may already have succeeded by the time we regain it.
            let _ = self.load_verified_draft(project_id, base_revision).await;
            return Err(err.into());
        }
        Ok(new_seq)
    }

    /// Freeze only a verified committed snapshot, never a concurrent mirror.
    pub async fn freeze_revision(&self, project_id: &str, rev: u32) -> Result<String, StoreError> {
        self.ensure_writable()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        Self::require_active(&mut tx, project_id).await?;
        let source = self
            .verified_snapshot(&mut tx, project_id, rev, Access::Recover)
            .await?;
        let digest = source.receipt.draft_sha256;
        let res = sqlx::query(
            "UPDATE revisions SET state = 'frozen', plan_sha = ?1 WHERE project_id = ?2 AND rev = ?3 AND state = 'draft'",
        )
        .bind(&digest)
        .bind(project_id)
        .bind(i64::from(rev))
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() != 1 {
            return Err(StoreError::FrozenRevision(rev));
        }
        tx.commit().await?;
        Ok(digest)
    }

    /// Copy only a verified revision; project.json mirrors the SQLite pointer.
    pub async fn fork_revision(&self, project_id: &str, from_rev: u32) -> Result<u32, StoreError> {
        self.fork_at(project_id, from_rev, None, None, |_, _, _| Ok(()))
            .await
    }
    /// User-visible copy requires this exact, saved, currently active revision.
    pub async fn fork_current_revision(
        &self,
        project_id: &str,
        from_rev: u32,
        seq: u32,
    ) -> Result<u32, StoreError> {
        self.fork_current_with(project_id, from_rev, seq, None, |_, _, _| Ok(()))
            .await
    }
    /// Stage and verify caller-owned version assets while SQLite still points at the old revision.
    /// Uncommitted directories are never addressable as revisions; retries allocate a fresh name.
    pub async fn fork_current_with(
        &self,
        project_id: &str,
        from_rev: u32,
        seq: u32,
        cursor: Option<(&str, Option<&str>)>,
        prepare: impl FnOnce(u32, &Path, &str) -> Result<(), StoreError> + Send,
    ) -> Result<u32, StoreError> {
        self.fork_at(project_id, from_rev, Some(seq), cursor, prepare)
            .await
    }
    async fn fork_at(
        &self,
        project_id: &str,
        from_rev: u32,
        expected_seq: Option<u32>,
        cursor: Option<(&str, Option<&str>)>,
        prepare: impl FnOnce(u32, &Path, &str) -> Result<(), StoreError> + Send,
    ) -> Result<u32, StoreError> {
        self.ensure_writable()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        Self::require_active(&mut tx, project_id).await?;
        if let Some(seq) = expected_seq {
            let busy: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE project_id=? AND ended_at IS NULL)",
            )
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await?;
            if busy {
                return Err(StoreError::ProjectBusy);
            }
            let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM projects p JOIN revisions r ON p.id=r.project_id AND p.active_rev=r.rev WHERE p.id=? AND r.rev=? AND r.draft_seq=? AND p.archived_at IS NULL)").bind(project_id).bind(from_rev).bind(seq).fetch_one(&mut *tx).await?;
            if !valid {
                return Err(StoreError::LibraryConflict);
            }
        }
        let source = self
            .verified_snapshot(&mut tx, project_id, from_rev, Access::Recover)
            .await?;
        let meta_path = self.project_dir(project_id).join("project.json");
        let mut meta: ProjectMetadataFile = serde_json::from_slice(&fs::read(&meta_path)?)?;
        let row = sqlx::query(
            "SELECT source_sha, last_good_rev, (SELECT MAX(rev) FROM revisions WHERE project_id = ?1) AS max_rev
             FROM projects WHERE id = ?1"
        ).bind(project_id).fetch_one(&mut *tx).await?;
        let source_sha: String = row.try_get("source_sha")?;
        if meta.id != project_id || meta.schema_version != 1 || meta.source_sha256 != source_sha {
            return Err(StoreError::NotFound("project metadata mismatch".to_owned()));
        }
        let mut new_rev: u32 = row.try_get("max_rev")?;
        // A previous interrupted fork (or an unindexed user directory) may
        // occupy the next name. Do not overwrite or delete those files.
        let dst_dir = loop {
            new_rev = new_rev.checked_add(1).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "project revision exhausted",
                )
            })?;
            let path = self.revision_dir(project_id, new_rev);
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err.into()),
            }
        };
        let now = Utc::now().to_rfc3339();
        let fork = Snapshot::new(project_id, new_rev, 1, source.draft_json, &now);
        fork.stage(&dst_dir)?;
        prepare(new_rev, &dst_dir, &now)?;
        sqlx::query(
            "INSERT INTO revisions (project_id, rev, parent_rev, draft_seq, source_sha, plan_sha, speaker_rev, engine_sha, state, created_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, NULL, NULL, 'draft', ?6)",
        )
        .bind(project_id)
        .bind(i64::from(new_rev))
        .bind(i64::from(from_rev))
        .bind(&source_sha)
        .bind(&fork.receipt.draft_sha256)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE projects SET active_rev = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(i64::from(new_rev))
            .bind(&now)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        if let Some((step, unit)) = cursor {
            sqlx::query("UPDATE projects SET last_step=?,last_unit=? WHERE id=?")
                .bind(step)
                .bind(unit)
                .bind(project_id)
                .execute(&mut *tx)
                .await?;
        }
        meta.active_revision = new_rev;
        meta.last_good_revision = row.try_get("last_good_rev")?;
        meta.updated_at = now;
        atomic_write(&meta_path, &serde_json::to_vec_pretty(&meta)?)?;
        if let Err(err) = tx.commit().await {
            if let Ok(mut recovery) = self.pool.begin_with("BEGIN IMMEDIATE").await {
                let _ =
                    Self::sync_project_pointers(&self.data_root, &mut recovery, Some(project_id))
                        .await;
                let _ = recovery.commit().await;
            }
            return Err(err.into());
        }
        Ok(new_rev)
    }

    /// Only v1 writable stores may repair their mirrors or remove old staging files.
    pub async fn load_verified_draft(
        &self,
        project_id: &str,
        rev: u32,
    ) -> Result<(DraftCourse, u32), StoreError> {
        let (mut tx, access) = if self.read_only {
            (self.pool.begin().await?, Access::ReadOnly)
        } else {
            (
                self.pool.begin_with("BEGIN IMMEDIATE").await?,
                Access::Recover,
            )
        };
        let snapshot = self
            .verified_snapshot(&mut tx, project_id, rev, access)
            .await?;
        let draft = serde_json::from_str(&snapshot.draft_json)?;
        if !self.read_only {
            snapshot::cleanup_staging(&self.revision_dir(project_id, rev));
        }
        tx.commit().await?;
        Ok((draft, snapshot.receipt.draft_seq))
    }

    async fn require_active(conn: &mut SqliteConnection, id: &str) -> Result<(), StoreError> {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=? AND archived_at IS NULL)",
        )
        .bind(id)
        .fetch_one(conn)
        .await?;
        if !active {
            return Err(StoreError::LibraryConflict);
        }
        Ok(())
    }

    /// A reversible library flag, never a file move, deletion, or revision change.
    /// The desktop passes the row timestamp it displayed, so a stale list cannot
    /// archive a course that has since been edited or restored in another window.
    pub async fn set_project_archived(
        &self,
        id: &str,
        expected_update: Option<&str>,
        archive: bool,
    ) -> Result<String, StoreError> {
        self.ensure_writable()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if archive {
            let busy: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE project_id=? AND ended_at IS NULL)",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if busy {
                return Err(StoreError::ProjectBusy);
            }
        }
        let now = Utc::now().to_rfc3339();
        let res = sqlx::query(
            "UPDATE projects SET archived_at=CASE WHEN ?1 THEN ?2 ELSE NULL END, updated_at=?2
             WHERE id=?3 AND (archived_at IS NULL)=?1 AND (?4 IS NULL OR updated_at=?4)",
        )
        .bind(archive)
        .bind(&now)
        .bind(id)
        .bind(expected_update)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() != 1 {
            return Err(StoreError::LibraryConflict);
        }
        tx.commit().await?;
        Ok(now)
    }

    pub async fn archive_project(&self, project_id: &str) -> Result<(), StoreError> {
        self.set_project_archived(project_id, None, true).await?;
        Ok(())
    }
}
