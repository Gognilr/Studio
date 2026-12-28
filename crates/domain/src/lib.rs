//! Core domain models, strict validation, SHA-256 hashing, and legacy engine mapping.

pub mod engine_map;
pub mod models;
pub mod quiz;
pub mod validate;

use sha2::{Digest, Sha256};

pub use engine_map::{
    to_engine_course, EngineChapter, EngineCoreItem, EngineCoursePlan, EngineUnit,
};
pub use models::*;
pub use validate::{
    is_valid_unit_id, is_windows_reserved_name, validate_draft, validate_proposal, ValidationError,
    ValidationIssue,
};

/// Compute lowercase hex SHA-256 of raw bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Convert integer milliseconds to legacy Python engine seconds.
pub fn ms_to_seconds(ms: u32) -> f64 {
    f64::from(ms) / 1000.0
}

/// Convert legacy seconds to rounded integer milliseconds.
pub fn seconds_to_ms(seconds: f64) -> Option<u32> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let ms = (seconds * 1000.0).round();
    if ms > f64::from(u32::MAX) {
        return None;
    }
    Some(ms as u32)
}
