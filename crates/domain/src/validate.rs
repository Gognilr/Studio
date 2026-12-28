use crate::models::{DraftCourse, SourceDeck, TeachingProposal, UnitKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Structured validation issue that points to an exact page and/or unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationIssue {
    pub code: String,
    pub page: Option<u32>,
    pub unit_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Error)]
#[error("validation failed with {} issue(s)", .0.len())]
pub struct ValidationError(pub Vec<ValidationIssue>);

impl ValidationError {
    pub fn issues(&self) -> &[ValidationIssue] {
        &self.0
    }
}

pub fn is_windows_reserved_name(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    matches!(lower.as_str(), "con" | "nul" | "aux" | "prn")
        || ((lower.starts_with("com") || lower.starts_with("lpt"))
            && lower.len() == 4
            && matches!(lower.as_bytes()[3], b'1'..=b'9'))
}

pub fn is_valid_unit_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
        && !is_windows_reserved_name(id)
}

fn is_valid_hex_color(color: &str) -> bool {
    color.len() == 6 && color.bytes().all(|b| b.is_ascii_hexdigit())
}

fn push_issue(
    issues: &mut Vec<ValidationIssue>,
    code: &str,
    page: Option<u32>,
    unit_id: Option<&str>,
    message: impl Into<String>,
) {
    issues.push(ValidationIssue {
        code: code.to_string(),
        page,
        unit_id: unit_id.map(str::to_string),
        message: message.into(),
    });
}

