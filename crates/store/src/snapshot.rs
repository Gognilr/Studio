//! Bounded, double-buffered draft journal. SQLite's (revision, seq, hash) is the
//! commit pointer. A writer under BEGIN IMMEDIATE only replaces the *other*
//! slot, never the committed one. draft.json and its receipt remain compatible
//! mirrors, not a second authority. No per-keystroke archive grows unbounded.
use crate::{atomic_write, DraftReceipt, StoreError};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use studio_domain::sha256_hex;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub receipt: DraftReceipt,
    // Preserve the exact bytes hashed by older versions, including whitespace.
    pub draft_json: String,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Access {
    ReadOnly,
    Recover,
    BeforeSave,
}

fn slot(dir: &Path, seq: u32) -> PathBuf {
    dir.join(format!("draft.slot{}.json", seq % 2))
}

pub(super) fn read_slot(dir: &Path, id: &str, rev: u32, seq: u32) -> Option<Snapshot> {
    let data = fs::read(slot(dir, seq)).ok()?;
    let snapshot: Snapshot = serde_json::from_slice(&data).ok()?;
    let receipt = &snapshot.receipt;
    (receipt.project_id == id
        && receipt.revision == rev
        && receipt.draft_seq == seq
        && receipt.draft_sha256 == sha256_hex(snapshot.draft_json.as_bytes()))
    .then_some(snapshot)
}

const EDIT_LIMIT: usize = 2 * 1024 * 1024;
fn edit_slot(dir: &Path, seq: u32) -> PathBuf {
    dir.join(format!("editor.recovery.slot{}.json", seq % 2))
}

pub(super) fn read_edit(dir: &Path, receipt: &DraftReceipt) -> Option<String> {
    use std::io::Read;
    let path = edit_slot(dir, receipt.draft_seq);
    let canonical = path.canonicalize().ok()?;
    if canonical.parent() != Some(dir.canonicalize().ok()?.as_path())
        || canonical.file_name() != path.file_name()
    {
        return None;
    }
    let f = fs::File::open(canonical).ok()?;
    const LIMIT: u64 = EDIT_LIMIT as u64 * 6 + 4096; // escaped JSON envelope
    let metadata = f.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let (bound, hash, data): (DraftReceipt, String, String) =
        serde_json::from_slice(&bytes).ok()?;
    (bound == *receipt && data.len() <= EDIT_LIMIT && hash == sha256_hex(data.as_bytes()))
        .then_some(data)
}

impl Snapshot {
    pub fn new(id: &str, rev: u32, seq: u32, draft_json: String, saved_at: &str) -> Self {
        Self {
            receipt: DraftReceipt {
                project_id: id.to_owned(),
                revision: rev,
                draft_seq: seq,
                draft_sha256: sha256_hex(draft_json.as_bytes()),
                saved_at: saved_at.to_owned(),
            },
            draft_json,
        }
    }

    fn persist(&self, dir: &Path) -> Result<(), StoreError> {
        atomic_write(
            &slot(dir, self.receipt.draft_seq),
            &serde_json::to_vec(self)?,
        )
    }

    pub fn stage(&self, dir: &Path) -> Result<(), StoreError> {
        self.stage_edit(dir, None)
    }

