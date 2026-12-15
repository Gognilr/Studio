use crate::registry::sha256_hex;
use serde::{Deserialize, Serialize};

/// Hierarchical cache inputs incorporating all upstream model/font/script/param manifests (ZK-21).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheKeyInput {
    pub unit_id: String,
    pub tts_text: String,
    pub speaker_id: String,
    pub speaker_rev: u32,
    pub bert_sha: String,
    pub hubert_sha: String,
    pub asr_sha: String,
    pub font_manifest_sha: String,
    pub script_manifest_sha: String,
    pub params_json: String,
}

#[derive(Debug, Default)]
pub struct HierarchicalCache;

impl HierarchicalCache {
    pub fn compute_key(input: &CacheKeyInput) -> String {
        let serialized = serde_json::to_string(input).unwrap_or_default();
        sha256_hex(serialized.as_bytes())
    }

    /// Returns true if an existing receipt's cache key matches the current environment & unit inputs.
    pub fn is_valid_receipt(existing_key: &str, current: &CacheKeyInput) -> bool {
        existing_key == Self::compute_key(current)
    }
}
