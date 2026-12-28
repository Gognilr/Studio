//! Versioned IPC envelopes, scoped read-only file tokens, and SQLite-backed
//! idempotent job orchestration with monotonic `studio://job` event sequencing.

pub mod graph;
mod preflight;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use studio_store::{StoreError, StudioStore};
use thiserror::Error;
use uuid::Uuid;

pub const IPC_PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpcRequest<T> {
    pub v: u32,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_seq: Option<u32>,
    pub body: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpcErrorBody {
    pub code: String,
    pub stage: Option<String>,
    pub retryable: bool,
    pub page: Option<u32>,
    pub unit_id: Option<String>,
    pub message: String,
    pub action: Option<String>,
    pub trace_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IpcResponse<T> {
    Ok {
        ok: bool,
        data: T,
        revision: Option<u32>,
        draft_seq: Option<u32>,
    },
    Err {
        ok: bool,
        error: IpcErrorBody,
    },
}

impl<T> IpcResponse<T> {
    pub fn success(data: T, revision: Option<u32>, draft_seq: Option<u32>) -> Self {
        Self::Ok {
            ok: true,
            data,
            revision,
            draft_seq,
        }
    }

    pub fn failure(
        code: &str,
        message: impl Into<String>,
        retryable: bool,
        action: Option<&str>,
    ) -> Self {
        Self::Err {
            ok: false,
            error: IpcErrorBody {
                code: code.to_string(),
                stage: None,
                retryable,
                page: None,
                unit_id: None,
                message: message.into(),
                action: action.map(str::to_string),
                trace_id: Uuid::new_v4().to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileTokenPurpose {
    LegacyReadOnlyDir,
    DeckSource,
    SlideImage,
    SpeakerAudio,
    MediaReadOnly,
    ExportDir,
}

#[derive(Debug, Clone)]
struct TokenEntry {
    path: PathBuf,
    purpose: FileTokenPurpose,
    project_id: Option<String>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub enum TokenError {
    #[error("INVALID_TOKEN: token not found")]
    NotFound,
    #[error("TOKEN_EXPIRED: token expired")]
    Expired,
    #[error("TOKEN_SCOPE_MISMATCH: purpose or project mismatch")]
    ScopeMismatch,
    #[error("UNSAFE_PATH: {0}")]
    UnsafePath(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Short-lived, purpose- and project-scoped file handle registry.
/// Frontend never passes raw filesystem paths to backend commands.
#[derive(Debug, Default)]
pub struct FileRefRegistry {
    entries: Mutex<HashMap<String, TokenEntry>>,
}

impl FileRefRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a canonicalized path with optional allowed root boundary.
    /// Rejects symlinks/reparse points and paths escaping `allowed_root`.
    pub fn register(
        &self,
        raw_path: &Path,
        allowed_root: Option<&Path>,
        purpose: FileTokenPurpose,
        project_id: Option<String>,
        ttl_seconds: i64,
    ) -> Result<String, TokenError> {
        let meta = fs::symlink_metadata(raw_path)?;
        if meta.file_type().is_symlink() {
            return Err(TokenError::UnsafePath(
                "symlinks/reparse points are rejected".to_string(),
            ));
        }
        let canon = fs::canonicalize(raw_path)?;
        if let Some(root) = allowed_root {
            let canon_root = fs::canonicalize(root)?;
            if !canon.starts_with(&canon_root) {
                return Err(TokenError::UnsafePath(
                    "path escapes allowed root".to_string(),
                ));
            }
        }
        let token = format!("fref_{}", Uuid::new_v4().simple());
        let entry = TokenEntry {
            path: canon,
            purpose,
            project_id,
            expires_at: Utc::now() + Duration::seconds(ttl_seconds),
        };
        self.entries
            .lock()
            .expect("token mutex poisoned")
            .insert(token.clone(), entry);
        Ok(token)
    }

    /// Resolve a token only if valid, unexpired, and matching expected purpose & project scope.
    pub fn resolve(
        &self,
        token: &str,
        expected_purpose: FileTokenPurpose,
        expected_project_id: Option<&str>,
    ) -> Result<PathBuf, TokenError> {
        let guard = self.entries.lock().expect("token mutex poisoned");
        let entry = guard.get(token).ok_or(TokenError::NotFound)?;
        if Utc::now() > entry.expires_at {
            return Err(TokenError::Expired);
        }
        if entry.purpose != expected_purpose {
            return Err(TokenError::ScopeMismatch);
        }
        if let Some(req_proj) = expected_project_id {
            if entry.project_id.as_deref() != Some(req_proj) {
                return Err(TokenError::ScopeMismatch);
            }
        }
        Ok(entry.path.clone())
    }

    pub fn revoke(&self, token: &str) {
        self.entries
            .lock()
            .expect("token mutex poisoned")
            .remove(token);
    }
}

/// Persisted `studio://job` event payload with strictly monotonic per-job `seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobEvent {
    pub v: u32,
    pub job_id: String,
    pub project_id: String,
    pub revision: u32,
    pub seq: u64,
    pub stage: String,
    pub status: String,
    pub unit_id: Option<String>,
    pub done: u32,
    pub total: Option<u32>,
    pub event: String,
    pub at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSnapshot {
    pub job_id: String,
    pub project_id: String,
    pub revision: u32,
    pub kind: String,
    pub state: String,
    pub attempt: u32,
    pub last_seq: u64,
    pub error_code: Option<String>,
}

#[derive(Debug, Error)]
pub enum JobError {
    #[error("PREVIOUS_WORKER_ACTIVE: previous project job has no confirmed terminal event")]
    PreviousWorkerActive,
    #[error("REVISION_CONFLICT: project revision or draft sequence changed")]
    StaleCandidate,
    #[error("INVALID_JOB: invalid or read-only project, request or draft")]
    InvalidJob,
    #[error("JOB_CLOSED: cannot amend a terminal job")]
    Terminal,
    #[error("DEDUP_CONFLICT: request_id already used with different payload")]
    DedupConflict,
    #[error("JOB_NOT_FOUND: {0}")]
    NotFound(String),
    #[error("Store error: {0}")]
    Store(#[from] StoreError),
    #[error("SQLite error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Compile-time boundary separating production adapters from dev-only fixture adapters.
pub trait EngineAdapter: Send + Sync {
    fn adapter_name(&self) -> &'static str;
    fn is_fixture(&self) -> bool;
}

pub struct ProductionEngineAdapter;

impl EngineAdapter for ProductionEngineAdapter {
    fn adapter_name(&self) -> &'static str {
        "production-local-engine"
    }
    fn is_fixture(&self) -> bool {
        false
    }
}

#[cfg(feature = "fixture-adapter")]
pub struct FixtureEngineAdapter;

#[cfg(feature = "fixture-adapter")]
impl EngineAdapter for FixtureEngineAdapter {
    fn adapter_name(&self) -> &'static str {
        "dev-fixture-adapter"
    }
    fn is_fixture(&self) -> bool {
        true
    }
}

/// SQLite-backed idempotent job manager.
pub struct JobManager {
    store: StudioStore,
}

impl JobManager {
    pub fn new(store: StudioStore) -> Self {
        Self { store }
    }

    /// Start a job idempotently keyed by `request_id`.
    /// Replaying the exact same `(request_id, project_id, revision, kind)` returns the existing job.
    /// Reusing `request_id` with different parameters returns `DEDUP_CONFLICT`.
    pub async fn start_job(
        &self,
        request_id: &str,
        project_id: &str,
        revision: u32,
        kind: &str,
    ) -> Result<(JobSnapshot, bool), JobError> {
        if self.store.is_read_only() || request_id.trim().is_empty() || kind.trim().is_empty() {
            return Err(JobError::InvalidJob);
        }
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let dedup_key = format!("req:{request_id}");

        let existing = sqlx::query(
            "SELECT id, project_id, rev, kind, state, attempt, last_seq, error_code
             FROM jobs WHERE dedup_key = ?1",
        )
        .bind(&dedup_key)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(row) = existing {
            let ex_proj: String = row.get("project_id");
            let ex_rev = row.get::<i64, _>("rev") as u32;
            let ex_kind: String = row.get("kind");
            if ex_proj != project_id || ex_rev != revision || ex_kind != kind {
                return Err(JobError::DedupConflict);
            }
            return Ok((
                JobSnapshot {
                    job_id: row.get("id"),
                    project_id: ex_proj,
                    revision: ex_rev,
                    kind: ex_kind,
                    state: row.get("state"),
                    attempt: row.get::<i64, _>("attempt") as u32,
                    last_seq: row.get::<i64, _>("last_seq") as u64,
                    error_code: row.get("error_code"),
                },
                true,
            ));
        }

        let job_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let current = sqlx::query_scalar::<_, i64>(
            "SELECT active_rev FROM projects WHERE id=?1 AND archived_at IS NULL",
        )
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?;
        if current != Some(i64::from(revision)) {
            return Err(JobError::StaleCandidate);
        }
        sqlx::query(
            "INSERT INTO jobs (id, project_id, rev, kind, state, attempt, dedup_key, cancel_mode, last_seq, error_code, started_at, ended_at)
             VALUES (?1, ?2, ?3, ?4, 'queued', 1, ?5, NULL, 0, NULL, ?6, NULL)",
        )
        .bind(&job_id)
        .bind(project_id)
        .bind(i64::from(revision))
        .bind(kind)
        .bind(&dedup_key)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        let snap = JobSnapshot {
            job_id,
            project_id: project_id.to_string(),
            revision,
            kind: kind.to_string(),
            state: "queued".to_string(),
            attempt: 1,
            last_seq: 0,
            error_code: None,
        };
        Ok((snap, false))
    }

    /// Persist a new job event with transactionally incremented `seq` BEFORE emitting to UI.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_event(
        &self,
        job_id: &str,
        stage: &str,
        status: &str,
        unit_id: Option<&str>,
        done: u32,
        total: Option<u32>,
        event_name: &str,
    ) -> Result<JobEvent, JobError> {
        let now = Utc::now();
        if self.store.is_read_only() {
            return Err(JobError::InvalidJob);
        }
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let row = sqlx::query("SELECT project_id, rev, last_seq, ended_at FROM jobs WHERE id = ?1")
            .bind(job_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| JobError::NotFound(job_id.to_string()))?;

        if row.try_get::<Option<String>, _>("ended_at")?.is_some() {
            return Err(JobError::Terminal);
        }
        let project_id: String = row.get("project_id");
        let revision = row.get::<i64, _>("rev") as u32;
        let next_seq = (row.get::<i64, _>("last_seq") + 1) as u64;

        let ev = JobEvent {
            v: IPC_PROTOCOL_VERSION,
            job_id: job_id.to_string(),
            project_id: project_id.clone(),
            revision,
            seq: next_seq,
            stage: stage.to_string(),
            status: status.to_string(),
            unit_id: unit_id.map(str::to_string),
            done,
            total,
            event: event_name.to_string(),
            at_ms: now.timestamp_millis(),
        };
        let safe_payload = serde_json::to_string(&ev)?;

        sqlx::query(
            "INSERT INTO events (job_id, seq, project_id, revision, event_type, safe_payload, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(job_id)
        .bind(next_seq as i64)
        .bind(&project_id)
        .bind(i64::from(revision))
        .bind(event_name)
        .bind(&safe_payload)
        .bind(now.to_rfc3339())
        .execute(&mut *tx)
        .await?;

        let ended_at = if matches!(status, "succeeded" | "cancelled" | "failed") {
            Some(now.to_rfc3339())
        } else {
            None
        };
        sqlx::query(
            "UPDATE jobs SET last_seq = ?1, state = ?2, ended_at = COALESCE(?3, ended_at) WHERE id = ?4",
        )
        .bind(next_seq as i64)
        .bind(status)
        .bind(ended_at)
        .bind(job_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(ev)
    }

    /// Last twenty positive, adjacent boundary/end pairs per cache class on this local
    /// account, from other jobs in this project only. Never expose historical job/unit IDs.
    pub async fn prior_render_samples(
        &self,
        project: &str,
        current: &str,
        kind: &str,
    ) -> Result<Vec<i64>, JobError> {
        if !matches!(kind, "unit_reused" | "unit_computed") {
            return Ok(vec![]);
        }
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT json_extract(b.safe_payload,'$.at_ms') - json_extract(a.safe_payload,'$.at_ms') AS elapsed
             FROM events b JOIN events a ON a.job_id=b.job_id AND a.seq+1=b.seq
             WHERE b.project_id=?1 AND b.job_id<>?2 AND b.event_type=?3 AND a.event_type='processing_unit'
             AND json_extract(a.safe_payload,'$.stage')='render' AND json_extract(b.safe_payload,'$.stage')='render'
             AND json_extract(a.safe_payload,'$.status')='running' AND json_extract(b.safe_payload,'$.status')='running'
             AND json_extract(a.safe_payload,'$.unit_id')=json_extract(b.safe_payload,'$.unit_id')
             AND json_extract(b.safe_payload,'$.at_ms')>json_extract(a.safe_payload,'$.at_ms')
             ORDER BY b.created_at DESC,b.rowid DESC LIMIT 20"
        ).bind(project).bind(current).bind(kind).fetch_all(self.store.pool()).await?;
        Ok(rows.into_iter().rev().collect())
    }

    /// Fetch missing events strictly after `after_seq` for UI gap recovery.
    pub async fn events_after(
        &self,
        job_id: &str,
        after_seq: u64,
    ) -> Result<Vec<JobEvent>, JobError> {
        let rows = sqlx::query(
            "SELECT safe_payload FROM events WHERE job_id = ?1 AND seq > ?2 ORDER BY seq ASC",
        )
        .bind(job_id)
        .bind(after_seq as i64)
        .fetch_all(self.store.pool())
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let raw: String = r.get("safe_payload");
            out.push(serde_json::from_str(&raw)?);
        }
        Ok(out)
    }

    pub async fn snapshot(&self, job_id: &str) -> Result<JobSnapshot, JobError> {
        let row = sqlx::query(
            "SELECT id, project_id, rev, kind, state, attempt, last_seq, error_code FROM jobs WHERE id = ?1",
        )
        .bind(job_id)
        .fetch_optional(self.store.pool())
        .await?
        .ok_or_else(|| JobError::NotFound(job_id.to_string()))?;

        Ok(JobSnapshot {
            job_id: row.get("id"),
            project_id: row.get("project_id"),
            revision: row.get::<i64, _>("rev") as u32,
            kind: row.get("kind"),
            state: row.get("state"),
            attempt: row.get::<i64, _>("attempt") as u32,
            last_seq: row.get::<i64, _>("last_seq") as u64,
            error_code: row.get("error_code"),
        })
    }
}
