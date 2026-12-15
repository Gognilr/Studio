//! Manual & AI course direction: Markdown/note ingestion, content review freeze,
//! outline coverage checks, inline diff/critic, and vision contain coordinate mapping
//! (ZK-12, ZK-17, ZK-18, ZK-19).

pub mod diff;
pub mod manual;
pub mod outline;
pub mod vision;

pub use diff::{
    apply_proposal_if_fresh, run_builtin_critic, CriticWarning, ProposalPatch, SegmentDiff,
};
pub use manual::{
    freeze_reviewed_course, import_markdown_script, ContentReviewEvidence, FrozenCourseBinding,
    ManualImportError, ManualImportResult,
};
pub use outline::{
    detect_sensitive_tokens, plan_windows, verify_outline_coverage, CoverageIssue, OutlineWindow,
};
pub use vision::{
    contain_to_normalized, normalized_to_contain, resolve_vision_candidate, ContainViewport,
    MarkCandidate, NormalizedBox, PixelBox, VisionResolution,
};
