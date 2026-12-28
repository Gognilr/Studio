use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use studio_domain::MarkKind;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LayoutError {
    #[error("stroke '{0}' overlaps in time with stroke '{1}' on page {2}")]
    StrokeOverlap(String, String, u32),
    #[error("stroke '{0}' duration {1}ms is invalid")]
    InvalidDuration(String, u32),
    #[error("board must contain 1..=4 phrases (got {0})")]
    InvalidPhraseCount(usize),
    #[error("board phrase '{0}' exceeds 12 characters")]
    PhraseTooLong(String),
    #[error("missing glyphs {0:?} in stroke font; cannot fabricate stroke order")]
    MissingFontGlyphs(Vec<char>),
    #[error("quiz question and answer options must match identically")]
    QuizOptionsMismatch,
    #[error("quiz question prompt/audio leaks the answer '{0}' prematurely")]
    QuizAnswerLeaked(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrokeAction {
    pub id: String,
    pub page: u32,
    pub kind: MarkKind,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// Validates stroke actions scheduled against real alignment without time overlap (ZK-20).
pub fn validate_strokes(actions: &[StrokeAction]) -> Result<(), LayoutError> {
    let mut sorted = actions.to_vec();
    sorted.sort_by_key(|a| (a.page, a.start_ms));

    for a in &sorted {
        if a.end_ms <= a.start_ms {
            return Err(LayoutError::InvalidDuration(a.id.clone(), 0));
        }
    }
    for pair in sorted.windows(2) {
        let prev = &pair[0];
        let next = &pair[1];
        if prev.page == next.page && next.start_ms < prev.end_ms {
            return Err(LayoutError::StrokeOverlap(
                prev.id.clone(),
                next.id.clone(),
                prev.page,
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct BoardPhraseCheck {
    pub phrases: Vec<String>,
    pub supported_glyphs: BTreeSet<char>,
}

/// Enforces 1–4 phrases, <=12 chars each, and rejects missing stroke-font glyphs (ZK-20).
pub fn validate_board_phrases(check: &BoardPhraseCheck) -> Result<(), LayoutError> {
    if check.phrases.is_empty() || check.phrases.len() > 4 {
        return Err(LayoutError::InvalidPhraseCount(check.phrases.len()));
    }
    let mut missing = Vec::new();
    for p in &check.phrases {
        let len = p.chars().count();
        if len == 0 || len > 12 {
            return Err(LayoutError::PhraseTooLong(p.clone()));
        }
        for ch in p.chars() {
            if !ch.is_whitespace()
                && !check.supported_glyphs.contains(&ch)
                && !missing.contains(&ch)
            {
                missing.push(ch);
            }
        }
    }
    if !missing.is_empty() {
        return Err(LayoutError::MissingFontGlyphs(missing));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct QuizPairCheck {
    pub question_narration: String,
    pub question_options: Vec<String>,
    pub answer_options: Vec<String>,
    pub answer_key: String,
}

/// Ensures quiz question/answer options match verbatim and the question never leaks the answer (ZK-20).
pub fn validate_quiz_pair(check: &QuizPairCheck) -> Result<(), LayoutError> {
    if check.question_options != check.answer_options {
        return Err(LayoutError::QuizOptionsMismatch);
    }
    if studio_domain::quiz::reveals_answer(
        &check.question_narration,
        &check.question_options,
        &check.answer_key,
    ) {
        return Err(LayoutError::QuizAnswerLeaked(check.answer_key.clone()));
    }
    Ok(())
}
