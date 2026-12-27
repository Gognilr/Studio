//! Isolated cloud integration exercise, NOT a sign-off by a human watching or listening.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use studio_export::*;
use studio_media::{
    native_render::{render_course, RelativeCue, RenderScene},
    run_machine_qc, QcCheckInput,
};
fn tool(key: &str, default: &str) -> PathBuf {
    std::env::var_os(key)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}
fn make(exe: &Path, root: &Path, n: &str, ch: u32) -> RenderScene {
    let png = root.join(format!("s{ch}.png"));
    let wav = root.join(format!("s{ch}.wav"));
    assert!(Command::new(exe)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=orange:s=800x600",
            "-vframes",
            "1",
            "-threads",
            "1"
        ])
        .arg(&png)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(exe)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:duration=0.4:sample_rate=48000",
            "-c:a",
            "pcm_s16le"
        ])
        .arg(&wav)
        .status()
        .unwrap()
        .success());
    RenderScene {
        motion_video: None,
        review_points: vec![],
        id: format!("u{ch}"),
        chapter: ch,
        image: png,
        wav,
        narration: n.to_string(),
        cues: vec![RelativeCue {
            start_ms: 0,
            end_ms: 390,
            text: n.to_string(),
        }],
        pause_ms: 120,
        thinking_ms: 0,
    }
}
#[test]
#[ignore = "requires pinned FFmpeg/FFprobe on test machine; no voices or personal material"]
fn real_media_must_match_a_separate_review_before_export() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let bin = tool("STUDIO_TEST_FFMPEG", "/usr/bin/ffmpeg");
    let probe = tool("STUDIO_TEST_FFPROBE", "/usr/bin/ffprobe");
    let units = vec![
        make(&bin, &root, "合成字幕甲", 1),
        make(&bin, &root, "合成字幕乙", 2),
    ];
    let output = render_course(&root.join("work"), &bin, &probe, &units, |_| Ok(())).unwrap();
    let preview_points = &output.review_points["u2"];
    assert!(preview_points[0].time_ms >= 500);
    let course = &output
        .files
        .iter()
        .find(|(n, _)| n == "course.mp4")
        .unwrap()
        .1;
    assert!(
        studio_media::native_render::actual_review_jpeg(&bin, course, preview_points[0].time_ms)
            .unwrap()
            .len()
            > 500
    );
    let plan = MediaPlan {
        project_id: "synthetic".into(),
        revision: 2,
        draft_seq: 7,
        job_id: "course-test".into(),
        course_plan_sha256: "f".repeat(64),
        chapter_ids: vec![1, 2],
        scene_ids: units.iter().map(|s| s.id.clone()).collect(),
    };
    let cues = studio_media::sample_stream::timeline(
        &output.srt_content,
        &plan.scene_ids,
        &output.review_points,
        output.duration_ms,
    )
    .unwrap();
    assert_eq!(
        cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        vec!["合成字幕甲", "合成字幕乙"]
    );
    assert_eq!(cues[1].scene_id, "u2");
    assert!(cues[1].start_ms >= 500 && cues[1].end_ms <= output.duration_ms);
    let peaks = studio_media::sample_stream::peaks(&bin, course, output.duration_ms).unwrap();
    assert!((20..=720).contains(&peaks.len()) && peaks.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(peaks.iter().any(|v| *v >= 0.95));
    assert!(
        peaks.iter().any(|v| *v < 0.05),
        "the real silence between the tones should survive decoding"
    );
    let q = run_machine_qc(&QcCheckInput {
        expected_plan_sha256: plan.course_plan_sha256.clone(),
        actual_plan_sha256: plan.course_plan_sha256.clone(),
        video_decodable: true,
        black_frame_at_ms: None,
        expected_unit_ids: plan.scene_ids.clone(),
        present_wav_unit_ids: output.present_wav_unit_ids,
        srt_content: output.srt_content,
    })
    .unwrap();
    assert_eq!(q.next_state, "pending_primary_review");
    assert_eq!(q.checked_units, 2);
    let digest = media_bundle_sha256(&plan, &output.files).unwrap();
    let mr = MachineReview {
        receipt_id: "qc-2".into(),
        media_bundle_sha256: digest.clone(),
        checked_scene_ids: plan.scene_ids.clone(),
        passed: true,
        unresolved_blockers: 0,
    };
    let mut request = ExportRequest {
        bundle_name: "虚构验收".into(),
        output_parent_dir: root.join("delivery"),
        collision_policy: CollisionPolicy::NewVersion,
        confirmed_index_sha256: None,
        primary_review: PrimaryReviewAttestation {
            reviewer: "合成验收夹具".into(),
            approved: false,
            reviewed_scene_ids: plan.scene_ids.clone(),
            basis: "仅自动化边界验证，未进行人工看听".into(),
            qc_receipt_id: mr.receipt_id.clone(),
            media_bundle_sha256: digest.clone(),
            continuous_human_listening_performed: false,
            continuous_motion_watch_performed: false,
        },
        plan,
        machine_review: mr,
        source_files: output.files,
    };
    assert!(matches!(
        deliver_bundle(&request),
        Err(ExportError::PrimaryReviewRequired)
    ));
    assert!(!request.output_parent_dir.exists());
    request.primary_review.approved = true; // TEST FIXTURE, not a product or human attestation.
    assert!(matches!(
        deliver_bundle(&request),
        Err(ExportError::PrimaryReviewRequired)
    ));
    assert!(!request.output_parent_dir.exists());
    // TEST_ONLY: exercise physical copy and readback with fabricated declarations. No person signed.
    request.primary_review.reviewer = "TEST_ONLY".into();
    request.primary_review.continuous_human_listening_performed = true;
    request.primary_review.continuous_motion_watch_performed = true;
    let (out, idx) = deliver_bundle(&request).unwrap();
    for name in [
        "course.mp4",
        "course.srt",
        "chapter-1.mp4",
        "chapter-1.srt",
        "chapter-2.mp4",
        "chapter-2.srt",
        "review.json",
        "delivery-index.json",
    ] {
        assert!(out.join(name).metadata().unwrap().len() > 0, "{name}");
    }
    assert_eq!(idx.media_bundle_sha256, digest);
    let src = request
        .source_files
        .iter()
        .find(|(n, _)| n == "course.srt")
        .unwrap();
    fs::write(&src.1, "changed").unwrap();
    assert!(matches!(
        deliver_bundle(&request),
        Err(ExportError::StaleReviewDigest)
    ));
    assert_eq!(fs::read_dir(&request.output_parent_dir).unwrap().count(), 1);
}
