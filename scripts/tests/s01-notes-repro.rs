// Isolated replay only. Copy to crates/engine/tests/s01_notes_repro.rs and run
// cargo test --locked -p studio-engine --test s01_notes_repro -- --nocapture
// Set STUDIO_S01_PPTX to F1 from the fixture generator. No voice is enrolled.
use std::sync::Mutex;
use studio_engine::voice::{synthesize_course_unit, CourseVoiceControls, VoiceMode, VoiceRequest};
use studio_engine::{parse_pptx_bytes, SpeakerRegistry};

#[tokio::test]
async fn ordinary_two_paragraph_note_hits_current_course_subtitle_boundary() {
    let path = std::env::var_os("STUDIO_S01_PPTX").expect("set fictional F1 PPTX");
    let input = std::fs::read(path).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let parsed = parse_pptx_bytes("fictional.pptx", &input, dir.path()).unwrap();
    assert_eq!(parsed.page_count, 3);
    let text = &parsed.slides[0].source_notes;
    assert_eq!(text.lines().count(), 2);
    let result = synthesize_course_unit(
        dir.path(),
        dir.path(),
        &Mutex::new(SpeakerRegistry::default()),
        VoiceRequest {
            speaker_id: "fictional-not-enrolled",
            speaker_rev: 1,
            script: text,
            glossary: "",
            speed: 1.0,
            mode: VoiceMode::Preview,
        },
        CourseVoiceControls {
            cache_scope: "fictional",
            subtitle_text: text,
            temperature: 0.7,
            seed: 100,
            critical_phrases: &[],
            protected_terms: &[],
                        review_binding: None,
        },
    )
    .await;
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("unregistered fictional speaker unexpectedly synthesized audio"),
    };
    println!("F1 two note paragraphs; rejected before enrollment/runtime: {error}");
    assert!(error.contains("换行"), "{error}");
}
