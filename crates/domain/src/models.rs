use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Main lifecycle stage of a course project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseStage {
    Intake,
    Script,
    Sample,
    Produce,
    Review,
    Delivered,
}

/// Voice speaking context role supported by the offline voice engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceTone {
    Neutral,
    Explanation,
    Question,
    Emphasis,
    Closing,
    Terms,
}

impl VoiceTone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Explanation => "explanation",
            Self::Question => "question",
            Self::Emphasis => "emphasis",
            Self::Closing => "closing",
            Self::Terms => "terms",
        }
    }
}

/// Teaching unit kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Lecture,
    Question,
    Answer,
    Summary,
}

impl UnitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lecture => "lecture",
            Self::Question => "question",
            Self::Answer => "answer",
            Self::Summary => "summary",
        }
    }
}

/// Visual pen mark shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    Underline,
    Circle,
    Check,
    Bracket,
}

impl MarkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Underline => "underline",
            Self::Circle => "circle",
            Self::Check => "check",
            Self::Bracket => "bracket",
        }
    }
}

/// Source slide block type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceBlockType {
    Text,
    Note,
    Table,
}

/// Immutable source material extracted from a PPTX deck.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDeck {
    pub title: String,
    pub audience: String,
    #[serde(default)]
    pub source_sha256: Option<String>,
    pub pages: Vec<SourcePage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcePage {
    pub page: u32,
    pub blocks: Vec<SourceBlock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceBlock {
    pub id: String,
    #[serde(rename = "type")]
    pub block_type: SourceBlockType,
    pub text: String,
}

/// Model-generated teaching proposal (strictly matches `proposal.schema.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeachingProposal {
    pub schema_version: u32,
    pub chapters: Vec<ProposalChapter>,
    pub core_items: Vec<ProposalCoreItem>,
    pub units: Vec<ProposalUnit>,
    pub gaps: Vec<ProposalGap>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalChapter {
    pub key: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalCoreItem {
    pub key: String,
    pub page: u32,
    pub source_id: String,
    pub quote: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalUnit {
    pub page: u32,
    pub chapter: String,
    pub kind: UnitKind,
    pub narration: String,
    pub core_keys: Vec<String>,
    pub tone: VoiceTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<ProposalMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<QuizCard>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalMark {
    pub target: String,
    pub anchor: String,
    pub kind: MarkKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalGap {
    pub page: u32,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuizCard {
    pub question: String,
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeaway: Option<String>,
}

/// Editable course draft stored in `versions/<rev>/draft.json`.
/// All durations and timestamps use integer milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftCourse {
    pub schema_version: u32,
    pub title: String,
    pub audience: String,
    pub source_sha256: String,
    pub page_count: u32,
    pub chapters: Vec<DraftChapter>,
    pub core_items: Vec<DraftCoreItem>,
    pub units: Vec<DraftUnit>,
    #[serde(default)]
    pub critical_phrases: Vec<String>,
    #[serde(default)]
    pub protected_terms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftChapter {
    pub id: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftCoreItem {
    pub id: String,
    pub page: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

fn default_speed() -> f64 {
    0.98
}

fn default_temperature() -> f64 {
    0.85
}

fn default_pause_after_ms() -> u32 {
    400
}

fn default_seed() -> u32 {
    42
}

fn default_tone() -> VoiceTone {
    VoiceTone::Neutral
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftUnit {
    pub id: String,
    pub page: u32,
    pub chapter: u32,
    pub kind: UnitKind,
    pub narration: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_input: Option<String>,
    pub core_ids: Vec<String>,
    #[serde(default = "default_tone")]
    pub reference: VoiceTone,
    #[serde(default = "default_speed")]
    pub speed: f64,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default = "default_pause_after_ms")]
    pub pause_after_ms: u32,
    #[serde(default)]
    pub thinking_ms: u32,
    #[serde(default = "default_seed")]
    pub seed: u32,
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<QuizCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual: Option<DraftVisual>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftVisual {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub marks: Vec<DraftMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<DraftBoard>,
}

fn default_mark_color() -> String {
    "df5139".to_string()
}

fn default_draw_ms() -> u32 {
    1000
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftMark {
    pub target: String,
    pub r#box: [f64; 4],
    pub kind: MarkKind,
    #[serde(default = "default_mark_color")]
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u32>,
    #[serde(default = "default_draw_ms")]
    pub draw_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftBoard {
    pub title: String,
    #[serde(default)]
    pub flow: bool,
    pub items: Vec<DraftBoardItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftBoardItem {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u32>,
}

/// Immutable frozen plan snapshot ready for engine mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenPlan {
    pub schema_version: u32,
    pub revision: u32,
    pub plan_sha256: String,
    pub draft: DraftCourse,
}

/// Review evidence records (never written directly by AI models).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentReview {
    pub status: String,
    pub source_sha256: String,
    pub course_plan_sha256: String,
    pub reviewed_pages: Vec<u32>,
    pub core_ids_reviewed: Vec<String>,
    pub basis: String,
    #[serde(default)]
    pub corrections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceUnitReview {
    pub status: String,
    pub audio_sha256: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceReview {
    pub units: BTreeMap<String, VoiceUnitReview>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrimaryReview {
    pub status: String,
    pub full_video_sha256: String,
    pub reviewed_scene_ids: Vec<String>,
    pub basis: String,
    pub continuous_human_listening_performed: bool,
    pub continuous_motion_watch_performed: bool,
}

/// Produced artifact record tracked in SQLite and manifests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactRecord {
    pub id: String,
    pub project_id: String,
    pub rev: u32,
    pub role: String,
    pub unit_id: Option<String>,
    pub input_sha: String,
    pub file_sha: String,
    pub relative_path: String,
    pub bytes: u64,
    pub state: String,
}
