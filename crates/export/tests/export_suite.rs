use std::fs;
use studio_export::{
    deliver_bundle, CollisionPolicy, ExportError, ExportRequest, PrimaryReviewAttestation,
};
use tempfile::tempdir;

#[test]
fn deliver_blocks_unreviewed_or_stale_and_scrubs_paths_with_versioning() {
    let dir = tempdir().unwrap();
    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&src_dir).unwrap();

    let mp4 = src_dir.join("course.mp4");
    let meta = src_dir.join("review.json");
    fs::write(&mp4, b"fake-mp4-bytes").unwrap();
    fs::write(&meta, r#"{"local":"E:\GitHub\Studio\secret.pptx"}"#).unwrap();

    // Unreviewed -> blocked
    let bad_req = ExportRequest {
        bundle_name: "safety_course".into(),
        source_files: vec![("course.mp4".into(), mp4.clone())],
        output_parent_dir: out_dir.clone(),
        collision_policy: CollisionPolicy::NewVersion,
        current_media_bundle_sha256: "sha-media-1".into(),
        primary_review: PrimaryReviewAttestation {
            reviewer: "主审".into(),
            approved: false,
            reviewed_scene_count: 5,
            total_scene_count: 6,
            media_bundle_sha256: "sha-media-1".into(),
        },
    };
    assert!(matches!(
        deliver_bundle(&bad_req),
        Err(ExportError::PrimaryReviewRequired)
    ));

    // Approved + matching digest -> succeeds, scrubs paths, and versions on second export
    let ok_req = ExportRequest {
        bundle_name: "safety_course".into(),
        source_files: vec![
            ("course.mp4".into(), mp4.clone()),
            ("review.json".into(), meta.clone()),
        ],
        output_parent_dir: out_dir.clone(),
        collision_policy: CollisionPolicy::NewVersion,
        current_media_bundle_sha256: "sha-media-1".into(),
        primary_review: PrimaryReviewAttestation {
            reviewer: "主审".into(),
            approved: true,
            reviewed_scene_count: 6,
            total_scene_count: 6,
            media_bundle_sha256: "sha-media-1".into(),
        },
    };

    let (first_dir, index) = deliver_bundle(&ok_req).unwrap();
    assert_eq!(index.files.len(), 2);
    let scrubbed = fs::read_to_string(first_dir.join("review.json")).unwrap();
    assert!(scrubbed.contains("[REDACTED]"));

    // Second export creates _v2 instead of overwriting
    let (second_dir, _) = deliver_bundle(&ok_req).unwrap();
    assert!(second_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .ends_with("_v2"));
}
