use std::fs;
use std::path::Path;
use studio_export::{
    deliver_bundle, existing_index_sha256, media_bundle_sha256, CollisionPolicy, ExportError,
    ExportRequest, MachineReview, MediaPlan, PrimaryReviewAttestation,
};
use tempfile::tempdir;

fn fixture(root: &Path) -> ExportRequest {
    let source = root.join("source");
    fs::create_dir_all(&source).unwrap();
    let mut source_files = Vec::new();
    for name in ["course.mp4", "course.srt", "chapter-1.mp4", "chapter-1.srt"] {
        let path = source.join(name);
        if name.ends_with(".srt") {
            fs::write(&path, "1\n00:00:00,000 --> 00:00:00,500\n合成测试\n\n").unwrap();
        } else {
            fs::write(&path, format!("synthetic bytes: {name}")).unwrap();
        }
        source_files.push((name.to_owned(), path));
    }
    let plan = MediaPlan {
        project_id: "test-course".into(),
        revision: 1,
        draft_seq: 3,
        job_id: "job-1".into(),
        course_plan_sha256: "f".repeat(64),
        chapter_ids: vec![1],
        scene_ids: vec!["a".into(), "b".into()],
    };
    let digest = media_bundle_sha256(&plan, &source_files).unwrap();
    let machine_review = MachineReview {
        receipt_id: "qc-1".into(),
        media_bundle_sha256: digest.clone(),
        checked_scene_ids: plan.scene_ids.clone(),
        passed: true,
        unresolved_blockers: 0,
    };
    let primary_review = PrimaryReviewAttestation {
        reviewer: "TEST_ONLY".into(),
        approved: true,
        reviewed_scene_ids: plan.scene_ids.clone(),
        basis: r"本机测试依据 C:\Users\Example\private".into(),
        media_bundle_sha256: digest,
        qc_receipt_id: "qc-1".into(),
        continuous_human_listening_performed: true, // TEST_ONLY declaration, never an actual human approval
        continuous_motion_watch_performed: true,
    };
    ExportRequest {
        bundle_name: "课程".into(),
        output_parent_dir: root.join("out"),
        collision_policy: CollisionPolicy::NewVersion,
        confirmed_index_sha256: None,
        plan,
        source_files,
        machine_review,
        primary_review,
    }
}

#[test]
fn empty_or_incomplete_and_duplicate_sets_are_not_deliveries() {
    let dir = tempdir().unwrap();
    let good = fixture(dir.path());
    for change in 0..14 {
        let mut req = good.clone();
        match change {
            0 => req.source_files.clear(),
            1 => req.plan.scene_ids.clear(),
            2 => req.primary_review.reviewed_scene_ids.clear(),
            3 => req.primary_review.reviewed_scene_ids[1] = "a".into(),
            4 => req.source_files[1].0 = "course.mp4".into(),
            5 => req.source_files[1].0 = "COURSE.MP4".into(),
            6 => req.source_files[1].0 = "delivery-index.json".into(),
            7 => req.source_files[1].0 = "profile.json".into(),
            8 => req.source_files[1].0 = "../a.mp4".into(),
            9 => req.source_files[1].1 = req.source_files[0].1.clone(),
            10 => req.plan.chapter_ids.clear(),
            11 => {
                req.source_files.pop();
            }
            12 => req.plan.chapter_ids.push(1),
            _ => req.machine_review.checked_scene_ids.push("b".into()),
        }
        assert!(deliver_bundle(&req).is_err(), "failed case {change}");
    }
    for name in [
        "",
        ".",
        "..",
        "NUL.zip",
        "com1",
        "COM²",
        r"C:\other",
        "sub/dir",
        "name:stream",
        "file.",
    ] {
        let mut req = good.clone();
        req.bundle_name = name.into();
        assert!(matches!(deliver_bundle(&req), Err(ExportError::UnsafePath)));
    }
    fs::write(&good.source_files[0].1, []).unwrap();
    assert!(deliver_bundle(&good).is_err());
    assert!(!good.output_parent_dir.exists());
}

#[test]
fn each_omitted_declaration_wrong_order_or_unacceptable_name_rejects_without_writing() {
    let dir = tempdir().unwrap();
    let good = fixture(dir.path());
    for n in 0..8 {
        let mut req = good.clone();
        match n {
            0 => req.primary_review.continuous_human_listening_performed = false,
            1 => req.primary_review.continuous_motion_watch_performed = false,
            2 => {
                req.primary_review.continuous_human_listening_performed = false;
                req.primary_review.continuous_motion_watch_performed = false;
            }
            3 => req.primary_review.reviewed_scene_ids.reverse(),
            4 => req.machine_review.checked_scene_ids.reverse(),
            5 => req.primary_review.reviewer = "字".repeat(65),
            6 => req.primary_review.reviewer = "测试\n".into(),
            _ => req.primary_review.reviewer = "   ".into(),
        }
        assert!(deliver_bundle(&req).is_err(), "case {n}");
        assert!(!req.output_parent_dir.exists(), "case {n} wrote files");
    }
}

