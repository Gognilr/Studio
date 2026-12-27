use std::path::PathBuf;
use studio_domain::engine_map::{proposal_to_draft, to_engine_course};
use studio_domain::{
    sha256_hex, validate_draft, validate_proposal, DraftChapter, DraftCoreItem, DraftCourse,
    DraftUnit, SourceDeck, TeachingProposal, UnitKind, VoiceTone,
};

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../RustStudio-Plan/examples")
}

#[test]
fn golden_examples_roundtrip_and_engine_mapping() {
    let src_bytes = std::fs::read(examples_dir().join("source.json")).expect("read source.json");
    let les_bytes = std::fs::read(examples_dir().join("lesson.json")).expect("read lesson.json");

    let source: SourceDeck = serde_json::from_slice(&src_bytes).expect("parse source");
    let proposal: TeachingProposal = serde_json::from_slice(&les_bytes).expect("parse lesson");

    validate_proposal(&source, &proposal).expect("golden proposal must pass");

    let roundtrip: TeachingProposal =
        serde_json::from_str(&serde_json::to_string(&proposal).unwrap()).unwrap();
    assert_eq!(proposal, roundtrip);

    let src_sha = sha256_hex(&src_bytes);
    let draft = proposal_to_draft(&source, &proposal, &src_sha).expect("map proposal to draft");
    assert_eq!(draft.units.len(), 3);
    assert_eq!(draft.units[0].id, "p0001_u001");
    assert_eq!(draft.units[1].id, "p0002_u001");
    assert_eq!(draft.units[2].id, "p0002_u002");

    let (engine_plan, digest) =
        to_engine_course(&draft, "profile.json").expect("map draft to engine course.json");
    assert_eq!(digest.len(), 64);
    assert_eq!(engine_plan.units[0].pause_after, 0.4);
    assert_eq!(
        engine_plan.units[0].tts_input,
        engine_plan.units[0].narration
    );
}

#[test]
fn unknown_field_is_rejected() {
    let mut val: serde_json::Value =
        serde_json::from_slice(&std::fs::read(examples_dir().join("lesson.json")).unwrap())
            .unwrap();
    val["tool"] = serde_json::json!("forbidden");
    let res: Result<TeachingProposal, _> = serde_json::from_value(val);
    assert!(res.is_err(), "unknown field must be rejected");
}

#[test]
fn zero_quiz_chinese_protected_terms_course_passes() {
    let draft = DraftCourse {
        schema_version: 1,
        title: "4:3 信息安全基础课".to_string(),
        audience: "新员工".to_string(),
        source_sha256: sha256_hex(b"dummy-pptx"),
        page_count: 1,
        chapters: vec![DraftChapter {
            id: 1,
            title: "第一章 规范与留痕".to_string(),
        }],
        core_items: vec![DraftCoreItem {
            id: "c1".to_string(),
            page: 1,
            text: "明确数据分级".to_string(),
            source_id: None,
            quote: None,
        }],
        units: vec![DraftUnit {
            id: "p0001_u001".to_string(),
            page: 1,
            chapter: 1,
            kind: UnitKind::Lecture,
            narration: "请先确认 MCP 工具权限边界，再导出报告。".to_string(),
            tts_input: Some("请先确认 M C P 工具权限边界，再导出报告。".to_string()),
            core_ids: vec!["c1".to_string()],
            reference: VoiceTone::Neutral,
            speed: 0.98,
            temperature: 0.85,
            pause_after_ms: 400,
            thinking_ms: 0,
            seed: 42,
            locked: false,
            question_id: None,
            card: None,
            visual: None,
        }],
        critical_phrases: vec!["权限边界".to_string()],
        protected_terms: vec!["MCP".to_string()],
    };
    validate_draft(&draft).expect("valid zero-quiz course must pass");
}

