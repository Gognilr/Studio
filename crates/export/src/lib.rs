//! Publish only the exact local files covered by a native machine receipt and
//! a subsequent scene-by-scene human review. IPC never deserializes this request.
pub mod diagnostics;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::Builder;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("primary review is incomplete or missing; cannot deliver")]
    PrimaryReviewRequired,
    #[error("machine recheck for this exact candidate is missing, blocked or superseded")]
    MachineReviewRequired,
    #[error("the plan or candidate files changed since verification")]
    StaleReviewDigest,
    #[error("empty, duplicate or incomplete delivery inventory")]
    InvalidInventory,
    #[error("invalid name or unsafe path in delivery")]
    UnsafePath,
    #[error("post-copy verification failed")]
    PostCopyChecksumMismatch,
    #[error("overwrite requires confirmation of the unchanged previous delivery")]
    OverwriteConfirmationRequired,
    #[error("could not restore the old delivery; preserved it at {0}")]
    RestoreRequired(PathBuf),
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid delivery manifest: {0}")]
    Manifest(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionPolicy {
    NewVersion,
    Overwrite,
}

/// Taken from the frozen course, never inferred from the number of selected files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaPlan {
    pub project_id: String,
    pub revision: u32,
    pub draft_seq: u32,
    pub job_id: String,
    pub course_plan_sha256: String,
    pub chapter_ids: Vec<u32>,
    pub scene_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineReview {
    pub receipt_id: String,
    pub media_bundle_sha256: String,
    pub checked_scene_ids: Vec<String>,
    pub passed: bool,
    pub unresolved_blockers: usize,
}

#[derive(Debug, Clone)]
pub struct PrimaryReviewAttestation {
    pub reviewer: String,
    pub approved: bool,
    pub reviewed_scene_ids: Vec<String>,
    pub basis: String,
    pub media_bundle_sha256: String,
    pub qc_receipt_id: String,
    pub continuous_human_listening_performed: bool,
    pub continuous_motion_watch_performed: bool,
}

#[derive(Debug, Clone)]
pub struct ExportRequest {
    pub bundle_name: String,
    pub plan: MediaPlan,
    pub source_files: Vec<(String, PathBuf)>,
    pub output_parent_dir: PathBuf,
    pub collision_policy: CollisionPolicy,
    /// Digest of the specific previous index the operator confirmed. A bool
    /// would silently apply an old confirmation to a later, different bundle.
    pub confirmed_index_sha256: Option<String>,
    pub machine_review: MachineReview,
    pub primary_review: PrimaryReviewAttestation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportedFileEntry {
    pub relative_path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryIndex {
    pub bundle_name: String,
    pub exported_at: String,
    pub reviewer: String,
    pub media_bundle_sha256: String,
    pub files: Vec<ExportedFileEntry>,
}

fn safe_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn safe_bundle_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 180
        && name == name.trim()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|tail| tail.chars().count() == 1 && "0123456789¹²³".contains(tail))
        })
}

fn safe_path(path: &Path) -> Result<(), ExportError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(ExportError::UnsafePath);
    }
    for part in path.ancestors() {
        let meta = match fs::symlink_metadata(part) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        if meta.is_symlink() {
            return Err(ExportError::UnsafePath);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(ExportError::UnsafePath);
            }
        }
    }
    Ok(())
}

fn same_coverage(expected: &[String], seen: &[String]) -> bool {
    let ids: BTreeSet<_> = expected.iter().collect();
    !ids.is_empty()
        && ids.len() == expected.len()
        && seen.len() == expected.len()
        && expected.iter().all(|id| safe_id(id))
        && seen == expected
}