/// Validate a model-generated `TeachingProposal` against its `SourceDeck`.
pub fn validate_proposal(
    source: &SourceDeck,
    proposal: &TeachingProposal,
) -> Result<(), ValidationError> {
    let mut issues = Vec::new();
    if proposal.schema_version != 1 {
        push_issue(
            &mut issues,
            "UNSUPPORTED_SCHEMA_VERSION",
            None,
            None,
            format!("expected schema_version 1, got {}", proposal.schema_version),
        );
    }

    let mut source_blocks: BTreeMap<(u32, String), String> = BTreeMap::new();
    let mut source_pages: BTreeSet<u32> = BTreeSet::new();
    for p in &source.pages {
        source_pages.insert(p.page);
        for b in &p.blocks {
            source_blocks.insert((p.page, b.id.clone()), b.text.clone());
        }
    }

    let mut chapter_order: BTreeMap<String, usize> = BTreeMap::new();
    if proposal.chapters.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_CHAPTERS",
            None,
            None,
            "chapters must not be empty",
        );
    }
    for (idx, ch) in proposal.chapters.iter().enumerate() {
        if ch.key.trim().is_empty() || ch.title.trim().is_empty() {
            push_issue(
                &mut issues,
                "INVALID_CHAPTER",
                None,
                None,
                "chapter key and title must be non-empty",
            );
        }
        if chapter_order.insert(ch.key.clone(), idx).is_some() {
            push_issue(
                &mut issues,
                "DUPLICATE_CHAPTER_KEY",
                None,
                None,
                format!("duplicate chapter key: {}", ch.key),
            );
        }
    }

    let mut core_pages: BTreeMap<String, u32> = BTreeMap::new();
    if proposal.core_items.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_CORE_ITEMS",
            None,
            None,
            "core_items must not be empty",
        );
    }
    for item in &proposal.core_items {
        if item.key.trim().is_empty() || item.text.trim().is_empty() || item.quote.trim().is_empty()
        {
            push_issue(
                &mut issues,
                "INVALID_CORE_ITEM",
                Some(item.page),
                None,
                "core item fields must be non-empty",
            );
        }
        if !source_pages.contains(&item.page) {
            push_issue(
                &mut issues,
                "UNKNOWN_SOURCE_PAGE",
                Some(item.page),
                None,
                format!(
                    "core item {} references unknown page {}",
                    item.key, item.page
                ),
            );
        }
        if core_pages.insert(item.key.clone(), item.page).is_some() {
            push_issue(
                &mut issues,
                "DUPLICATE_CORE_KEY",
                Some(item.page),
                None,
                format!("duplicate core key: {}", item.key),
            );
        }
        match source_blocks.get(&(item.page, item.source_id.clone())) {
            None => push_issue(
                &mut issues,
                "UNKNOWN_SOURCE_BLOCK",
                Some(item.page),
                None,
                format!(
                    "core item {} references missing block {}",
                    item.key, item.source_id
                ),
            ),
            Some(block_text) if !block_text.contains(&item.quote) => push_issue(
                &mut issues,
                "QUOTE_NOT_FOUND",
                Some(item.page),
                None,
                format!(
                    "quote for {} not found verbatim in source block {}",
                    item.key, item.source_id
                ),
            ),
            _ => {}
        }
    }

    if proposal.units.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_UNITS",
            None,
            None,
            "units must not be empty",
        );
    }

    let mut covered_cores: BTreeSet<String> = BTreeSet::new();
    let mut prev_page = 0u32;
    let mut prev_chapter_idx: Option<usize> = None;
    let mut quiz_pairs: BTreeMap<String, Vec<UnitKind>> = BTreeMap::new();
    let mut quiz_questions: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();

    for (idx, u) in proposal.units.iter().enumerate() {
        let synthetic_id = format!("proposal_u{:03}", idx + 1);
        if u.narration.trim().is_empty() {
            push_issue(
                &mut issues,
                "EMPTY_NARRATION",
                Some(u.page),
                Some(&synthetic_id),
                "narration must not be empty",
            );
        }
        if u.page < prev_page {
            push_issue(
                &mut issues,
                "PAGE_REVERSAL",
                Some(u.page),
                Some(&synthetic_id),
                "unit page order regressed",
            );
        }
        prev_page = u.page;

        match chapter_order.get(&u.chapter) {
            None => push_issue(
                &mut issues,
                "UNKNOWN_CHAPTER",
                Some(u.page),
                Some(&synthetic_id),
                format!("unknown chapter key: {}", u.chapter),
            ),
            Some(&ci) => {
                if let Some(prev_ci) = prev_chapter_idx {
                    if ci < prev_ci {
                        push_issue(
                            &mut issues,
                            "CHAPTER_REVERSAL",
                            Some(u.page),
                            Some(&synthetic_id),
                            "chapter order regressed",
                        );
                    }
                }
                prev_chapter_idx = Some(ci);
            }
        }

        if u.core_keys.is_empty() {
            push_issue(
                &mut issues,
                "EMPTY_CORE_KEYS",
                Some(u.page),
                Some(&synthetic_id),
                "unit must reference at least one core_key",
            );
        }
        for ck in &u.core_keys {
            match core_pages.get(ck) {
                None => push_issue(
                    &mut issues,
                    "UNKNOWN_CORE_KEY",
                    Some(u.page),
                    Some(&synthetic_id),
                    format!("unknown core_key: {ck}"),
                ),
                Some(&cp) if cp != u.page => push_issue(
                    &mut issues,
                    "CROSS_PAGE_CORE_KEY",
                    Some(u.page),
                    Some(&synthetic_id),
                    format!("core_key {ck} belongs to page {cp}, not page {}", u.page),
                ),
                _ => {
                    covered_cores.insert(ck.clone());
                }
            }
        }

        if let Some(mark) = &u.mark {
            if mark.anchor.trim().is_empty() || !u.narration.contains(&mark.anchor) {
                push_issue(
                    &mut issues,
                    "MARK_ANCHOR_MISSING",
                    Some(u.page),
                    Some(&synthetic_id),
                    format!("mark anchor '{}' not found in narration", mark.anchor),
                );
            }
        }

        if matches!(u.kind, UnitKind::Question | UnitKind::Answer) {
            let pair_id = u.pair.as_deref().unwrap_or("").trim();
            if pair_id.is_empty() {
                push_issue(
                    &mut issues,
                    "MISSING_QUIZ_PAIR",
                    Some(u.page),
                    Some(&synthetic_id),
                    "quiz unit requires pair id",
                );
            } else {
                quiz_pairs
                    .entry(pair_id.to_string())
                    .or_default()
                    .push(u.kind);
            }
            match &u.card {
                None => push_issue(
                    &mut issues,
                    "MISSING_QUIZ_CARD",
                    Some(u.page),
                    Some(&synthetic_id),
                    "quiz unit requires card",
                ),
                Some(card) => {
                    if card.question.trim().is_empty()
                        || card.options.len() < 2
                        || card.options.iter().any(|o| o.trim().is_empty())
                    {
                        push_issue(
                            &mut issues,
                            "INVALID_QUIZ_CARD",
                            Some(u.page),
                            Some(&synthetic_id),
                            "quiz card needs question and >=2 non-empty options",
                        );
                    }
                    if u.kind == UnitKind::Question {
                        if card.answer.is_some() || card.takeaway.is_some() {
                            push_issue(
                                &mut issues,
                                "QUIZ_ANSWER_EXPOSED",
                                Some(u.page),
                                Some(&synthetic_id),
                                "question card must not expose answer or takeaway",
                            );
                        }
                        if !pair_id.is_empty() {
                            quiz_questions.insert(
                                pair_id.to_string(),
                                (card.question.clone(), card.options.clone()),
                            );
                        }
                    } else {
                        if card.answer.as_deref().unwrap_or("").trim().is_empty() {
                            push_issue(
                                &mut issues,
                                "MISSING_QUIZ_ANSWER",
                                Some(u.page),
                                Some(&synthetic_id),
                                "answer card requires answer",
                            );
                        }
                        if !pair_id.is_empty() {
                            match quiz_questions.get(pair_id) {
                                Some((q_text, q_opts)) if q_text == &card.question && q_opts == &card.options => {}
                                _ => push_issue(
                                    &mut issues,
                                    "QUIZ_MISMATCH",
                                    Some(u.page),
                                    Some(&synthetic_id),
                                    "answer card question/options do not match preceding question card",
                                ),
                            }
                        }
                    }
                }
            }
        }
    }

    for (i, q) in proposal
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.kind == UnitKind::Question)
    {
        if let (Some(card), Some(answer)) = (
            &q.card,
            proposal
                .units
                .iter()
                .find(|a| q.pair.is_some() && a.kind == UnitKind::Answer && a.pair == q.pair)
                .and_then(|a| a.card.as_ref()?.answer.as_deref()),
        ) {
            if [&q.narration, &card.question]
                .iter()
                .any(|s| crate::quiz::reveals_answer(s, &card.options, answer))
            {
                push_issue(
                    &mut issues,
                    "QUIZ_DISCLOSURE",
                    Some(q.page),
                    Some(&format!("unit-{i}")),
                    "问题段提前揭示答案，请调整后再采纳。",
                );
            }
        }
    }
    for (pair_id, kinds) in &quiz_pairs {
        if kinds.as_slice() != [UnitKind::Question, UnitKind::Answer] {
            push_issue(
                &mut issues,
                "INVALID_QUIZ_PAIR_ORDER",
                None,
                None,
                format!("quiz pair {pair_id} must be [question, answer], got {kinds:?}"),
            );
        }
    }

    let expected_cores: BTreeSet<String> = core_pages.keys().cloned().collect();
    if covered_cores != expected_cores {
        push_issue(
            &mut issues,
            "UNCOVERED_CORE_ITEMS",
            None,
            None,
            "every core_item must be covered by at least one unit",
        );
    }

    if issues.is_empty() {
        Ok(())
    } else {
        Err(ValidationError(issues))
    }
}

