//! Speech synthesis planning, alignment cache, representative sample selection,
//! stroke/board/quiz layout validation, SRT/QC verification, and standalone audio
//! export (ZK-13, ZK-14, ZK-20, ZK-22, ZK-24).

mod bounded_tool;
pub mod clip_cleanup;
pub use bounded_tool::{cancellation_scope, run_owned_tool};
pub mod audio_export;
pub mod layout;
pub mod native_render;
pub mod qc;
pub mod quiz_card;
pub mod reading_policy;
pub mod sample;
pub mod speech;

pub use audio_export::{
    verify_standalone_audio, AudioExportError, AudioExportInput, AudioExportReceipt,
};
pub use layout::{
    validate_board_phrases, validate_quiz_pair, validate_strokes, BoardPhraseCheck, LayoutError,
    QuizPairCheck, StrokeAction,
};
pub use native_render::{render_course, RelativeCue, RenderScene, RenderedCourse};
pub use qc::{build_srt, run_machine_qc, QcCheckInput, QcError, QcReport, SrtCue};
pub use sample::{select_representative_units, SampleManifest};
pub use speech::{
    compute_blast_radius, prepare_speech_segments, AlignmentCacheKey, BlastRadius, SpeechError,
    SpeechSegmentPlan,
};

pub mod motion;
pub mod protected_cache;
pub mod sample_stream;

/// 在 Windows 上为子进程设置 `CREATE_NO_WINDOW`，避免 GUI 模式下闪现控制台黑窗。
#[cfg(windows)]
pub(crate) fn hide_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
pub(crate) fn hide_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd
}
