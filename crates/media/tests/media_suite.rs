use std::collections::{BTreeMap, BTreeSet};
use studio_domain::{
    DraftChapter, DraftCoreItem, DraftCourse, DraftUnit, MarkKind, UnitKind, VoiceTone,
};
use studio_media::{
    build_srt, compute_blast_radius, prepare_speech_segments, run_machine_qc,
    select_representative_units, validate_board_phrases, validate_quiz_pair, validate_strokes,
    verify_standalone_audio, AlignmentCacheKey, AudioExportError, AudioExportInput,
    BoardPhraseCheck, LayoutError, QcCheckInput, QcError, QuizPairCheck, SrtCue, StrokeAction,
};

fn sample_course() -> DraftCourse {
    DraftCourse {
        schema_version: 1,
        title: "巡检微课".into(),
        audience: "一线员工".into(),
        source_sha256: "sha".into(),
        page_count: 3,
        chapters: vec![DraftChapter {
            id: 1,
            title: "第一章".into(),
        }],
        core_items: vec![DraftCoreItem {
            id: "c1".into(),
            page: 1,
            text: "MCP 联锁".into(),
            source_id: None,
            quote: None,
        }],
        units: vec![
            DraftUnit {
                id: "u1".into(),
                page: 1,
                chapter: 1,
                kind: UnitKind::Lecture,
                narration: "查看 MCP 联锁曲线".into(),
                tts_input: None,
                core_ids: vec!["c1".into()],
                reference: VoiceTone::Terms,
                speed: 1.0,
                temperature: 0.7,
                pause_after_ms: 400,
                thinking_ms: 0,
                seed: 1,
                locked: false,
                question_id: None,
                card: None,
                visual: None,
            },
            DraftUnit {
                id: "u2".into(),
                page: 2,
                chapter: 1,
                kind: UnitKind::Question,
                narration: "发现渗漏第一步做什么？".into(),
                tts_input: None,
                core_ids: vec![],
                reference: VoiceTone::Question,
                speed: 1.0,
                temperature: 0.7,
                pause_after_ms: 4000,
                thinking_ms: 4000,
                seed: 2,
                locked: false,
                question_id: None,
                card: None,
                visual: None,
            },
            DraftUnit {
                id: "u3".into(),
                page: 2,
                chapter: 1,
                kind: UnitKind::Answer,
                narration: "先隔离警戒并上报。".into(),
                tts_input: None,
                core_ids: vec![],
                reference: VoiceTone::Emphasis,
                speed: 1.0,
                temperature: 0.7,
                pause_after_ms: 500,
                thinking_ms: 0,
                seed: 3,
                locked: false,
                question_id: Some("u2".into()),
                card: None,
                visual: None,
            },
        ],
        critical_phrases: vec![],
        protected_terms: vec!["MCP".into()],
    }
}

#[test]
fn speech_glossary_preserves_subtitles_and_sample_selects_qa_and_terms() {
    let course = sample_course();
    let mut glossary = BTreeMap::new();
    glossary.insert("MCP".to_string(), "M-C-P".to_string());
    let segs = prepare_speech_segments(&course.units, &glossary).unwrap();
    assert_eq!(segs[0].subtitle_text, "查看 MCP 联锁曲线");
    assert_eq!(segs[0].tts_text, "查看 M-C-P 联锁曲线");

    let k1 = AlignmentCacheKey {
        unit_id: "u1".into(),
        wav_sha256: "w1".into(),
        glossary_sha256: "g1".into(),
    }
    .digest();
    assert_eq!(k1.len(), 64);

    let local = compute_blast_radius(&["u1".into(), "u2".into()], &["u1".into()], false, false);
    assert!(!local.full_course_invalidated);
    assert_eq!(local.affected_unit_ids, vec!["u1"]);

    let sample = select_representative_units(&course, &[]);
    assert!(sample.includes_opening);
    assert!(sample.includes_hard_terms);
    assert!(sample.includes_qa_pair);
    assert_eq!(sample.selected_unit_ids, vec!["u1", "u2", "u3"]);
}

