use std::collections::BTreeSet;
use studio_director::{
    apply_proposal_if_fresh, contain_to_normalized, detect_sensitive_tokens,
    freeze_reviewed_course, import_markdown_script, normalized_to_contain, plan_windows,
    resolve_vision_candidate, run_builtin_critic, verify_outline_coverage, ContainViewport,
    ContentReviewEvidence, MarkCandidate, NormalizedBox, ProposalPatch, VisionResolution,
};

#[test]
fn manual_markdown_import_and_freeze_binding() {
    let gap_md = "# 第 1 页\n先校准四合一气体检测仪。\n# 第 3 页\n严禁带压紧固法兰螺栓。\n";
    let gap_res = import_markdown_script("安全巡检", "班组长", "sha-demo", 3, gap_md).unwrap();
    assert_eq!(gap_res.missing_pages, vec![2]);

    let md = "# 第 1 页\n先校准四合一气体检测仪。\n# 第 2 页\n严禁带压紧固法兰螺栓。\n";
    let res = import_markdown_script("安全巡检", "班组长", "sha-demo", 2, md).unwrap();
    assert!(res.missing_pages.is_empty());
    assert!(verify_outline_coverage(&res.course).is_empty());
    assert!(
        detect_sensitive_tokens("严禁带压紧固，不得超过 0.85 MPa").contains(&"严禁".to_string())
    );

    // Missing page 3 review blocks freeze
    let mut partial = BTreeSet::new();
    partial.insert(1);
    assert!(freeze_reviewed_course(
        &res.course,
        &ContentReviewEvidence {
            reviewer: "主审员".into(),
            reviewed_pages: partial,
        }
    )
    .is_err());

    let mut full = BTreeSet::new();
    full.insert(1);
    full.insert(2);
    let frozen = freeze_reviewed_course(
        &res.course,
        &ContentReviewEvidence {
            reviewer: "主审员".into(),
            reviewed_pages: full,
        },
    )
    .unwrap();
    assert_eq!(frozen.course_plan_sha256.len(), 64);
    assert_eq!(plan_windows(12, 5).len(), 3);
}

#[test]
fn proposal_diff_blocks_stale_overwrite_and_critic_flags_drift() {
    let patch = ProposalPatch {
        unit_id: "u-01".into(),
        base_rev: 2,
        proposed_narration: "可以带压微调螺栓".into(),
        mode: "simpler".into(),
    };
    assert!(apply_proposal_if_fresh("严禁带压紧固", 3, false, &patch).is_err());
    assert!(apply_proposal_if_fresh("严禁带压紧固", 2, true, &patch).is_err());
    assert!(apply_proposal_if_fresh("严禁带压紧固", 2, false, &patch).is_ok());

    let warnings = run_builtin_critic("u-01", "严禁超过 0.85 MPa", "超过压力阈值就报警");
    assert!(warnings.iter().any(|w| w.category == "negation_drift"));
    assert!(warnings.iter().any(|w| w.category == "numeric_drift"));
}

#[test]
fn vision_contain_transform_roundtrips_and_escalates_ambiguous_marks() {
    let vp = ContainViewport {
        container_w: 1000.0,
        container_h: 800.0,
        media_w: 1920.0,
        media_h: 1080.0,
    };
    let orig = NormalizedBox {
        x: 0.2,
        y: 0.25,
        w: 0.3,
        h: 0.2,
    };
    let px = normalized_to_contain(orig, vp);
    let back = contain_to_normalized(px, vp);
    assert!((orig.x - back.x).abs() < 1e-6);
    assert!((orig.y - back.y).abs() < 1e-6);

    let ambig = resolve_vision_candidate(&MarkCandidate {
        target: "阀门".into(),
        confidence: 0.92,
        duplicate_matches: 2,
        proposed_box: Some(orig),
    });
    assert!(matches!(
        ambig,
        VisionResolution::NeedsManualSelection { .. }
    ));

    let ok = resolve_vision_candidate(&MarkCandidate {
        target: "预警线".into(),
        confidence: 0.91,
        duplicate_matches: 1,
        proposed_box: Some(orig),
    });
    assert!(matches!(
        ok,
        VisionResolution::Accepted {
            in_subtitle_safe_zone: true,
            ..
        }
    ));
}