/// Read/repair only. Never use this predicate to freeze, review or render.
pub fn repairable_draft(draft: &DraftCourse) -> bool {
    match validate_draft(draft) {
        Ok(()) => true,
        Err(e) => e.issues().iter().all(|i| i.code == "QUIZ_DISCLOSURE"),
    }
}
/// Validate an editable `DraftCourse` before freezing or mapping to `course.json`.
pub fn validate_draft(draft: &DraftCourse) -> Result<(), ValidationError> {
    let mut issues = Vec::new();
    if draft.schema_version != 1 {
        push_issue(
            &mut issues,
            "UNSUPPORTED_SCHEMA_VERSION",
            None,
            None,
            "draft schema_version must be 1",
        );
    }
    if draft.title.trim().is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_TITLE",
            None,
            None,
            "course title must not be empty",
        );
    }
    if draft.page_count == 0 {
        push_issue(
            &mut issues,
            "ZERO_PAGES",
            None,
            None,
            "page_count must be >= 1",
        );
    }

    let mut chapter_order: BTreeMap<u32, usize> = BTreeMap::new();
    if draft.chapters.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_CHAPTERS",
            None,
            None,
            "chapters must not be empty",
        );
    }
    for (idx, ch) in draft.chapters.iter().enumerate() {
        if ch.id == 0 || ch.title.trim().is_empty() {
            push_issue(
                &mut issues,
                "INVALID_CHAPTER",
                None,
                None,
                "chapter id must be > 0 and title non-empty",
            );
        }
        if chapter_order.insert(ch.id, idx).is_some() {
            push_issue(
                &mut issues,
                "DUPLICATE_CHAPTER_ID",
                None,
                None,
                format!("duplicate chapter id: {}", ch.id),
            );
        }
    }

    let mut core_pages: BTreeMap<String, u32> = BTreeMap::new();
    if draft.core_items.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_CORE_ITEMS",
            None,
            None,
            "core_items must not be empty",
        );
    }
    for c in &draft.core_items {
        if c.id.trim().is_empty() || c.text.trim().is_empty() {
            push_issue(
                &mut issues,
                "INVALID_CORE_ITEM",
                Some(c.page),
                None,
                "core item id and text must be non-empty",
            );
        }
        if c.page == 0 || c.page > draft.page_count {
            push_issue(
                &mut issues,
                "CORE_PAGE_OUT_OF_RANGE",
                Some(c.page),
                None,
                format!(
                    "core item {} page {} out of range 1..={}",
                    c.id, c.page, draft.page_count
                ),
            );
        }
        if core_pages.insert(c.id.clone(), c.page).is_some() {
            push_issue(
                &mut issues,
                "DUPLICATE_CORE_ID",
                Some(c.page),
                None,
                format!("duplicate core id: {}", c.id),
            );
        }
    }

    let expected_pages: BTreeSet<u32> = (1..=draft.page_count).collect();
    let core_page_set: BTreeSet<u32> = core_pages.values().copied().collect();
    if core_page_set != expected_pages {
        push_issue(
            &mut issues,
            "MISSING_CORE_PAGE_COVERAGE",
            None,
            None,
            "every page 1..=page_count must have at least one core item",
        );
    }

    let mut seen_unit_ids: BTreeSet<String> = BTreeSet::new();
    let mut covered_pages: BTreeSet<u32> = BTreeSet::new();
    let mut covered_chapters: BTreeSet<u32> = BTreeSet::new();
    let mut covered_cores: BTreeSet<String> = BTreeSet::new();
    let mut prev_page = 0u32;
    let mut prev_chapter_idx: Option<usize> = None;
    let mut quiz_pairs: BTreeMap<String, Vec<UnitKind>> = BTreeMap::new();
    let mut quiz_questions: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();

    let mut quiz_chapters: BTreeMap<String, u32> = BTreeMap::new();
    let quiz_text = |s: &str| {
        !s.trim().is_empty()
            && s.chars().count() <= 1000
            && !s.chars().any(|c| c.is_control() && c != '\n')
    };
    if draft.units.is_empty() {
        push_issue(
            &mut issues,
            "EMPTY_UNITS",
            None,
            None,
            "units must not be empty",
        );
    }

    for u in &draft.units {
        if is_windows_reserved_name(&u.id) {
            push_issue(
                &mut issues,
                "RESERVED_WINDOWS_NAME",
                Some(u.page),
                Some(&u.id),
                format!("reserved Windows filename: {}", u.id),
            );
        } else if !is_valid_unit_id(&u.id) {
            push_issue(
                &mut issues,
                "INVALID_UNIT_ID",
                Some(u.page),
                Some(&u.id),
                format!("invalid unit id: {}", u.id),
            );
        }
        if !seen_unit_ids.insert(u.id.clone()) {
            push_issue(
                &mut issues,
                "DUPLICATE_UNIT_ID",
                Some(u.page),
                Some(&u.id),
                format!("duplicate unit id: {}", u.id),
            );
        }
        if u.page == 0 || u.page > draft.page_count {
            push_issue(
                &mut issues,
                "UNIT_PAGE_OUT_OF_RANGE",
                Some(u.page),
                Some(&u.id),
                "unit page out of range",
            );
        }
        if u.page < prev_page {
            push_issue(
                &mut issues,
                "PAGE_REVERSAL",
                Some(u.page),
                Some(&u.id),
                "unit page order regressed",
            );
        }
        prev_page = u.page;
        covered_pages.insert(u.page);

        match chapter_order.get(&u.chapter) {
            None => push_issue(
                &mut issues,
                "UNKNOWN_CHAPTER",
                Some(u.page),
                Some(&u.id),
                format!("unknown chapter id: {}", u.chapter),
            ),
            Some(&ci) => {
                if let Some(prev_ci) = prev_chapter_idx {
                    if ci < prev_ci {
                        push_issue(
                            &mut issues,
                            "CHAPTER_REVERSAL",
                            Some(u.page),
                            Some(&u.id),
                            "chapter order regressed",
                        );
                    }
                }
                prev_chapter_idx = Some(ci);
                covered_chapters.insert(u.chapter);
            }
        }

        if u.narration.trim().is_empty() {
            push_issue(
                &mut issues,
                "EMPTY_NARRATION",
                Some(u.page),
                Some(&u.id),
                "narration must not be empty",
            );
        }
        if let Some(tts) = &u.tts_input {
            if tts.trim().is_empty() {
                push_issue(
                    &mut issues,
                    "EMPTY_TTS_INPUT",
                    Some(u.page),
                    Some(&u.id),
                    "tts_input must not be blank when provided",
                );
            }
        }
        if !u.speed.is_finite() || !(0.5..=1.5).contains(&u.speed) {
            push_issue(
                &mut issues,
                "INVALID_SPEED",
                Some(u.page),
                Some(&u.id),
                "speed must be finite and within 0.5..=1.5",
            );
        }
        if !u.temperature.is_finite() || !(0.05..=1.5).contains(&u.temperature) {
            push_issue(
                &mut issues,
                "INVALID_TEMPERATURE",
                Some(u.page),
                Some(&u.id),
                "temperature must be finite and within 0.05..=1.5",
            );
        }
        if u.pause_after_ms > 10_000 {
            push_issue(
                &mut issues,
                "INVALID_PAUSE",
                Some(u.page),
                Some(&u.id),
                "pause_after_ms must be <= 10000",
            );
        }
        if u.thinking_ms > 120_000 {
            push_issue(
                &mut issues,
                "INVALID_THINKING",
                Some(u.page),
                Some(&u.id),
                "thinking_ms must be <= 120000",
            );
        }
        if u.thinking_ms > 0 && u.kind != UnitKind::Question {
            push_issue(
                &mut issues,
                "THINKING_ON_NON_QUESTION",
                Some(u.page),
                Some(&u.id),
                "non-zero thinking_ms is only allowed on question units",
            );
        }

        if u.core_ids.is_empty() {
            push_issue(
                &mut issues,
                "EMPTY_CORE_IDS",
                Some(u.page),
                Some(&u.id),
                "unit must reference at least one core_id",
            );
        }
        for cid in &u.core_ids {
            match core_pages.get(cid) {
                None => push_issue(
                    &mut issues,
                    "UNKNOWN_CORE_ID",
                    Some(u.page),
                    Some(&u.id),
                    format!("unknown core_id: {cid}"),
                ),
                Some(&cp) if cp != u.page => push_issue(
                    &mut issues,
                    "CROSS_PAGE_CORE_ID",
                    Some(u.page),
                    Some(&u.id),
                    format!("core_id {cid} belongs to page {cp}, not {}", u.page),
                ),
                _ => {
                    covered_cores.insert(cid.clone());
                }
            }
        }

        if matches!(u.kind, UnitKind::Question | UnitKind::Answer) {
            let qid = u.question_id.as_deref().unwrap_or("").trim();
            if qid.is_empty() {
                push_issue(
                    &mut issues,
                    "MISSING_QUESTION_ID",
                    Some(u.page),
                    Some(&u.id),
                    "quiz unit requires question_id",
                );
            } else {
                quiz_pairs.entry(qid.to_string()).or_default().push(u.kind);
            }
            match &u.card {
                None => push_issue(
                    &mut issues,
                    "MISSING_QUIZ_CARD",
                    Some(u.page),
                    Some(&u.id),
                    "quiz unit requires card",
                ),
                Some(card) => {
                    if !quiz_text(&card.question)
                        || !(2..=12).contains(&card.options.len())
                        || card.options.iter().any(|o| !quiz_text(o))
                        || card
                            .options
                            .iter()
                            .map(|v| v.trim())
                            .collect::<BTreeSet<_>>()
                            .len()
                            != card.options.len()
                        || card.takeaway.as_deref().is_some_and(|v| !quiz_text(v))
                        || (u.kind == UnitKind::Answer
                            && !card
                                .answer
                                .as_ref()
                                .is_some_and(|a| card.options.contains(a)))
                    {
                        push_issue(&mut issues,"INVALID_QUIZ_CARD",Some(u.page),Some(&u.id),"quiz must meet renderer text and option bounds; answer must be an option");
                    }
                    if !qid.is_empty()
                        && quiz_chapters
                            .insert(qid.to_string(), u.chapter)
                            .is_some_and(|ch| ch != u.chapter)
                    {
                        push_issue(
                            &mut issues,
                            "CROSS_CHAPTER_QUIZ",
                            Some(u.page),
                            Some(&u.id),
                            "question and answer may not cross chapter boundaries",
                        );
                    }
                    if u.kind == UnitKind::Question {
                        if card.answer.is_some() || card.takeaway.is_some() {
                            push_issue(
                                &mut issues,
                                "QUIZ_ANSWER_EXPOSED",
                                Some(u.page),
                                Some(&u.id),
                                "question card must not expose answer or takeaway",
                            );
                        }
                        if !qid.is_empty() {
                            quiz_questions.insert(
                                qid.to_string(),
                                (card.question.clone(), card.options.clone()),
                            );
                        }
                    } else {
                        if card.answer.as_deref().unwrap_or("").trim().is_empty() {
                            push_issue(
                                &mut issues,
                                "MISSING_QUIZ_ANSWER",
                                Some(u.page),
                                Some(&u.id),
                                "answer card requires answer",
                            );
                        }
                        if !qid.is_empty() {
                            match quiz_questions.get(qid) {
                                Some((qt, qo)) if qt == &card.question && qo == &card.options => {}
                                _ => push_issue(
                                    &mut issues,
                                    "QUIZ_MISMATCH",
                                    Some(u.page),
                                    Some(&u.id),
                                    "answer card differs from preceding question card",
                                ),
                            }
                        }
                    }
                }
            }
        }

        if let Some(vis) = &u.visual {
            for mark in &vis.marks {
                let [x, y, w, h] = mark.r#box;
                if ![x, y, w, h].into_iter().all(f64::is_finite)
                    || x < 0.0
                    || y < 0.0
                    || w <= 0.0
                    || h <= 0.0
                    || x + w > 1920.0
                    || y + h > 1080.0
                {
                    push_issue(
                        &mut issues,
                        "MARK_OUT_OF_BOUNDS",
                        Some(u.page),
                        Some(&u.id),
                        "mark box outside 1920x1080 canvas",
                    );
                }
                if !is_valid_hex_color(&mark.color) {
                    push_issue(
                        &mut issues,
                        "INVALID_MARK_COLOR",
                        Some(u.page),
                        Some(&u.id),
                        "mark color must be 6-digit hex RGB",
                    );
                }
                if mark.draw_ms == 0 {
                    push_issue(
                        &mut issues,
                        "INVALID_DRAW_MS",
                        Some(u.page),
                        Some(&u.id),
                        "mark draw_ms must be > 0",
                    );
                }
                match (&mark.start_ms, &mark.anchor) {
                    (Some(_), _) => {}
                    (None, Some(a)) if !a.trim().is_empty() && u.narration.contains(a.as_str()) => {
                    }
                    _ => push_issue(
                        &mut issues,
                        "MISSING_MARK_TIMING",
                        Some(u.page),
                        Some(&u.id),
                        "mark requires start_ms or anchor present in narration",
                    ),
                }
            }
            if let Some(board) = &vis.board {
                if !(1..=4).contains(&board.items.len()) {
                    push_issue(
                        &mut issues,
                        "INVALID_BOARD_ITEMS",
                        Some(u.page),
                        Some(&u.id),
                        "board supports 1..=4 items",
                    );
                }
                for item in &board.items {
                    let char_len = item.text.chars().count();
                    if char_len == 0 || char_len > 12 {
                        push_issue(
                            &mut issues,
                            "INVALID_BOARD_TEXT",
                            Some(u.page),
                            Some(&u.id),
                            "board item text must be 1..=12 chars",
                        );
                    }
                    match (&item.start_ms, &item.anchor) {
                        (Some(_), _) => {}
                        (None, Some(a))
                            if !a.trim().is_empty() && u.narration.contains(a.as_str()) => {}
                        _ => push_issue(
                            &mut issues,
                            "MISSING_BOARD_TIMING",
                            Some(u.page),
                            Some(&u.id),
                            "board item requires start_ms or anchor present in narration",
                        ),
                    }
                }
            }
        }
    }

    for q in draft.units.iter().filter(|u| u.kind == UnitKind::Question) {
        if crate::quiz::leaking_question(draft, q) {
            push_issue(
                &mut issues,
                "QUIZ_DISCLOSURE",
                Some(q.page),
                Some(&q.id),
                "题干、字幕或实际读法提前揭示答案，请修改问题段，将答案放到讲评段。",
            );
        }
    }
    for (qid, kinds) in &quiz_pairs {
        if kinds.as_slice() != [UnitKind::Question, UnitKind::Answer] {
            push_issue(
                &mut issues,
                "INVALID_QUIZ_PAIR_ORDER",
                None,
                None,
                format!("quiz {qid} must be [question, answer], got {kinds:?}"),
            );
        }
    }
    if covered_pages != expected_pages {
        push_issue(
            &mut issues,
            "MISSING_UNIT_PAGE_COVERAGE",
            None,
            None,
            "units must cover every page 1..=page_count",
        );
    }
    let expected_chapters: BTreeSet<u32> = chapter_order.keys().copied().collect();
    if covered_chapters != expected_chapters {
        push_issue(
            &mut issues,
            "EMPTY_CHAPTER",
            None,
            None,
            "every chapter must contain at least one unit",
        );
    }
    let expected_cores: BTreeSet<String> = core_pages.keys().cloned().collect();
    if covered_cores != expected_cores {
        push_issue(
            &mut issues,
            "UNCOVERED_CORE_ITEMS",
            None,
            None,
            "every core_item must be covered by at least one unit",
        );
    }

    if issues.is_empty() {
        Ok(())
    } else {
        Err(ValidationError(issues))
    }
}
