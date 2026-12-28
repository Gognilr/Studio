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

/// Project original Unicode-scalar boundaries onto verified display-text boundaries.
pub struct CourseTextPlan {
    pub units: Vec<OfflineUnit>,
    pub boundaries: Vec<usize>,
}
impl CourseTextPlan {
    pub fn original_times(&self, verified: &[u64]) -> Result<Vec<u64>, String> {
        if self
            .boundaries
            .last()
            .copied()
            .and_then(|v| v.checked_add(1))
            != Some(verified.len())
            || verified.windows(2).any(|t| t[0] > t[1])
        {
            return Err("字幕字符时间与原稿段落不符".into());
        }
        self.boundaries
            .iter()
            .map(|&i| {
                verified
                    .get(i)
                    .copied()
                    .ok_or_else(|| "字幕原文位置超界".into())
            })
            .collect()
    }
}
// Spell only unambiguous, isolated single-digit page ordinals and minute counts.
// Keep identifiers, decimals, ranges, padded and multi-digit numbers unchanged.
fn spoken_course_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut result = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
        let page = prev == Some('第') && chars.get(i + 1) == Some(&'页');
        let minute = chars.get(i + 1..i + 3) == Some(&['分', '钟'][..])
            && i.checked_sub(2)
                .and_then(|j| chars.get(j..i))
                .is_some_and(|s| s == ['等', '待'] || s == ['等', '候'])
            && chars.get(i + 3).is_none_or(|c| {
                !c.is_numeric()
                    && !"零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟"
                        .contains(*c)
            });
        if ('1'..='9').contains(&c) && (page || minute) {
            result.push(
                ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九']
                    [(c as u8 - b'0') as usize],
            );
        } else {
            result.push(c);
        }
    }
    result
}

pub fn plan_course_text(
    source: &str,
    spoken: &str,
    glossary: &str,
    speed: f64,
) -> Result<CourseTextPlan, String> {
    if source.trim().is_empty()
        || source.chars().count() > 1800
        || spoken.chars().count() > 1800
        || source.contains('\0')
        || spoken.contains('\0')
    {
        return Err("课程语段原文和读音均须为 1 至 1800 字的有效文本，请拆分当前语段".into());
    }
    let custom = source != spoken;
    let mut units = Vec::new();
    if custom {
        // Explicit newline pairs are author-supplied anchors, not proportional guesses.
        let originals = source.replace("\r\n", "\n").replace('\r', "\n");
        let readings = spoken.replace("\r\n", "\n").replace('\r', "\n");
        let left: Vec<_> = originals.split('\n').collect();
        let right: Vec<_> = readings.split('\n').collect();
        let problem = "请将当前原句和替读在对应位置换行，每行最多 120 字；原文与读音须逐行对应";
        if left.len() != right.len() {
            return Err(problem.into());
        }
        for (src, read) in left.into_iter().zip(right) {
            if src.is_empty() && read.is_empty() {
                continue;
            }
            if src.trim().is_empty()
                || read.trim().is_empty()
                || src.chars().count() > 120
                || read.chars().count() > 120
            {
                return Err(problem.into());
            }
            let mut block = plan_offline_units(read, glossary, speed)?;
            if block.len() != 1 {
                return Err(problem.into());
            }
            block[0].narration = src.to_owned();
            units.extend(block);
        }
    } else {
        for line in source.split(['\r', '\n']).filter(|s| !s.is_empty()) {
            if line.trim().is_empty() {
                return Err("段内包含仅由空格组成的行，请核对后拆分当前语段".into());
            }
            let mut blocks = plan_offline_units(line, glossary, speed)?;
            // Explicit alternate readings and glossary entries always take precedence.
            if glossary.trim().is_empty() {
                let reading = spoken_course_numbers(line);
                let mut chars = reading.chars();
                for block in &mut blocks {
                    let part: String = chars
                        .by_ref()
                        .take(block.narration.chars().count())
                        .collect();
                    block.tts_input = part.trim().to_owned();
                }
            }
            units.extend(blocks);
        }
    }
    if units
        .iter()
        .any(|u| !crate::reading_policy::same_reading_facts(&u.narration, &u.tts_input))
    {
        return Err("实际读法与原稿的数字、单位、动作或条件无法确认一致；请核对，若需改变含义请修改原稿后重新核对".into());
    }
    let mut visible = 0usize;
    let mut boundaries = vec![0];
    for c in source.chars() {
        if c != '\n' && c != '\r' {
            visible += 1;
        }
        boundaries.push(visible);
    }
    if units.is_empty()
        || units
            .iter()
            .map(|u| u.narration.as_str())
            .collect::<String>()
            != source.replace(['\n', '\r'], "")
    {
        return Err("字幕块未能无损映射原文".into());
    }
    let count = units.len();
    for (i, u) in units.iter_mut().enumerate() {
        u.id = format!("u{:04}", i + 1);
        u.pause_after = if i + 1 == count { 0.0 } else { 0.4 };
    }
    Ok(CourseTextPlan { units, boundaries })
}