#[test]
fn layout_blocks_stroke_overlap_missing_glyphs_and_quiz_leak() {
    assert!(matches!(
        validate_strokes(&[
            StrokeAction {
                id: "s1".into(),
                page: 1,
                kind: MarkKind::Circle,
                start_ms: 1000,
                end_ms: 2500
            },
            StrokeAction {
                id: "s2".into(),
                page: 1,
                kind: MarkKind::Underline,
                start_ms: 2000,
                end_ms: 3000
            },
        ]),
        Err(LayoutError::StrokeOverlap(_, _, 1))
    ));

    let glyphs: BTreeSet<char> = "安全巡检四步法".chars().collect();
    assert!(matches!(
        validate_board_phrases(&BoardPhraseCheck {
            phrases: vec!["安全巡检缺字".into()],
            supported_glyphs: glyphs,
        }),
        Err(LayoutError::MissingFontGlyphs(_))
    ));

    assert!(matches!(
        validate_quiz_pair(&QuizPairCheck {
            question_narration: "答案是隔离警戒，请问第一步做什么？".into(),
            question_options: vec!["A".into(), "B".into()],
            answer_options: vec!["A".into(), "B".into()],
            answer_key: "隔离警戒".into(),
        }),
        Err(LayoutError::QuizAnswerLeaked(_))
    ));
}

#[test]
fn qc_stops_at_pending_primary_review_and_standalone_audio_checks_receipt_guard() {
    let srt = build_srt(&[SrtCue {
        index: 1,
        start_ms: 0,
        end_ms: 4200,
        text: "开场白".into(),
    }]);
    assert!(srt.contains("00:00:00,000 --> 00:00:04,200"));

    assert!(matches!(
        run_machine_qc(&QcCheckInput {
            expected_plan_sha256: "a".repeat(64),
            actual_plan_sha256: "a".repeat(64),
            video_decodable: true,
            black_frame_at_ms: Some(1200),
            expected_unit_ids: vec!["u1".into()],
            present_wav_unit_ids: vec!["u1".into()],
            srt_content: srt.clone(),
        }),
        Err(QcError::BlackFrameDetected(1200))
    ));

    let report = run_machine_qc(&QcCheckInput {
        expected_plan_sha256: "a".repeat(64),
        actual_plan_sha256: "a".repeat(64),
        video_decodable: true,
        black_frame_at_ms: None,
        expected_unit_ids: vec!["u1".into()],
        present_wav_unit_ids: vec!["u1".into()],
        srt_content: srt,
    })
    .unwrap();
    assert_eq!(report.next_state, "pending_primary_review");

    use studio_media::audio_export::{mono_wave, EngineAudioReport};
    let wav = mono_wave(48000, &[0, 8, 0, 248].repeat(24000)).unwrap();
    let report = EngineAudioReport {
        status: "AUDIO_QC_PASSED".into(),
        units: 1,
        speaker_id: "spk-test".into(),
        wav_sha256: "wrong".into(),
        mp3_sha256: "wrong".into(),
        seconds: 1.0,
        human_naturalness_acceptance_claimed: false,
        network_socket_connections: "blocked".into(),
        downloads: 0,
    };
    let input = AudioExportInput {
        report: &report,
        wav: &wav,
        mp3: &[1],
        speaker_id: "spk-test",
        unit_count: 1,
        full_script: "完整讲稿",
    };
    assert_eq!(
        verify_standalone_audio(&input).unwrap_err(),
        AudioExportError::ReceiptGuardFailed
    );
    assert_eq!(
        verify_standalone_audio(&AudioExportInput {
            wav: b"RIFF$\0\0\0",
            ..input
        })
        .unwrap_err(),
        AudioExportError::InvalidAudioSignal
    );
}

#[test]
fn sample_keeps_question_and_answer_linked_by_shared_pair_id() {
    let mut d = sample_course();
    let q = d
        .units
        .iter_mut()
        .find(|u| u.kind == UnitKind::Question)
        .unwrap();
    q.question_id = Some("pair-not-a-unit-id".into());
    let a = d
        .units
        .iter_mut()
        .find(|u| u.kind == UnitKind::Answer)
        .unwrap();
    a.question_id = Some("pair-not-a-unit-id".into());
    let aid = a.id.clone();
    let manifest = select_representative_units(&d, &[]);
    assert!(manifest.includes_qa_pair);
    assert!(manifest.selected_unit_ids.contains(&aid));
}
