use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use studio_domain::{
    validate_draft, DraftChapter, DraftCoreItem, DraftCourse, DraftUnit, UnitKind, VoiceTone,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ManualImportError {
    #[error("ambiguous or invalid page heading on line {line}: '{raw}'")]
    AmbiguousPageHeading { line: usize, raw: String },
    #[error("page {page} exceeds deck page_count {max_pages}")]
    PageOutOfRange { page: u32, max_pages: u32 },
    #[error("no narration units found in input")]
    EmptyScript,
    #[error("incomplete content review: missing reviewed pages {0:?}")]
    IncompleteReview(Vec<u32>),
    #[error("draft validation failed with {0} issue(s)")]
    DraftInvalid(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualImportResult {
    pub course: DraftCourse,
    pub missing_pages: Vec<u32>,
}

/// Imports `# Page N` or `# 第 N 页` Markdown into a structured `DraftCourse` (ZK-12).
/// Flags ambiguous page headings and missing page gaps rather than bypassing silently.
pub fn import_markdown_script(
    title: &str,
    audience: &str,
    source_sha256: &str,
    deck_page_count: u32,
    markdown: &str,
) -> Result<ManualImportResult, ManualImportError> {
    let mut current_page: Option<u32> = None;
    let mut units = Vec::new();
    let mut core_items = Vec::new();
    let mut seen_pages = BTreeSet::new();
    let mut seq = 0u32;

    for (idx, raw_line) in markdown.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(heading) = line.strip_prefix('#') {
            let clean = heading.trim().trim_start_matches('#').trim();
            let digits: String = clean.chars().filter(|c| c.is_ascii_digit()).collect();
            let page_num =
                digits
                    .parse::<u32>()
                    .map_err(|_| ManualImportError::AmbiguousPageHeading {
                        line: idx + 1,
                        raw: line.to_string(),
                    })?;
            if page_num == 0 || page_num > deck_page_count {
                return Err(ManualImportError::PageOutOfRange {
                    page: page_num,
                    max_pages: deck_page_count,
                });
            }
            current_page = Some(page_num);
            seen_pages.insert(page_num);
            continue;
        }

        let page = current_page.ok_or_else(|| ManualImportError::AmbiguousPageHeading {
            line: idx + 1,
            raw: line.to_string(),
        })?;
        seq += 1;
        let core_id = format!("c-{seq:03}");
        core_items.push(DraftCoreItem {
            id: core_id.clone(),
            page,
            text: line.chars().take(48).collect(),
            source_id: Some(format!("md-line-{}", idx + 1)),
            quote: Some(line.to_string()),
        });
        units.push(DraftUnit {
            id: format!("u-{seq:03}"),
            page,
            chapter: 1,
            kind: UnitKind::Lecture,
            narration: line.to_string(),
            tts_input: None,
            core_ids: vec![core_id],
            reference: VoiceTone::Neutral,
            speed: 1.0,
            temperature: 0.7,
            pause_after_ms: 450,
            thinking_ms: 0,
            seed: 100 + seq,
            locked: false,
            question_id: None,
            card: None,
            visual: None,
        });
    }

    if units.is_empty() {
        return Err(ManualImportError::EmptyScript);
    }

    units.sort_by_key(|u| u.page);

    let missing_pages = (1..=deck_page_count)
        .filter(|p| !seen_pages.contains(p))
        .collect();

    let course = DraftCourse {
        schema_version: 1,
        title: title.to_string(),
        audience: audience.to_string(),
        source_sha256: source_sha256.to_string(),
        page_count: deck_page_count,
        chapters: vec![DraftChapter {
            id: 1,
            title: "主体课程".to_string(),
        }],
        core_items,
        units,
        critical_phrases: vec![],
        protected_terms: vec![],
    };

    Ok(ManualImportResult {
        course,
        missing_pages,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentReviewEvidence {
    pub reviewer: String,
    pub reviewed_pages: BTreeSet<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenCourseBinding {
    pub course_plan_sha256: String,
    pub reviewer: String,
    pub reviewed_page_count: usize,
}

/// Verifies every page in the draft has real review evidence, validates domain rules,
/// and returns a deterministic `course_plan_sha256` binding (ZK-12).
pub fn freeze_reviewed_course(
    course: &DraftCourse,
    evidence: &ContentReviewEvidence,
) -> Result<FrozenCourseBinding, ManualImportError> {
    let required_pages: BTreeSet<u32> = course.units.iter().map(|u| u.page).collect();
    let missing: Vec<u32> = required_pages
        .difference(&evidence.reviewed_pages)
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(ManualImportError::IncompleteReview(missing));
    }

    if let Err(issues) = validate_draft(course) {
        return Err(ManualImportError::DraftInvalid(issues.0.len()));
    }

    let canonical = serde_json::to_string(course).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    let sha = hex::encode(hasher.finalize());

    Ok(FrozenCourseBinding {
        course_plan_sha256: sha,
        reviewer: evidence.reviewer.clone(),
        reviewed_page_count: evidence.reviewed_pages.len(),
    })
}
