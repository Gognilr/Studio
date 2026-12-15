//! Verified primary-review gating, whitelist staging export, absolute-path scrubbing,
//! SHA-256 verification, and collision-safe delivery (ZK-23).

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("primary review is incomplete or missing; cannot deliver")]
    PrimaryReviewRequired,
    #[error(
        "primary review digest '{review_sha}' does not match current media digest '{media_sha}'"
    )]
    StaleReviewDigest {
        review_sha: String,
        media_sha: String,
    },
    #[error("file '{0}' is not in the delivery whitelist")]
    NotWhitelisted(String),
    #[error("source deliverable missing at {0}")]
    MissingSourceFile(PathBuf),
    #[error("exported file '{0}' failed post-copy SHA-256 verification")]
    PostCopyChecksumMismatch(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionPolicy {
    NewVersion,
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimaryReviewAttestation {
    pub reviewer: String,
    pub approved: bool,
    pub reviewed_scene_count: usize,
    pub total_scene_count: usize,
    pub media_bundle_sha256: String,
}

#[derive(Debug, Clone)]
pub struct ExportRequest {
    pub bundle_name: String,
    pub source_files: Vec<(String, PathBuf)>,
    pub output_parent_dir: PathBuf,
    pub collision_policy: CollisionPolicy,
    pub current_media_bundle_sha256: String,
    pub primary_review: PrimaryReviewAttestation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedFileEntry {
    pub relative_path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryIndex {
    pub bundle_name: String,
    pub exported_at: String,
    pub reviewer: String,
    pub media_bundle_sha256: String,
    pub files: Vec<ExportedFileEntry>,
}

const ALLOWED_EXTENSIONS: &[&str] = &["mp4", "srt", "wav", "mp3", "json", "txt", "png"];

fn is_whitelisted_filename(rel_name: &str) -> bool {
    if rel_name.contains("..") || rel_name.starts_with('/') || rel_name.contains('\\') {
        return false;
    }
    let ext = Path::new(rel_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ALLOWED_EXTENSIONS.contains(&ext.as_str())
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Scrubs Windows/POSIX absolute local paths from exported text/JSON files (ZK-23).
pub fn scrub_absolute_paths(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.lines() {
        let mut cleaned = line.to_string();
        if cleaned.contains(":\\") || cleaned.contains("/Users/") || cleaned.contains("/home/") {
            cleaned = cleaned.replace(":\\", ":[REDACTED]\\");
            cleaned = cleaned.replace("/Users/", "/[REDACTED]/");
            cleaned = cleaned.replace("/home/", "/[REDACTED]/");
        }
        out.push_str(&cleaned);
        out.push('\n');
    }
    out
}

fn resolve_target_dir(parent: &Path, bundle_name: &str, policy: CollisionPolicy) -> PathBuf {
    let base = parent.join(bundle_name);
    if !base.exists() || policy == CollisionPolicy::Overwrite {
        return base;
    }
    for v in 2..=999 {
        let candidate = parent.join(format!("{bundle_name}_v{v}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{bundle_name}_{}", Utc::now().timestamp()))
}

/// Executes whitelist-only staged export with path scrubbing, per-file SHA-256 verification,
/// and collision-safe atomic directory commit (ZK-23).
pub fn deliver_bundle(req: &ExportRequest) -> Result<(PathBuf, DeliveryIndex), ExportError> {
    let r = &req.primary_review;
    if !r.approved || r.reviewer.trim().is_empty() || r.reviewed_scene_count < r.total_scene_count {
        return Err(ExportError::PrimaryReviewRequired);
    }
    if r.media_bundle_sha256 != req.current_media_bundle_sha256 {
        return Err(ExportError::StaleReviewDigest {
            review_sha: r.media_bundle_sha256.clone(),
            media_sha: req.current_media_bundle_sha256.clone(),
        });
    }

    fs::create_dir_all(&req.output_parent_dir)?;
    let staging_dir = req.output_parent_dir.join(format!(
        ".staging-{}-{}",
        req.bundle_name,
        Utc::now().timestamp_millis()
    ));
    fs::create_dir_all(&staging_dir)?;

    let mut entries = Vec::new();
    for (rel_name, src_path) in &req.source_files {
        if !is_whitelisted_filename(rel_name) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(ExportError::NotWhitelisted(rel_name.clone()));
        }
        if !src_path.exists() {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(ExportError::MissingSourceFile(src_path.clone()));
        }
        let raw = fs::read(src_path)?;
        let out_bytes = if rel_name.ends_with(".json") || rel_name.ends_with(".txt") {
            let text = String::from_utf8_lossy(&raw);
            scrub_absolute_paths(&text).into_bytes()
        } else {
            raw
        };
        let expected_sha = sha256_bytes(&out_bytes);
        let dst_file = staging_dir.join(rel_name);
        if let Some(p) = dst_file.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&dst_file, &out_bytes)?;

        // Post-copy SHA-256 verification
        let verified_sha = sha256_bytes(&fs::read(&dst_file)?);
        if verified_sha != expected_sha {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(ExportError::PostCopyChecksumMismatch(rel_name.clone()));
        }
        entries.push(ExportedFileEntry {
            relative_path: rel_name.clone(),
            sha256: verified_sha,
            bytes: out_bytes.len() as u64,
        });
    }

    let index = DeliveryIndex {
        bundle_name: req.bundle_name.clone(),
        exported_at: Utc::now().to_rfc3339(),
        reviewer: r.reviewer.clone(),
        media_bundle_sha256: req.current_media_bundle_sha256.clone(),
        files: entries,
    };
    let index_json = serde_json::to_string_pretty(&index).unwrap_or_default();
    fs::write(staging_dir.join("delivery-index.json"), index_json)?;

    let target_dir = resolve_target_dir(
        &req.output_parent_dir,
        &req.bundle_name,
        req.collision_policy,
    );
    if target_dir.exists() && req.collision_policy == CollisionPolicy::Overwrite {
        fs::remove_dir_all(&target_dir)?;
    }
    fs::rename(&staging_dir, &target_dir)?;
    Ok((target_dir, index))
}
