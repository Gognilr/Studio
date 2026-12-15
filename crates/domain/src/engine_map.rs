use crate::models::{
    DraftChapter, DraftCoreItem, DraftCourse, DraftMark, DraftUnit, DraftVisual, QuizCard,
    SourceDeck, TeachingProposal,
};
use crate::validate::{validate_draft, validate_proposal, ValidationError};
use crate::{ms_to_seconds, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Legacy Python `course.py` compatible `course.json` representation.
/// Never writes or signs `content_review.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCoursePlan {
    pub title: String,
    pub audience: String,
    pub source_sha256: String,
    pub profile: String,
    pub chapters: Vec<EngineChapter>,
    pub core_items: Vec<EngineCoreItem>,
    pub units: Vec<EngineUnit>,
    pub critical_phrases: Vec<String>,
    pub protected_terms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineChapter {
    pub id: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCoreItem {
    pub id: String,
    pub page: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineUnit {
    pub id: String,
    pub page: u32,
    pub chapter: u32,
    pub kind: String,
    pub narration: String,
    pub tts_input: String,
    pub core_ids: Vec<String>,
    pub reference: String,
    pub speed: f64,
    pub temperature: f64,
    pub pause_after: f64,
    pub thinking_seconds: f64,
    pub seed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<QuizCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual: Option<EngineVisual>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineVisual {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<EngineMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<EngineBoard>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineMark {
    pub target: String,
    pub r#box: [f64; 4],
    pub kind: String,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    pub draw_seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBoard {
    pub title: String,
    pub flow: bool,
    pub items: Vec<EngineBoardItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBoardItem {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
}

/// Convert a validated `TeachingProposal` into an editable `DraftCourse`.
/// Unresolved proposal marks are omitted until positioned by local editor/shapes (no fake boxes).
pub fn proposal_to_draft(
    source: &SourceDeck,
    proposal: &TeachingProposal,
    source_sha256: &str,
) -> Result<DraftCourse, ValidationError> {
    validate_proposal(source, proposal)?;

    let mut chapter_id_map: BTreeMap<String, u32> = BTreeMap::new();
    let mut chapters = Vec::with_capacity(proposal.chapters.len());
    for (idx, ch) in proposal.chapters.iter().enumerate() {
        let id = (idx + 1) as u32;
        chapter_id_map.insert(ch.key.clone(), id);
        chapters.push(DraftChapter {
            id,
            title: ch.title.clone(),
        });
    }

    let core_items: Vec<DraftCoreItem> = proposal
        .core_items
        .iter()
        .map(|c| DraftCoreItem {
            id: c.key.clone(),
            page: c.page,
            text: c.text.clone(),
            source_id: Some(c.source_id.clone()),
            quote: Some(c.quote.clone()),
        })
        .collect();

    let mut page_counters: BTreeMap<u32, u32> = BTreeMap::new();
    let mut units = Vec::with_capacity(proposal.units.len());
    for u in &proposal.units {
        let seq = page_counters.entry(u.page).or_insert(0);
        *seq += 1;
        let id = format!("p{:04}_u{:03}", u.page, *seq);
        let chapter = chapter_id_map[&u.chapter];
        units.push(DraftUnit {
            id,
            page: u.page,
            chapter,
            kind: u.kind,
            narration: u.narration.clone(),
            tts_input: None,
            core_ids: u.core_keys.clone(),
            reference: u.tone,
            speed: 0.98,
            temperature: 0.85,
            pause_after_ms: 400,
            thinking_ms: 0,
            seed: 42,
            locked: false,
            question_id: u.pair.clone(),
            card: u.card.clone(),
            visual: None,
        });
    }

    let draft = DraftCourse {
        schema_version: 1,
        title: source.title.clone(),
        audience: source.audience.clone(),
        source_sha256: source_sha256.to_string(),
        page_count: source.pages.len() as u32,
        chapters,
        core_items,
        units,
        critical_phrases: Vec::new(),
        protected_terms: Vec::new(),
    };
    validate_draft(&draft)?;
    Ok(draft)
}

/// Map a validated `DraftCourse` to the legacy Python `course.json` format and compute its byte SHA-256.
pub fn to_engine_course(
    draft: &DraftCourse,
    profile_path: &str,
) -> Result<(EngineCoursePlan, String), ValidationError> {
    validate_draft(draft)?;

    let chapters = draft
        .chapters
        .iter()
        .map(|c| EngineChapter {
            id: c.id,
            title: c.title.clone(),
        })
        .collect();

    let core_items = draft
        .core_items
        .iter()
        .map(|c| EngineCoreItem {
            id: c.id.clone(),
            page: c.page,
            text: c.text.clone(),
        })
        .collect();

    let units = draft
        .units
        .iter()
        .map(|u| EngineUnit {
            id: u.id.clone(),
            page: u.page,
            chapter: u.chapter,
            kind: u.kind.as_str().to_string(),
            narration: u.narration.clone(),
            tts_input: u.tts_input.clone().unwrap_or_else(|| u.narration.clone()),
            core_ids: u.core_ids.clone(),
            reference: u.reference.as_str().to_string(),
            speed: u.speed,
            temperature: u.temperature,
            pause_after: ms_to_seconds(u.pause_after_ms),
            thinking_seconds: ms_to_seconds(u.thinking_ms),
            seed: u.seed,
            question_id: u.question_id.clone(),
            card: u.card.clone(),
            visual: u.visual.as_ref().map(map_visual),
        })
        .collect();

    let plan = EngineCoursePlan {
        title: draft.title.clone(),
        audience: draft.audience.clone(),
        source_sha256: draft.source_sha256.clone(),
        profile: profile_path.to_string(),
        chapters,
        core_items,
        units,
        critical_phrases: draft.critical_phrases.clone(),
        protected_terms: draft.protected_terms.clone(),
    };

    let bytes =
        serde_json::to_vec_pretty(&plan).expect("EngineCoursePlan serialization is infallible");
    let digest = sha256_hex(&bytes);
    Ok((plan, digest))
}

fn map_visual(v: &DraftVisual) -> EngineVisual {
    EngineVisual {
        image: v.image.clone(),
        marks: v.marks.iter().map(map_mark).collect(),
        board: v.board.as_ref().map(|b| EngineBoard {
            title: b.title.clone(),
            flow: b.flow,
            items: b
                .items
                .iter()
                .map(|i| EngineBoardItem {
                    text: i.text.clone(),
                    anchor: i.anchor.clone(),
                    start: i.start_ms.map(ms_to_seconds),
                    draw_seconds: i.draw_ms.map(ms_to_seconds),
                    end: i.end_ms.map(ms_to_seconds),
                })
                .collect(),
        }),
    }
}

fn map_mark(m: &DraftMark) -> EngineMark {
    EngineMark {
        target: m.target.clone(),
        r#box: m.r#box,
        kind: m.kind.as_str().to_string(),
        color: m.color.clone(),
        anchor: m.anchor.clone(),
        start: m.start_ms.map(ms_to_seconds),
        draw_seconds: ms_to_seconds(m.draw_ms),
        end: m.end_ms.map(ms_to_seconds),
    }
}