/// Use deterministic, flat aliases for media. Never copy arbitrary JSON, logs,
/// profiles, keys or scripts merely because an extension is allowed.
fn validate_inventory(plan: &MediaPlan, files: &[(String, PathBuf)]) -> Result<(), ExportError> {
    if !safe_id(&plan.project_id)
        || !safe_id(&plan.job_id)
        || plan.revision == 0
        || plan.draft_seq == 0
        || plan.course_plan_sha256.len() != 64
        || !plan
            .course_plan_sha256
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || !same_coverage(&plan.scene_ids, &plan.scene_ids)
        || plan.chapter_ids.is_empty()
        || plan.chapter_ids.contains(&0)
    {
        return Err(ExportError::InvalidInventory);
    }
    let mut required = BTreeSet::from(["course.mp4".to_owned(), "course.srt".to_owned()]);
    for id in &plan.chapter_ids {
        for ext in ["mp4", "srt"] {
            if !required.insert(format!("chapter-{id}.{ext}")) {
                return Err(ExportError::InvalidInventory);
            }
        }
    }
    let mut paths = BTreeSet::new();
    for (name, path) in files {
        if !required.remove(name) {
            return Err(ExportError::InvalidInventory);
        }
        safe_path(path)?;
        if !path.is_file() || !paths.insert(fs::canonicalize(path)?) {
            return Err(ExportError::InvalidInventory);
        }
    }
    if !required.is_empty() {
        return Err(ExportError::InvalidInventory);
    }
    Ok(())
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// Optional process-local application I/O instrumentation, not physical disk traffic.
static MEASURED_HASH_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn measured_transfer_bytes() -> u64 {
    MEASURED_HASH_BYTES.load(std::sync::atomic::Ordering::Relaxed)
}
/// Stream large videos; never load an entire course into memory to hash it.
fn transfer(
    name: &str,
    path: &Path,
    mut dest: impl Write,
) -> Result<ExportedFileEntry, ExportError> {
    let mut src = File::open(path)?;
    let mut h = Sha256::new();
    let mut bytes = 0;
    let mut buf = [0u8; 65536];
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        dest.write_all(&buf[..n])?;
        bytes += n as u64;
    }
    if bytes == 0 {
        return Err(ExportError::InvalidInventory);
    }
    if std::env::var_os("STUDIO_S12_PROBE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        MEASURED_HASH_BYTES.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(ExportedFileEntry {
        relative_path: name.to_owned(),
        sha256: hex::encode(h.finalize()),
        bytes,
    })
}

fn digest(plan: &MediaPlan, mut entries: Vec<ExportedFileEntry>) -> Result<String, ExportError> {
    entries.sort_by(|l, r| l.relative_path.cmp(&r.relative_path));
    Ok(sha(&serde_json::to_vec(&(
        "studio-bundle-v1",
        plan,
        entries,
    ))?))
}

/// Call from the native verifier at review time, then bind both receipts to it.
pub fn source_inventory(
    plan: &MediaPlan,
    files: &[(String, PathBuf)],
) -> Result<Vec<ExportedFileEntry>, ExportError> {
    validate_inventory(plan, files)?;
    files
        .iter()
        .map(|(n, p)| transfer(n, p, io::sink()))
        .collect()
}
pub fn next_delivery_path(parent: &Path, name: &str) -> Result<PathBuf, ExportError> {
    if !safe_bundle_name(name) {
        return Err(ExportError::UnsafePath);
    }
    safe_path(parent)?;
    let mut i = 1u32;
    loop {
        let target = parent.join(if i == 1 {
            name.to_owned()
        } else {
            format!("{name}_v{i}")
        });
        if !target.try_exists()? {
            return Ok(target);
        }
        i = i.checked_add(1).ok_or(ExportError::InvalidInventory)?;
    }
}
pub fn media_bundle_sha256(
    plan: &MediaPlan,
    files: &[(String, PathBuf)],
) -> Result<String, ExportError> {
    validate_inventory(plan, files)?;
    digest(
        plan,
        files
            .iter()
            .map(|(n, p)| transfer(n, p, io::sink()))
            .collect::<Result<_, _>>()?,
    )
}

/// Do not expose the remainder of a local path (including the username).
pub fn scrub_absolute_paths(content: &str) -> String {
    if content.contains(['/', '\\', ':']) || content.chars().any(char::is_control) {
        "[REDACTED]".to_owned()
    } else {
        content.to_owned()
    }
}

/// Shared with the native signing boundary. Check raw controls before trimming.
pub fn valid_reviewer(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control)
}

fn verify_approvals(req: &ExportRequest, current: &str) -> Result<(), ExportError> {
    let q = &req.machine_review;
    let r = &req.primary_review;
    if !q.passed
        || q.unresolved_blockers != 0
        || !safe_id(&q.receipt_id)
        || !same_coverage(&req.plan.scene_ids, &q.checked_scene_ids)
    {
        return Err(ExportError::MachineReviewRequired);
    }
    if !r.approved
        || !r.continuous_human_listening_performed
        || !r.continuous_motion_watch_performed
        || !valid_reviewer(&r.reviewer)
        || r.basis.trim().is_empty()
        || !same_coverage(&req.plan.scene_ids, &r.reviewed_scene_ids)
        || r.qc_receipt_id != q.receipt_id
    {
        return Err(ExportError::PrimaryReviewRequired);
    }
    if q.media_bundle_sha256 != current || r.media_bundle_sha256 != current {
        return Err(ExportError::StaleReviewDigest);
    }
    Ok(())
}

const INDEX: &str = "delivery-index.json";