#[cfg(test)]
mod course_text_tests {
    use super::*;
    #[test]
    fn common_editor_and_native_text_fixture() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/course-text.json")).unwrap();
        for c in cases {
            let src = c["source"]
                .as_str()
                .unwrap()
                .repeat(c["repeat"].as_u64().unwrap_or(1) as usize);
            let read = c["reading"].as_str().unwrap_or(&src);
            let plan = plan_course_text(&src, read, "", 1.);
            assert_eq!(plan.is_ok(), c["ok"].as_bool().unwrap(), "{}", c["id"]);
            if let Ok(plan) = plan {
                assert_eq!(
                    plan.units
                        .iter()
                        .map(|u| u.narration.as_str())
                        .collect::<String>(),
                    src.replace(['\r', '\n'], "")
                );
            }
            if src.chars().count() >= 30000 {
                assert_eq!(
                    plan_offline_units(&src, "", 1.).is_ok(),
                    src.chars().count() <= 30000
                );
            }
        }
    }
    #[test]
    fn default_pronunciation_never_creates_a_self_rejected_reading() {
        let source = "共6分钟，需8分钟，等待0分钟，等候6分钟，第0页。";
        let plan = plan_course_text(source, source, "", 1.).unwrap();
        assert_eq!(
            plan.units[0].tts_input,
            "共6分钟，需8分钟，等待0分钟，等候六分钟，第0页。"
        );
    }
    #[test]
    fn pronunciations_preserve_original_identifiers() {
        let text = "第1页，等待6分钟；A6分钟、0.6分钟、06分钟、11分钟、三分钟。";
        let plan = plan_course_text(text, text, "", 1.).unwrap();
        assert_eq!(
            plan.units
                .iter()
                .map(|u| u.narration.as_str())
                .collect::<String>(),
            text
        );
        assert_eq!(
            plan.units
                .iter()
                .map(|u| u.tts_input.as_str())
                .collect::<String>(),
            "第一页，等待六分钟；A6分钟、0.6分钟、06分钟、11分钟、三分钟。"
        );
    }
    #[test]
    fn linked_paragraphs_and_substitute_boundaries() {
        let raw = "甲𠮷。\r\n\n第二行MCP。\r尾。";
        let plan = plan_course_text(raw, raw, "", 1.).unwrap();
        assert_eq!(plan.units.len(), 3);
        let joined = plan
            .units
            .iter()
            .map(|x| x.narration.as_str())
            .collect::<String>();
        assert_eq!(joined, raw.replace(['\r', '\n'], ""));
        let times = (0..=joined.chars().count() as u64).collect::<Vec<_>>();
        let original = plan.original_times(&times).unwrap();
        assert_eq!(original.len(), raw.chars().count() + 1);
        assert_eq!(&original[3..=6], &[3, 3, 3, 3]);
        assert!(plan.original_times(&times[1..]).is_err());
        let long = format!("{}\r\n乙", "甲".repeat(120));
        let pair = plan_course_text(&long, "甲。\n乙。", "", 1.).unwrap();
        assert_eq!(pair.units.len(), 2);
        assert_eq!(pair.units[1].narration, "乙");
        assert!(plan_course_text(&long, "甲。", "", 1.).is_err());
        for n in [120, 121, 600, 601, 1800, 1801] {
            let src = "甲".repeat(n);
            assert_eq!(plan_course_text(&src, &src, "", 1.).is_ok(), n <= 1800);
            assert_eq!(plan_course_text(&src, "甲。", "", 1.).is_ok(), n <= 120);
        }
        for n in [30000, 30001] {
            assert_eq!(
                plan_offline_units(&"甲".repeat(n), "", 1.).is_ok(),
                n <= 30000
            );
        }
    }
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
