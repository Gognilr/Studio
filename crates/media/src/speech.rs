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

/// The desktop form accepts one optional "term => reading" rule. Keep the source
/// byte-for-byte, including CRLF and paragraph spacing; never split a matched term.
#[derive(Debug, Clone, Serialize)]
pub struct OfflineUnit {
    pub id: String,
    pub narration: String,
    pub tts_input: String,
    pub speed: f64,
    pub pause_after: f64,
}

pub fn plan_offline_units(
    script: &str,
    glossary: &str,
    speed: f64,
) -> Result<Vec<OfflineUnit>, String> {
    const LIMIT: usize = 120;
    if script.trim().is_empty() || script.chars().count() > 30_000 || script.contains('\0') {
        return Err("请提供 1 至 30000 字的有效讲稿，超长稿件请分次导出。".into());
    }
    if !(0.5..=1.5).contains(&speed) {
        return Err("语速应在 0.5 至 1.5 之间。".into());
    }
    let rule = if glossary.trim().is_empty() {
        None
    } else {
        let (term, reading) = glossary
            .split_once("=>")
            .map(|(a, b)| (a.trim(), b.trim()))
            .filter(|(a, b)| {
                !a.is_empty()
                    && !b.is_empty()
                    && !b.contains("=>")
                    && a.chars().count() <= 40
                    && b.chars().count() <= 40
                    && !glossary.chars().any(char::is_control)
            })
            .ok_or("词表请填写一组「原词 => 读音」，例如 MCP => M-C-P。")?;
        Some((term, reading))
    };
    let mut pieces: Vec<OfflineUnit> = Vec::new();
    let mut rest = script;
    let mut expanded = 0;
    while !rest.is_empty() {
        let mut span = rest.len() - rest.trim_start().len();
        if span == rest.len() {
            if let Some(last) = pieces.last_mut() {
                last.narration.push_str(rest);
            }
            break;
        }
        let start = span;
        let mut spoken = 0;
        let mut boundary = 0;
        while span < rest.len() {
            let tail = &rest[span..];
            let c = tail.chars().next().expect("at a character boundary");
            let (n, count) =
                if let Some((term, reading)) = rule.filter(|(t, _)| tail.starts_with(t)) {
                    (term.len(), reading.chars().count())
                } else {
                    (c.len_utf8(), 1)
                };
            if spoken + count > LIMIT {
                break;
            }
            spoken += count;
            span += n;
            if "。！？；.!?\n".contains(c) && !rest[start..span].trim().is_empty() {
                boundary = span;
            }
        }
        if span < rest.len() && boundary > 0 {
            span = boundary;
        }
        let narration = &rest[..span];
        let tts_input = match rule {
            Some((term, reading)) => narration.trim().replace(term, reading),
            None => narration.trim().to_owned(),
        };
        expanded += tts_input.chars().count();
        if expanded > 30_000 || pieces.len() >= 500 {
            return Err("应用词表后读音过长，请分次生成。".into());
        }
        pieces.push(OfflineUnit {
            id: format!("u{:04}", pieces.len() + 1),
            narration: narration.to_owned(),
            tts_input,
            speed,
            pause_after: 0.4,
        });
        rest = &rest[span..];
    }
    if let Some(last) = pieces.last_mut() {
        last.pause_after = 0.0;
    }
    Ok(pieces)
}

#[cfg(test)]
mod offline_tests {
    use super::*;

    #[test]
    fn long_unicode_paragraphs_and_terms_round_trip_without_lost_text() {
        let s = format!(
            "{}{}MCP。{}\r\n\n尾句🍃{}",
            " ".repeat(400),
            "甲".repeat(118),
            "乙。".repeat(711),
            " ".repeat(580)
        );
        let pieces = plan_offline_units(&s, "MCP => M-C-P", 1.1).unwrap();
        assert!(pieces.len() > 10);
        assert_eq!(
            pieces
                .iter()
                .map(|p| p.narration.as_str())
                .collect::<String>(),
            s
        );
        assert!(pieces
            .iter()
            .all(|p| !p.tts_input.is_empty() && p.tts_input.chars().count() <= 120));
        assert!(pieces.iter().any(|p| p.tts_input.contains("M-C-P")));
        assert_eq!(pieces.last().unwrap().pause_after, 0.0);
        assert!(plan_offline_units("字", "=> 新", 1.0).is_err());
        assert!(plan_offline_units("字", "", f64::NAN).is_err());
        assert!(plan_offline_units(" \t ", "", 1.0).is_err());
    }
}