#[test]
fn old_approval_cannot_survive_a_change_or_recheck() {
    let dir = tempdir().unwrap();
    let good = fixture(dir.path());
    for change in 0..11 {
        let mut req = good.clone();
        match change {
            0 => req.primary_review.approved = false,
            1 => req.primary_review.reviewer.clear(),
            2 => req.primary_review.basis.clear(),
            3 => req.machine_review.unresolved_blockers = 1,
            4 => req.machine_review.passed = false,
            5 => req.machine_review.receipt_id = "qc-2".into(),
            6 => req.plan.revision += 1,
            7 => req.plan.draft_seq += 1,
            8 => req.plan.project_id = "other".into(),
            9 => req.plan.course_plan_sha256 = "b".repeat(64),
            _ => req.plan.job_id = "job-2".into(),
        }
        assert!(deliver_bundle(&req).is_err(), "failed case {change}");
    }
    for (_, file) in &good.source_files {
        let old = fs::read(file).unwrap();
        fs::write(file, b"changed").unwrap();
        assert!(matches!(
            deliver_bundle(&good),
            Err(ExportError::StaleReviewDigest)
        ));
        fs::write(file, old).unwrap();
    }
    assert!(!good.output_parent_dir.exists());
}

#[test]
fn versioned_output_uses_real_bytes_and_whitelisted_summary() {
    let dir = tempdir().unwrap();
    let mut req = fixture(dir.path());
    req.primary_review.reviewer = r"C:\Users\Example\private".into();
    let (first, index) = deliver_bundle(&req).unwrap();
    assert_eq!(index.files.len(), 5);
    for (name, source) in &req.source_files {
        let entry = index
            .files
            .iter()
            .find(|f| &f.relative_path == name)
            .unwrap();
        let dest = first.join(name);
        assert_eq!(fs::read(&dest).unwrap(), fs::read(source).unwrap());
        assert_eq!(entry.bytes, dest.metadata().unwrap().len());
    }
    for file in ["review.json", "delivery-index.json"] {
        let text = fs::read_to_string(first.join(file)).unwrap();
        assert!(
            text.contains("[REDACTED]") && !text.contains("Example") && !text.contains("private")
        );
    }
    req.source_files.reverse();
    let (second, second_index) = deliver_bundle(&req).unwrap();
    assert!(second.ends_with("课程_v2"));
    assert_eq!(second_index.bundle_name, "课程_v2");
    assert_eq!(index.media_bundle_sha256, second_index.media_bundle_sha256);
    assert!(existing_index_sha256(&first).is_ok() && existing_index_sha256(&second).is_ok());
}

#[test]
fn overwrite_requires_current_confirmation_and_refuses_changed_or_unrelated_files() {
    let dir = tempdir().unwrap();
    let mut req = fixture(dir.path());
    let (first, _) = deliver_bundle(&req).unwrap();
    let old = existing_index_sha256(&first).unwrap();
    req.collision_policy = CollisionPolicy::Overwrite;
    assert!(deliver_bundle(&req).is_err());
    req.confirmed_index_sha256 = Some("a".repeat(64));
    assert!(deliver_bundle(&req).is_err());
    assert_eq!(existing_index_sha256(&first).unwrap(), old);
    req.confirmed_index_sha256 = Some(old.clone());
    req.primary_review.reviewer = "二审".to_owned();
    let (next, _) = deliver_bundle(&req).unwrap();
    assert_eq!(first, next);
    let updated = existing_index_sha256(&first).unwrap();
    assert_ne!(updated, old);
    assert!(deliver_bundle(&req).is_err()); // stale confirmation
    req.confirmed_index_sha256 = Some(updated);
    fs::write(first.join("user-note.txt"), "keep me").unwrap();
    assert!(deliver_bundle(&req).is_err());
    assert_eq!(
        fs::read_to_string(first.join("user-note.txt")).unwrap(),
        "keep me"
    );
    assert_eq!(fs::read_dir(&req.output_parent_dir).unwrap().count(), 1);
}

#[test]
fn collision_policy_wire_values_are_snake_case() {
    for (s, p) in [
        ("new_version", CollisionPolicy::NewVersion),
        ("overwrite", CollisionPolicy::Overwrite),
    ] {
        assert_eq!(
            serde_json::from_value::<CollisionPolicy>(s.into()).unwrap(),
            p
        );
    }
    assert!(serde_json::from_value::<CollisionPolicy>("Overwrite".into()).is_err());
}
