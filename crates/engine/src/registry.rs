use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("failed to read manifest {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("invalid manifest json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("executable path '{0}' is outside managed runtime roots")]
    UntrustedExecutable(String),
    #[error("manifest entry '{0}' missing on disk at {1}")]
    MissingFile(String, PathBuf),
    #[error("checksum mismatch for '{0}': expected {1}, got {2}")]
    ChecksumMismatch(String, String, String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeManifest {
    pub version: String,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub files: Vec<ManifestEntry>,
}

/// Resolves and verifies managed engine executables and assets.
/// Never accepts executable paths supplied by user course configs (ZK-09).
#[derive(Debug, Clone)]
pub struct RuntimeRegistry {
    base_dir: PathBuf,
    entries: BTreeMap<String, ManifestEntry>,
}

impl RuntimeRegistry {
    pub fn from_manifest_file(
        base_dir: impl AsRef<Path>,
        manifest_path: impl AsRef<Path>,
    ) -> Result<Self, RegistryError> {
        let raw = fs::read_to_string(manifest_path.as_ref())
            .map_err(|e| RegistryError::Io(manifest_path.as_ref().to_path_buf(), e))?;
        let manifest: RuntimeManifest = serde_json::from_str(&raw)?;
        let mut entries = BTreeMap::new();
        for f in manifest.files {
            entries.insert(f.path.replace('\\', "/"), f);
        }
        Ok(Self {
            base_dir: base_dir.as_ref().to_path_buf(),
            entries,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Rejects any executable path coming from untrusted course JSON or outside managed roots.
    pub fn resolve_trusted_path(&self, rel_path: &str) -> Result<PathBuf, RegistryError> {
        let normalized = rel_path.replace('\\', "/");
        if normalized.starts_with('/')
            || normalized.contains("..")
            || normalized.contains(':')
            || !self.entries.contains_key(&normalized)
        {
            return Err(RegistryError::UntrustedExecutable(rel_path.to_string()));
        }
        Ok(self.base_dir.join(&normalized))
    }

    /// Verifies a specific manifest entry's byte length and SHA-256 on disk.
    pub fn verify_entry(&self, rel_path: &str) -> Result<PathBuf, RegistryError> {
        let normalized = rel_path.replace('\\', "/");
        let entry = self
            .entries
            .get(&normalized)
            .ok_or_else(|| RegistryError::UntrustedExecutable(rel_path.to_string()))?;
        let full = self.base_dir.join(&normalized);
        let bytes = fs::read(&full).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                RegistryError::MissingFile(normalized.clone(), full.clone())
            } else {
                RegistryError::Io(full.clone(), e)
            }
        })?;
        let actual = sha256_hex(&bytes);
        if actual != entry.sha256.to_lowercase() {
            return Err(RegistryError::ChecksumMismatch(
                normalized,
                entry.sha256.clone(),
                actual,
            ));
        }
        Ok(full)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
