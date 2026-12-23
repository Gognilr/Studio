use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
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
    #[error("course plan digest is not a lowercase SHA-256")]
    InvalidDigest,
    #[error("expected a nonempty, unique set of units and exactly one WAV per unit")]
    InvalidUnitInventory,
    #[error("invalid or out-of-order SRT cue {0}")]
    InvalidSubtitle(usize),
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

pub(crate) fn parse_srt_time(value: &str) -> Option<u64> {
    let parts: Vec<_> = value.split([':', ',']).collect();
    if parts.len() != 4
        || !value.is_ascii()
        || value.len() != 12
        || &value[2..3] != ":"
        || &value[5..6] != ":"
        || &value[8..9] != ","
        || parts.iter().any(|s| !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let [h, m, s, ms] = [parts[0], parts[1], parts[2], parts[3]].map(str::parse::<u64>);
    let (h, m, s, ms) = (h.ok()?, m.ok()?, s.ok()?, ms.ok()?);
    (m < 60 && s < 60).then_some(((h * 60 + m) * 60 + s) * 1000 + ms)
}

/// A nonempty string isn't evidence of a readable track. Reject missing text,
/// malformed timecodes, overlap, duplicate/skipped indices and backwards spans.
fn validate_subtitles(srt: &str) -> Result<(), QcError> {
    let text = srt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if text.trim().is_empty() {
        return Err(QcError::EmptySubtitles);
    }
    let mut last_end = 0;
    for (slot, block) in text.trim().split("\n\n").enumerate() {
        let index = slot + 1;
        let mut lines = block.lines();
        let error = || QcError::InvalidSubtitle(index);
        if lines.next() != Some(index.to_string().as_str()) {
            return Err(error());
        }
        let (start, end) = lines
            .next()
            .and_then(|l| l.split_once(" --> "))
            .ok_or_else(error)?;
        let start = parse_srt_time(start).ok_or_else(error)?;
        let end = parse_srt_time(end).ok_or_else(error)?;
        let mut lines = lines.peekable();
        if start < last_end
            || end <= start
            || lines.peek().is_none()
            || lines
                .any(|line| line.trim().is_empty() || line.contains("-->") || line.contains('\0'))
        {
            return Err(error());
        }
        last_end = end;
    }
    Ok(())
}

/// Validates an already-probed renderer inventory, not a decoder or a delivery receipt.
/// Only native probes may supply the decode and black-frame findings.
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
    if input.actual_plan_sha256.len() != 64
        || !input
            .actual_plan_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(QcError::InvalidDigest);
    }
    let expected: BTreeSet<_> = input.expected_unit_ids.iter().collect();
    let present: BTreeSet<_> = input.present_wav_unit_ids.iter().collect();
    if expected.is_empty()
        || expected.len() != input.expected_unit_ids.len()
        || present.len() != input.present_wav_unit_ids.len()
        || expected
            .iter()
            .any(|id| id.trim().is_empty() || id.trim() != id.as_str())
    {
        return Err(QcError::InvalidUnitInventory);
    }
    for uid in &input.expected_unit_ids {
        if !present.contains(uid) {
            return Err(QcError::MissingUnitWav(uid.clone()));
        }
    }
    if present != expected {
        return Err(QcError::InvalidUnitInventory);
    }
    validate_subtitles(&input.srt_content)?;

    Ok(QcReport {
        passed: true,
        next_state: "pending_primary_review".to_string(),
        checked_units: input.expected_unit_ids.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> QcCheckInput {
        QcCheckInput {
            expected_plan_sha256: "a".repeat(64),
            actual_plan_sha256: "a".repeat(64),
            video_decodable: true,
            black_frame_at_ms: None,
            expected_unit_ids: vec!["one".into()],
            present_wav_unit_ids: vec!["one".into()],
            srt_content: "\u{feff}1\r\n00:00:00,000 --> 00:00:01,000\r\n第一句\r\n".into(),
        }
    }

    #[test]
    fn empty_or_duplicated_plan_and_files_cannot_pass() {
        assert_eq!(run_machine_qc(&fixture()).unwrap().checked_units, 1);
        for ids in [vec![], vec!["".into()], vec!["u".into(), "u".into()]] {
            let mut data = fixture();
            data.expected_unit_ids = ids.clone();
            data.present_wav_unit_ids = ids;
            assert_eq!(
                run_machine_qc(&data).unwrap_err(),
                QcError::InvalidUnitInventory
            );
        }
        for extra in ["one", "two"] {
            let mut data = fixture();
            data.present_wav_unit_ids.push(extra.into());
            assert_eq!(
                run_machine_qc(&data).unwrap_err(),
                QcError::InvalidUnitInventory
            );
        }
        let mut data = fixture();
        data.present_wav_unit_ids.clear();
        assert_eq!(
            run_machine_qc(&data).unwrap_err(),
            QcError::MissingUnitWav("one".into())
        );
        data = fixture();
        data.actual_plan_sha256 = "".into();
        data.expected_plan_sha256.clear();
        assert_eq!(run_machine_qc(&data).unwrap_err(), QcError::InvalidDigest);
    }

    #[test]
    fn malformed_and_overlapping_cues_block_recheck() {
        for srt in [
            " ",
            "hello",
            "1\n00:00:00,001 --> 00:00:01,000\n  ",
            "2\n00:00:00,001 --> 00:00:01,000\ntext",
            "1\n00:00:00,999 --> 00:00:00,998\nx",
            "1\n00:00:00,000 --> 00:01:60,000\nx",
            "1\n00:00:00,000 --> 00:00:01,000\nx\n\n2\n00:00:00,500 --> 00:00:01,500\ny",
        ] {
            let mut data = fixture();
            data.srt_content = srt.into();
            assert!(run_machine_qc(&data).is_err(), "{srt}");
        }
    }
}