#[test]
fn negative_variants_report_exact_page_and_unit() {
    let src: SourceDeck =
        serde_json::from_slice(&std::fs::read(examples_dir().join("source.json")).unwrap())
            .unwrap();
    let les: TeachingProposal =
        serde_json::from_slice(&std::fs::read(examples_dir().join("lesson.json")).unwrap())
            .unwrap();
    let base = proposal_to_draft(&src, &les, &sha256_hex(b"s")).unwrap();

    // 1. Cross-page core_id
    let mut bad_cross = base.clone();
    bad_cross.units[0].core_ids = vec!["k2".to_string()];
    let err = validate_draft(&bad_cross).unwrap_err();
    assert!(err.issues().iter().any(|i| i.code == "CROSS_PAGE_CORE_ID"
        && i.page == Some(1)
        && i.unit_id.as_deref() == Some("p0001_u001")));

    // 2. Reversed page order
    let mut bad_rev = base.clone();
    bad_rev.units.swap(0, 1);
    let err = validate_draft(&bad_rev).unwrap_err();
    assert!(err.issues().iter().any(|i| i.code == "PAGE_REVERSAL"));

    // 3. Missing page coverage
    let mut bad_missing = base.clone();
    bad_missing.page_count = 3;
    let err = validate_draft(&bad_missing).unwrap_err();
    assert!(err
        .issues()
        .iter()
        .any(|i| i.code == "MISSING_UNIT_PAGE_COVERAGE"));

    // 4. Windows reserved name
    let mut bad_win = base.clone();
    bad_win.units[0].id = "con".to_string();
    let err = validate_draft(&bad_win).unwrap_err();
    assert!(err
        .issues()
        .iter()
        .any(|i| i.code == "RESERVED_WINDOWS_NAME" && i.unit_id.as_deref() == Some("con")));

    // 5. NaN speed
    let mut bad_nan = base.clone();
    bad_nan.units[0].speed = f64::NAN;
    let err = validate_draft(&bad_nan).unwrap_err();
    assert!(err.issues().iter().any(|i| i.code == "INVALID_SPEED"));

    // 6. Answer before question
    let mut bad_quiz = base.clone();
    bad_quiz.units.swap(1, 2);
    let err = validate_draft(&bad_quiz).unwrap_err();
    assert!(err
        .issues()
        .iter()
        .any(|i| i.code == "INVALID_QUIZ_PAIR_ORDER"));
}

#[test]
fn s07_question_cards_have_production_bounds_and_cannot_cross_chapters() {
    let b = std::fs::read(examples_dir().join("source.json")).unwrap();
    let src: SourceDeck = serde_json::from_slice(&b).unwrap();
    let lesson: TeachingProposal =
        serde_json::from_slice(&std::fs::read(examples_dir().join("lesson.json")).unwrap())
            .unwrap();
    let valid = proposal_to_draft(&src, &lesson, &sha256_hex(&b)).unwrap();
    for case in ["cross", "wrong_answer", "13_options", "long_card"] {
        let mut d = valid.clone();
        match case {
            "cross" => {
                d.chapters.push(DraftChapter {
                    id: 77,
                    title: "新章".into(),
                });
                d.units[2].chapter = 77;
            }
            "wrong_answer" => {
                d.units[2].card.as_mut().unwrap().answer = Some("非选项".into());
            }
            "13_options" => {
                for u in &mut d.units[1..] {
                    u.card.as_mut().unwrap().options =
                        (0..13).map(|n| format!("选项{n}")).collect();
                }
            }
            _ => {
                for u in &mut d.units[1..] {
                    u.card.as_mut().unwrap().question = "题".repeat(1001);
                }
            }
        }
        let code = if case == "cross" {
            "CROSS_CHAPTER_QUIZ"
        } else {
            "INVALID_QUIZ_CARD"
        };
        assert!(
            validate_draft(&d)
                .unwrap_err()
                .issues()
                .iter()
                .any(|i| i.code == code),
            "{case}"
        );
    }
}
