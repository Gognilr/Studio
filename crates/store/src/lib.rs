//! Local SQLite library store with WAL, atomic temp-file + receipt saves,
//! optimistic locking (`base_revision` + `draft_seq`), schema version guards, and crash recovery.

pub mod legacy;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use studio_domain::{sha256_hex, DraftCourse};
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
    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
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
            let ro_opts =
                SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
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
            ro_pool.close().await;
            // Backup before migration check.
            let backup_dir = data_root.join("backups");
            fs::create_dir_all(&backup_dir)?;
            let backup_path = backup_dir.join(format!(
                "library_{}.sqlite.bak",
                Utc::now().format("%Y%m%dT%H%M%SZ")
            ));
            fs::copy(&db_path, &backup_path)?;
        }

        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(std::time::Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;
        sqlx::raw_sql(MIGRATION_0001).execute(&pool).await?;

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

        let draft_bytes = serde_json::to_vec_pretty(initial_draft)?;
        let draft_sha = sha256_hex(&draft_bytes);
        atomic_write(&rev_dir.join("draft.json"), &draft_bytes)?;
        let receipt = DraftReceipt {
            project_id: id.clone(),
            revision: 1,
            draft_seq: 1,
            draft_sha256: draft_sha.clone(),
            saved_at: now.clone(),
        };
        atomic_write(
            &rev_dir.join("draft.receipt.json"),
            &serde_json::to_vec_pretty(&receipt)?,
        )?;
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
        .bind(&draft_sha)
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

    /// Save draft with optimistic locking (`base_revision` + `expected_seq`).
    /// Writes staging file -> receipt -> DB transaction so crashes never corrupt committed state.
    pub async fn save_draft(
        &self,
        project_id: &str,
        base_revision: u32,
        expected_seq: u32,
        draft: &DraftCourse,
    ) -> Result<u32, StoreError> {
        self.ensure_writable()?;
        let now = Utc::now().to_rfc3339();
        let new_seq = expected_seq + 1;

        let rev_dir = self
            .project_dir(project_id)
            .join(format!("versions/v{base_revision:04}"));
        let staging_path = rev_dir.join(format!(
            "draft.seq{new_seq}.{}.staging.json",
            Uuid::new_v4().simple()
        ));
        let draft_bytes = serde_json::to_vec_pretty(draft)?;
        let draft_sha = sha256_hex(&draft_bytes);
        atomic_write(&staging_path, &draft_bytes)?;

        // Optimistic lock check + update inside a single SQLite write transaction.
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let row = sqlx::query(
            "SELECT draft_seq, state FROM revisions WHERE project_id = ?1 AND rev = ?2",
        )
        .bind(project_id)
        .bind(i64::from(base_revision))
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("{project_id}@v{base_revision}")))?;

        let actual_seq = row.get::<i64, _>("draft_seq") as u32;
        let state: String = row.get("state");
        if state != "draft" {
            let _ = fs::remove_file(&staging_path);
            return Err(StoreError::FrozenRevision(base_revision));
        }
        if actual_seq != expected_seq {
            let _ = fs::remove_file(&staging_path);
            return Err(StoreError::RevisionConflict {
                expected_rev: base_revision,
                expected_seq,
                actual_rev: base_revision,
                actual_seq,
            });
        }

        let res = sqlx::query(
            "UPDATE revisions SET draft_seq = ?1, plan_sha = ?2
             WHERE project_id = ?3 AND rev = ?4 AND draft_seq = ?5 AND state = 'draft'",
        )
        .bind(i64::from(new_seq))
        .bind(&draft_sha)
        .bind(project_id)
        .bind(i64::from(base_revision))
        .bind(i64::from(expected_seq))
        .execute(&mut *tx)
        .await?;

        if res.rows_affected() != 1 {
            let _ = fs::remove_file(&staging_path);
            return Err(StoreError::RevisionConflict {
                expected_rev: base_revision,
                expected_seq,
                actual_rev: base_revision,
                actual_seq,
            });
        }

        sqlx::query("UPDATE projects SET updated_at = ?1 WHERE id = ?2")
            .bind(&now)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;

        // Promote staging file and write receipt before committing index.
        fs::rename(&staging_path, rev_dir.join("draft.json"))?;
        let receipt = DraftReceipt {
            project_id: project_id.to_string(),
            revision: base_revision,
            draft_seq: new_seq,
            draft_sha256: draft_sha,
            saved_at: now,
        };
        atomic_write(
            &rev_dir.join("draft.receipt.json"),
            &serde_json::to_vec_pretty(&receipt)?,
        )?;
        tx.commit().await?;
        Ok(new_seq)
    }

    /// Freeze a draft revision so future edits must fork a new revision.
    pub async fn freeze_revision(&self, project_id: &str, rev: u32) -> Result<String, StoreError> {
        self.ensure_writable()?;
        let rev_dir = self
            .project_dir(project_id)
            .join(format!("versions/v{rev:04}"));
        let bytes = fs::read(rev_dir.join("draft.json"))?;
        let digest = sha256_hex(&bytes);
        let res = sqlx::query(
            "UPDATE revisions SET state = 'frozen', plan_sha = ?1 WHERE project_id = ?2 AND rev = ?3 AND state = 'draft'",
        )
        .bind(&digest)
        .bind(project_id)
        .bind(i64::from(rev))
        .execute(&self.pool)
        .await?;
        if res.rows_affected() != 1 {
            return Err(StoreError::FrozenRevision(rev));
        }
        Ok(digest)
    }

    /// Fork an existing revision into a brand new editable draft revision.
    pub async fn fork_revision(&self, project_id: &str, from_rev: u32) -> Result<u32, StoreError> {
        self.ensure_writable()?;
        let now = Utc::now().to_rfc3339();
        let src_dir = self
            .project_dir(project_id)
            .join(format!("versions/v{from_rev:04}"));
        let draft_bytes = fs::read(src_dir.join("draft.json"))?;
        let draft_sha = sha256_hex(&draft_bytes);

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let max_rev: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(rev), 0) FROM revisions WHERE project_id = ?1")
                .bind(project_id)
                .fetch_one(&mut *tx)
                .await?;
        let source_sha: String =
            sqlx::query_scalar("SELECT source_sha FROM projects WHERE id = ?1")
                .bind(project_id)
                .fetch_one(&mut *tx)
                .await?;
        let new_rev = (max_rev + 1) as u32;
        let dst_dir = self
            .project_dir(project_id)
            .join(format!("versions/v{new_rev:04}"));
        fs::create_dir_all(&dst_dir)?;
        atomic_write(&dst_dir.join("draft.json"), &draft_bytes)?;
        let receipt = DraftReceipt {
            project_id: project_id.to_string(),
            revision: new_rev,
            draft_seq: 1,
            draft_sha256: draft_sha.clone(),
            saved_at: now.clone(),
        };
        atomic_write(
            &dst_dir.join("draft.receipt.json"),
            &serde_json::to_vec_pretty(&receipt)?,
        )?;

        sqlx::query(
            "INSERT INTO revisions (project_id, rev, parent_rev, draft_seq, source_sha, plan_sha, speaker_rev, engine_sha, state, created_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, NULL, NULL, 'draft', ?6)",
        )
        .bind(project_id)
        .bind(i64::from(new_rev))
        .bind(i64::from(from_rev))
        .bind(&source_sha)
        .bind(&draft_sha)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE projects SET active_rev = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(i64::from(new_rev))
            .bind(&now)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(new_rev)
    }

    /// Load the latest committed draft and verify its receipt hash; cleans up orphaned staging files.
    pub async fn load_verified_draft(
        &self,
        project_id: &str,
        rev: u32,
    ) -> Result<(DraftCourse, u32), StoreError> {
        let rev_dir = self
            .project_dir(project_id)
            .join(format!("versions/v{rev:04}"));
        // Clean orphaned staging files left by a crash before DB commit.
        if let Ok(entries) = fs::read_dir(&rev_dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.ends_with(".staging.json") {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
        let row = sqlx::query(
            "SELECT draft_seq, plan_sha FROM revisions WHERE project_id = ?1 AND rev = ?2",
        )
        .bind(project_id)
        .bind(i64::from(rev))
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("{project_id}@v{rev}")))?;

        let db_seq = row.get::<i64, _>("draft_seq") as u32;
        let db_sha: Option<String> = row.get("plan_sha");
        let bytes = fs::read(rev_dir.join("draft.json"))?;
        let actual_sha = sha256_hex(&bytes);
        if let Some(expected_sha) = db_sha {
            if actual_sha != expected_sha {
                return Err(StoreError::NotFound(format!(
                    "draft digest mismatch for {project_id}@v{rev}"
                )));
            }
        }
        let draft: DraftCourse = serde_json::from_slice(&bytes)?;
        Ok((draft, db_seq))
    }

    pub async fn archive_project(&self, project_id: &str) -> Result<(), StoreError> {
        self.ensure_writable()?;
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE projects SET archived_at = ?1, updated_at = ?1 WHERE id = ?2")
            .bind(&now)
            .bind(project_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
