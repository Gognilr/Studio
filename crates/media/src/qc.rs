use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum QcError {
    #[error("video decode verification failed")]
    DecodeFailed,
    #[error("black frame anomaly detected at {0}ms")]
    BlackFrameDetected(u64),
    #[error("missing WAV asset for unit '{0}'")]
    MissingUnitWav(String),
    #[error("course_plan_sha256 mismatch: expected {expected}, got {actual}")]
    PlanDigestMismatch { expected: String, actual: String },
    #[error("empty SRT subtitle track")]
    EmptySubtitles,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SrtCue {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

fn fmt_srt_time(ms: u64) -> String {
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1000;
    let rem = ms % 1000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

/// Builds a readable SRT subtitle file from verified timeline cues (ZK-22).
pub fn build_srt(cues: &[SrtCue]) -> String {
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            cue.index,
            fmt_srt_time(cue.start_ms),
            fmt_srt_time(cue.end_ms),
            cue.text.trim()
        ));
    }
    out
}

#[derive(Debug, Clone)]
pub struct QcCheckInput {
    pub expected_plan_sha256: String,
    pub actual_plan_sha256: String,
    pub video_decodable: bool,
    pub black_frame_at_ms: Option<u64>,
    pub expected_unit_ids: Vec<String>,
    pub present_wav_unit_ids: Vec<String>,
    pub srt_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QcReport {
    pub passed: bool,
    pub next_state: String,
    pub checked_units: usize,
}

/// Independent machine QC verifier that blocks on decode/black-frame/missing WAV
/// and always stops at `pending_primary_review` (never auto-delivering) (ZK-22).
pub fn run_machine_qc(input: &QcCheckInput) -> Result<QcReport, QcError> {
    if !input.video_decodable {
        return Err(QcError::DecodeFailed);
    }
    if let Some(ts) = input.black_frame_at_ms {
        return Err(QcError::BlackFrameDetected(ts));
    }
    if input.expected_plan_sha256 != input.actual_plan_sha256 {
        return Err(QcError::PlanDigestMismatch {
            expected: input.expected_plan_sha256.clone(),
            actual: input.actual_plan_sha256.clone(),
        });
    }
    for uid in &input.expected_unit_ids {
        if !input.present_wav_unit_ids.contains(uid) {
            return Err(QcError::MissingUnitWav(uid.clone()));
        }
    }
    if input.srt_content.trim().is_empty() {
        return Err(QcError::EmptySubtitles);
    }

    Ok(QcReport {
        passed: true,
        next_state: "pending_primary_review".to_string(),
        checked_units: input.expected_unit_ids.len(),
    })
}
