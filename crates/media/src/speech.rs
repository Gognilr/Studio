use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use studio_domain::DraftUnit;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SpeechError {
    #[error("duplicate unit_id '{0}' in speech batch")]
    DuplicateUnitId(String),
    #[error("empty narration for unit '{0}'")]
    EmptyNarration(String),
    #[error("hard audio failure on unit '{0}' cannot be signed off as false positive")]
    HardFailureCannotBypass(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechSegmentPlan {
    pub unit_id: String,
    pub subtitle_text: String,
    pub tts_text: String,
    pub speed: f64,
    pub pause_after_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignmentCacheKey {
    pub unit_id: String,
    pub wav_sha256: String,
    pub glossary_sha256: String,
}

impl AlignmentCacheKey {
    pub fn digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.unit_id.as_bytes());
        h.update(self.wav_sha256.as_bytes());
        h.update(self.glossary_sha256.as_bytes());
        hex::encode(h.finalize())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlastRadius {
    pub affected_unit_ids: Vec<String>,
    pub full_course_invalidated: bool,
    pub reason: String,
}

/// Applies optional personal glossary substitutions to TTS input while preserving
/// original subtitle text verbatim (ZK-13).
pub fn prepare_speech_segments(
    units: &[DraftUnit],
    glossary: &BTreeMap<String, String>,
) -> Result<Vec<SpeechSegmentPlan>, SpeechError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(units.len());

    for u in units {
        if !seen.insert(u.id.clone()) {
            return Err(SpeechError::DuplicateUnitId(u.id.clone()));
        }
        if u.narration.trim().is_empty() {
            return Err(SpeechError::EmptyNarration(u.id.clone()));
        }
        let mut tts = u.tts_input.clone().unwrap_or_else(|| u.narration.clone());
        for (term, reading) in glossary {
            if !term.is_empty() {
                tts = tts.replace(term, reading);
            }
        }
        out.push(SpeechSegmentPlan {
            unit_id: u.id.clone(),
            subtitle_text: u.narration.clone(),
            tts_text: tts,
            speed: u.speed,
            pause_after_ms: u.pause_after_ms,
        });
    }
    Ok(out)
}

/// Computes exact recomputation scope: changing a single unit only redoes that unit (`--ids`),
/// whereas changing speaker or global glossary invalidates all affected units (ZK-13).
pub fn compute_blast_radius(
    all_unit_ids: &[String],
    changed_unit_ids: &[String],
    speaker_changed: bool,
    global_glossary_changed: bool,
) -> BlastRadius {
    if speaker_changed || global_glossary_changed {
        return BlastRadius {
            affected_unit_ids: all_unit_ids.to_vec(),
            full_course_invalidated: true,
            reason: if speaker_changed {
                "讲师切换将使全课语音与对齐缓存失效".to_string()
            } else {
                "全局发音词表变更需重算受影响语段".to_string()
            },
        };
    }
    BlastRadius {
        affected_unit_ids: changed_unit_ids.to_vec(),
        full_course_invalidated: false,
        reason: format!("仅局部重做 {} 个语段（--ids）", changed_unit_ids.len()),
    }
}