fn read_index(path: &Path) -> Result<(String, DeliveryIndex), ExportError> {
    let file = path.join(INDEX);
    safe_path(&file)?;
    if !file.is_file() || file.metadata()?.len() > 4 * 1024 * 1024 {
        return Err(ExportError::OverwriteConfirmationRequired);
    }
    let raw = fs::read(file)?;
    Ok((sha(&raw), serde_json::from_slice(&raw)?))
}

/// Verify this is still exactly the previous Studio export, with no unrelated
/// files. Only this digest can be used for an explicit overwrite confirmation.
pub fn existing_index_sha256(path: &Path) -> Result<String, ExportError> {
    Ok(verified_publication(path)?.0)
}
pub fn verified_publication(path: &Path) -> Result<(String, DeliveryIndex), ExportError> {
    let (hash, index) = read_index(path)?;
    if path.file_name().and_then(|s| s.to_str()) != Some(&index.bundle_name)
        || index.files.is_empty()
        || fs::read_dir(path)?.count() != index.files.len() + 1
    {
        return Err(ExportError::OverwriteConfirmationRequired);
    }
    let mut names = BTreeSet::new();
    for f in &index.files {
        let name = &f.relative_path;
        if !matches!(name.as_str(), "course.mp4" | "course.srt" | "review.json")
            && !name.strip_prefix("chapter-").is_some_and(|rest| {
                rest.split_once('.').is_some_and(|(id, ext)| {
                    id.parse::<u32>().is_ok() && matches!(ext, "srt" | "mp4")
                })
            })
        {
            return Err(ExportError::UnsafePath);
        }
        if !names.insert(name.clone()) {
            return Err(ExportError::InvalidInventory);
        }
        let file = path.join(name);
        safe_path(&file)?;
        if !file.is_file() || transfer(name, &file, io::sink())? != *f {
            return Err(ExportError::OverwriteConfirmationRequired);
        }
    }
    if !["course.mp4", "course.srt", "review.json"]
        .iter()
        .all(|name| names.contains(*name))
    {
        return Err(ExportError::InvalidInventory);
    }
    Ok((hash, index))
}

fn publish(
    staged: &Path,
    target: &Path,
    confirmation: Option<&str>,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), ExportError> {
    if !target.try_exists()? {
        if confirmation.is_some() {
            return Err(ExportError::OverwriteConfirmationRequired);
        }
        return Ok(rename(staged, target)?);
    }
    let confirmed = confirmation.ok_or(ExportError::OverwriteConfirmationRequired)?;
    if !target.is_dir() || existing_index_sha256(target)? != confirmed {
        return Err(ExportError::OverwriteConfirmationRequired);
    }
    // Move, never delete, the verified previous bundle before replacing it.
    let mut backup = Builder::new()
        .prefix(".studio-previous-")
        .tempdir_in(staged.parent().ok_or(ExportError::UnsafePath)?)?;
    let old = backup
        .path()
        .join(target.file_name().ok_or(ExportError::UnsafePath)?);
    fs::rename(target, &old)?;
    // Preserve the only old copy even if an I/O adapter panics.
    backup.disable_cleanup(true);
    // A failed publish or a race must leave the previous files recoverable.
    let result = match existing_index_sha256(&old) {
        Ok(hash) if hash == confirmed => rename(staged, target).map_err(ExportError::Io),
        _ => Err(ExportError::OverwriteConfirmationRequired),
    };
    if result.is_err() && fs::rename(&old, target).is_err() {
        return Err(ExportError::RestoreRequired(old));
    }
    backup.disable_cleanup(false);
    result
}

fn stage_report(staged: &Path, req: &ExportRequest) -> Result<ExportedFileEntry, ExportError> {
    let r = &req.primary_review;
    // Export a typed summary, not the raw internal review file or local basis.
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "reviewer":scrub_absolute_paths(&r.reviewer),
        "media_bundle_sha256":r.media_bundle_sha256,
        "reviewed_scene_count":r.reviewed_scene_ids.len(),
        "course_plan_sha256":req.plan.course_plan_sha256,
        "revision":req.plan.revision,
        "draft_seq":req.plan.draft_seq,
        "qc_receipt_id":r.qc_receipt_id,
        "continuous_human_listening_performed":r.continuous_human_listening_performed,
        "continuous_motion_watch_performed":r.continuous_motion_watch_performed
    }))?;
    write_checked(staged, "review.json", &bytes)
}

