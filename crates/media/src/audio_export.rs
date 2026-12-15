use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudioExportError {
    #[error("receipt_guard pre-check failed; cannot export standalone audio")]
    ReceiptGuardFailed,
    #[error("audio signal is silent or undecodable")]
    InvalidAudioSignal,
    #[error("exported audio duration must be > 0ms")]
    ZeroDuration,
    #[error("full script transcript must be preserved on export")]
    EmptyScript,
}

#[derive(Debug, Clone)]
pub struct AudioExportInput {
    pub receipt_guard_passed: bool,
    pub audio_bytes: Vec<u8>,
    pub duration_ms: u64,
    pub peak_amplitude: f32,
    pub full_script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioExportReceipt {
    pub audio_sha256: String,
    pub duration_ms: u64,
    pub script_chars: usize,
    pub verified: bool,
}

/// Verifies standalone voice-only export after Rust-enforced `selftest -> generate -> receipt_guard` (ZK-24).
pub fn verify_standalone_audio(
    input: &AudioExportInput,
) -> Result<AudioExportReceipt, AudioExportError> {
    if !input.receipt_guard_passed {
        return Err(AudioExportError::ReceiptGuardFailed);
    }
    if input.audio_bytes.is_empty() || input.peak_amplitude < 0.01 {
        return Err(AudioExportError::InvalidAudioSignal);
    }
    if input.duration_ms == 0 {
        return Err(AudioExportError::ZeroDuration);
    }
    if input.full_script.trim().is_empty() {
        return Err(AudioExportError::EmptyScript);
    }

    let mut hasher = Sha256::new();
    hasher.update(&input.audio_bytes);
    let sha = hex::encode(hasher.finalize());

    Ok(AudioExportReceipt {
        audio_sha256: sha,
        duration_ms: input.duration_ms,
        script_chars: input.full_script.chars().count(),
        verified: true,
    })
}