    /// Publish the optional unsigned editing view in the OTHER slot before the
    /// associated draft and DB commit. Keep the original journal wire format for
    /// previous Studio versions. A stale companion cannot match a different receipt.
    pub(super) fn stage_edit(&self, dir: &Path, edit: Option<&str>) -> Result<(), StoreError> {
        let path = edit_slot(dir, self.receipt.draft_seq);
        if let Some(s) = edit {
            if s.len() > EDIT_LIMIT {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    "editing snapshot too large",
                )
                .into());
            }
            atomic_write(
                &path,
                &serde_json::to_vec(&(&self.receipt, sha256_hex(s.as_bytes()), s))?,
            )?;
        } else if path.try_exists()? {
            atomic_write(&path, b"null")?; // never resurrect an abandoned same-input attempt
        }
        self.persist(dir)?;
        self.publish(dir)
    }

    fn publish(&self, dir: &Path) -> Result<(), StoreError> {
        // If the receipt is locked, the visible old draft is still untouched.
        atomic_write(
            &dir.join("draft.receipt.json"),
            &serde_json::to_vec_pretty(&self.receipt)?,
        )?;
        atomic_write(&dir.join("draft.json"), self.draft_json.as_bytes())
    }

    /// Use only under the database writer lock, or with Access::ReadOnly.
    pub fn committed(
        dir: &Path,
        id: &str,
        rev: u32,
        seq: u32,
        sha: Option<&str>,
        access: Access,
    ) -> Result<Self, StoreError> {
        let conflict = || StoreError::RevisionConflict {
            expected_rev: rev,
            actual_rev: rev,
            expected_seq: seq,
            actual_seq: seq,
        };
        let draft_path = dir.join("draft.json");
        let receipt_path = dir.join("draft.receipt.json");
        let receipt = fs::read(&receipt_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<DraftReceipt>(&bytes).ok());
        // A v1 row with NULL plan_sha still requires the slot's independently
        // verified identity, sequence and receipt digest.
        let snapshot = read_slot(dir, id, rev, seq)
            .filter(|s| sha.is_none_or(|h| h == s.receipt.draft_sha256));
        let committed = if let Some(current) = snapshot {
            let stale_draft = match fs::read(&draft_path) {
                Ok(bytes) if bytes == current.draft_json.as_bytes() => false,
                Ok(bytes) => {
                    // Only roll back our own interrupted publication. Do not
                    // "repair" an unrelated edit by clobbering the user's file.
                    let known = [seq.checked_add(1), seq.checked_sub(1)]
                        .into_iter()
                        .flatten()
                        .any(|n| {
                            read_slot(dir, id, rev, n).is_some_and(|other| {
                                // A previous body manually pasted onto a current
                                // receipt is an external edit, not a pending save.
                                (n > seq || receipt.as_ref() == Some(&other.receipt))
                                    && bytes == other.draft_json.as_bytes()
                            })
                        });
                    if !known {
                        return Err(conflict());
                    }
                    true
                }
                Err(err) if err.kind() == ErrorKind::NotFound => true,
                Err(err) if access == Access::BeforeSave => return Err(err.into()),
                Err(_) => false, // locked mirror does not make a verified slot unreadable
            };
            if access != Access::ReadOnly {
                let repair = if stale_draft {
                    current.publish(dir)
                } else if receipt.as_ref() != Some(&current.receipt) {
                    atomic_write(&receipt_path, &serde_json::to_vec_pretty(&current.receipt)?)
                } else {
                    Ok(())
                };
                // A read may still use the committed slot on a full/locked disk.
                // A retry must repair the mirrors before reusing the other slot.
                if access == Access::BeforeSave {
                    repair?;
                }
            }
            current
        } else {
            // A v1 store predating the journal has only a draft and receipt.
            let raw = fs::read_to_string(&draft_path)?;
            let digest = sha256_hex(raw.as_bytes());
            let receipt = receipt.filter(|r| {
                r.project_id == id
                    && r.revision == rev
                    && r.draft_seq == seq
                    && r.draft_sha256 == digest
            });
            if sha.is_some_and(|h| h != digest) || (sha.is_none() && receipt.is_none()) {
                return Err(conflict());
            }
            let previous = Self {
                receipt: receipt.unwrap_or_else(|| DraftReceipt {
                    project_id: id.to_owned(),
                    revision: rev,
                    draft_seq: seq,
                    draft_sha256: digest,
                    saved_at: String::new(),
                }),
                draft_json: raw,
            };
            if access == Access::BeforeSave {
                // Seed the old committed slot before touching either legacy file.
                previous.persist(dir)?;
            }
            previous
        };
        Ok(committed)
    }
}

// Only recognize old Studio staging names; never sweep arbitrary user files.
pub(super) fn cleanup_staging(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(body) = name
            .to_str()
            .and_then(|n| n.strip_prefix("draft.seq"))
            .and_then(|n| n.strip_suffix(".staging.json"))
        else {
            continue;
        };
        let (seq, suffix) = body.split_once('.').unwrap_or((body, ""));
        if seq.parse::<u32>().is_ok()
            && (suffix.is_empty() || (suffix.len() == 32 && Uuid::parse_str(suffix).is_ok()))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