fn write_checked(dir: &Path, name: &str, bytes: &[u8]) -> Result<ExportedFileEntry, ExportError> {
    let path = dir.join(name);
    let mut f = File::create_new(&path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    let entry = transfer(name, &path, io::sink())?;
    if entry.sha256 != sha(bytes) {
        return Err(ExportError::PostCopyChecksumMismatch);
    }
    Ok(entry)
}

pub fn deliver_bundle(req: &ExportRequest) -> Result<(PathBuf, DeliveryIndex), ExportError> {
    deliver_bundle_guarded(req, |a, b| fs::rename(a, b))
}
/// Call the supplied publisher only for the final atomic rename, after QC and staging.
/// Desktop holds its current speaker grant through this boundary; a cancellation
/// leaves the old bundle intact and drops the private staging directory.
pub fn deliver_bundle_guarded(
    req: &ExportRequest,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(PathBuf, DeliveryIndex), ExportError> {
    if !safe_bundle_name(&req.bundle_name) {
        return Err(ExportError::UnsafePath);
    }
    safe_path(&req.output_parent_dir)?;
    let expected = media_bundle_sha256(&req.plan, &req.source_files)?;
    verify_approvals(req, &expected)?;
    fs::create_dir_all(&req.output_parent_dir)?;
    let base = req.output_parent_dir.join(&req.bundle_name);
    let target = match req.collision_policy {
        CollisionPolicy::Overwrite => {
            if req.confirmed_index_sha256.is_none() {
                return Err(ExportError::OverwriteConfirmationRequired);
            }
            base
        }
        CollisionPolicy::NewVersion => {
            let mut path = base;
            let mut n = 1u32;
            while path.try_exists()? {
                n = n.checked_add(1).ok_or(ExportError::InvalidInventory)?;
                path = req
                    .output_parent_dir
                    .join(format!("{}_v{n}", req.bundle_name));
            }
            path
        }
    };
    safe_path(&target)?;
    if target.exists() {
        let canonical = target.canonicalize()?;
        for (_, src) in &req.source_files {
            if src.canonicalize()?.starts_with(&canonical) {
                return Err(ExportError::UnsafePath);
            }
        }
    }
    let staging = Builder::new()
        .prefix(".studio-staging-")
        .tempdir_in(&req.output_parent_dir)?;
    let mut entries = Vec::new();
    for (name, src) in &req.source_files {
        let path = staging.path().join(name);
        let mut out = File::create_new(&path)?;
        let entry = transfer(name, src, &mut out)?;
        out.sync_all()?;
        drop(out);
        if transfer(name, &path, io::sink())? != entry {
            return Err(ExportError::PostCopyChecksumMismatch);
        }
        entries.push(entry);
    }
    verify_approvals(req, &digest(&req.plan, entries.clone())?)?;
    entries.push(stage_report(staging.path(), req)?);
    let index = DeliveryIndex {
        bundle_name: target
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(ExportError::UnsafePath)?
            .to_owned(),
        exported_at: Utc::now().to_rfc3339(),
        reviewer: scrub_absolute_paths(&req.primary_review.reviewer),
        media_bundle_sha256: expected,
        files: entries,
    };
    write_checked(staging.path(), INDEX, &serde_json::to_vec_pretty(&index)?)?;
    let confirmation = if req.collision_policy == CollisionPolicy::Overwrite {
        req.confirmed_index_sha256.as_deref()
    } else {
        None
    };
    publish(staging.path(), &target, confirmation, rename)?;
    Ok((target, index))
}

#[cfg(test)]
mod rollback {
    use super::*;

    #[test]
    fn failure_after_renaming_old_target_restores_the_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("bundle");
        let staged = dir.path().join("stage");
        fs::create_dir(&target).unwrap();
        fs::create_dir(&staged).unwrap();
        let files = ["course.mp4", "course.srt", "review.json"]
            .iter()
            .map(|name| write_checked(&target, name, b"previous").unwrap())
            .collect();
        let index = DeliveryIndex {
            bundle_name: "bundle".into(),
            exported_at: "now".into(),
            reviewer: "reviewer".into(),
            media_bundle_sha256: "a".repeat(64),
            files,
        };
        write_checked(&target, INDEX, &serde_json::to_vec(&index).unwrap()).unwrap();
        let previous = existing_index_sha256(&target).unwrap();
        let err = publish(&staged, &target, Some(&previous), |_, to| {
            assert!(!to.exists()); // real previous bundle has already moved
            Err(io::Error::other("injected publish failure"))
        })
        .unwrap_err();
        assert!(matches!(err, ExportError::Io(_)));
        assert_eq!(existing_index_sha256(&target).unwrap(), previous);
        assert_eq!(fs::read(target.join("course.mp4")).unwrap(), b"previous");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
