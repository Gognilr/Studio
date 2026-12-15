use std::fs;
use studio_engine::{
    inspect_png_fallback, run_managed_command, snapshot_pptx, CacheKeyInput, DeckError,
    HierarchicalCache, LegacySpeakerInput, ManagedCommand, ProcessLock, RegistryError,
    RunnerOptions, RuntimeRegistry, SlideAspect, SlideFallbackItem, SpeakerAuthorizationError,
    SpeakerRegistry,
};
use tempfile::tempdir;

#[test]
fn registry_rejects_untrusted_course_executable_and_verifies_real_manifest() {
    let dir = tempdir().unwrap();
    let script_path = dir.path().join("bin").join("worker.py");
    fs::create_dir_all(script_path.parent().unwrap()).unwrap();
    let body = b"print('ok')\n";
    fs::write(&script_path, body).unwrap();

    let sha = studio_engine::registry::sha256_hex(body);
    let manifest_path = dir.path().join("manifest.json");
    let manifest = serde_json::json!({
        "version": "1.0",
        "root": ".",
        "files": [
            { "path": "bin/worker.py", "sha256": sha, "bytes": body.len(), "kind": "script" }
        ]
    });
    fs::write(&manifest_path, manifest.to_string()).unwrap();

    let reg = RuntimeRegistry::from_manifest_file(dir.path(), &manifest_path).unwrap();
    assert!(reg.verify_entry("bin/worker.py").is_ok());

    // Reject path traversal & absolute paths coming from untrusted course JSON
    assert!(matches!(
        reg.resolve_trusted_path("C:\\evil\\cmd.exe"),
        Err(RegistryError::UntrustedExecutable(_))
    ));
    assert!(matches!(
        reg.resolve_trusted_path("../escape.py"),
        Err(RegistryError::UntrustedExecutable(_))
    ));
}

#[tokio::test]
async fn managed_runner_executes_fixture_worker_and_enforces_receipt_and_lock() {
    // Relaunch this test binary as the isolated worker. No reliance on a PATH
    // interpreter (python3 is a Microsoft Store alias on many Windows machines).
    const NAME: &str = "managed_runner_executes_fixture_worker_and_enforces_receipt_and_lock";
    if std::env::args()
        .skip(1)
        .eq(["--exact", NAME, "--nocapture"])
        && fs::read_to_string("worker.request").is_ok_and(|value| value == NAME)
    {
        use std::io::Write;
        fs::File::create_new("ok.receipt.json")
            .unwrap()
            .write_all(b"ok")
            .unwrap();
        println!("hello-worker");
        return;
    }
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("worker.request"), NAME).unwrap();
    let receipt = dir.path().join("ok.receipt.json");
    let lock_path = dir.path().join("job.lock");
    let _lock = ProcessLock::acquire(&lock_path).unwrap();
    assert!(ProcessLock::acquire(&lock_path).is_err());

    let res = run_managed_command(
        RunnerOptions {
            command: ManagedCommand::FixtureWorker,
            executable: std::env::current_exe().unwrap(),
            args: vec!["--exact".into(), NAME.into(), "--nocapture".into()],
            cwd: dir.path().to_path_buf(),
            timeout_ms: 5000,
            max_log_bytes: 4096,
            expected_receipt: Some(receipt.clone()),
        },
        None,
    )
    .await
    .unwrap();

    assert_eq!(res.exit_code, 0);
    assert!(res.receipt_verified);
    assert!(res.stdout.contains("hello-worker"));
}

#[test]
fn pptx_snapshot_rejects_macro_and_corrupt_and_inspects_png_fallback() {
    let dir = tempdir().unwrap();
    let bad_ext = dir.path().join("deck.pptm");
    fs::write(&bad_ext, b"PK\x03\x04dummy").unwrap();
    assert!(matches!(
        snapshot_pptx(&bad_ext, dir.path().join("snap1")),
        Err(DeckError::UnsupportedExtension(_))
    ));

    let macro_pptx = dir.path().join("macro.pptx");
    fs::write(&macro_pptx, b"PK\x03\x04...ppt/vbaProject.bin...").unwrap();
    assert!(matches!(
        snapshot_pptx(&macro_pptx, dir.path().join("snap2")),
        Err(DeckError::MacroRejected)
    ));

    let good_pptx = dir.path().join("clean.pptx");
    fs::write(&good_pptx, b"PK\x03\x04valid-pptx-payload").unwrap();
    let snap = snapshot_pptx(&good_pptx, dir.path().join("snap3")).unwrap();
    assert!(snap.snapshot_path.exists());
    assert_eq!(snap.bytes, 22);

    let report = inspect_png_fallback(
        3,
        SlideAspect::Ratio16x9,
        &[
            SlideFallbackItem {
                page: 1,
                file_name: "p1.png".into(),
                width: 1920,
                height: 1080,
            },
            SlideFallbackItem {
                page: 2,
                file_name: "p2.png".into(),
                width: 800,
                height: 600,
            },
        ],
    );
    assert_eq!(report.missing_pages, vec![3]);
    assert_eq!(report.low_res_pages, vec![2]);
    assert_eq!(report.aspect_mismatch_pages, vec![2]);
}

#[test]
fn speaker_registry_ignores_external_bool_and_blocks_revoked_jobs() {
    let mut reg = SpeakerRegistry::default();
    let input = LegacySpeakerInput {
        id: "spk-1".into(),
        display_name: "林老师".into(),
        external_authorized_flag: true, // MUST be ignored without operator attestation
        reference_text: "欢迎参加工业现场安全巡检课程。".into(),
        reference_audio_bytes: studio_media::audio_export::mono_wave(
            8000,
            &[0, 10, 0, 246].repeat(20800),
        )
        .unwrap(),
    };

    assert!(matches!(
        reg.import_with_attestation(input.clone(), false, "operator"),
        Err(SpeakerAuthorizationError::MissingOperatorAttestation)
    ));

    let mut malformed = input.clone();
    malformed.reference_audio_bytes = vec![1, 2, 3, 4];
    assert!(matches!(
        reg.import_with_attestation(malformed, true, "admin-local"),
        Err(SpeakerAuthorizationError::InvalidReferenceAudio)
    ));
    let profile = reg
        .import_with_attestation(input, true, "admin-local")
        .unwrap();
    assert_eq!(profile.speaker_rev, 1);
    assert_eq!(profile.reference_duration_ms, 5200);
    assert!(reg.verify_active_for_job("spk-1", 1).is_ok());

    let new_rev = reg.revoke("spk-1").unwrap();
    assert_eq!(new_rev, 2);
    assert!(matches!(
        reg.verify_active_for_job("spk-1", 1),
        Err(SpeakerAuthorizationError::Revoked(_, 2))
    ));

    // Cache key changes when speaker_rev changes
    let k1 = HierarchicalCache::compute_key(&CacheKeyInput {
        unit_id: "u-1".into(),
        tts_text: "hello".into(),
        speaker_id: "spk-1".into(),
        speaker_rev: 1,
        bert_sha: "b".into(),
        hubert_sha: "h".into(),
        asr_sha: "a".into(),
        font_manifest_sha: "f".into(),
        script_manifest_sha: "s".into(),
        params_json: "{}".into(),
    });
    let k2 = HierarchicalCache::compute_key(&CacheKeyInput {
        unit_id: "u-1".into(),
        tts_text: "hello".into(),
        speaker_id: "spk-1".into(),
        speaker_rev: 2,
        bert_sha: "b".into(),
        hubert_sha: "h".into(),
        asr_sha: "a".into(),
        font_manifest_sha: "f".into(),
        script_manifest_sha: "s".into(),
        params_json: "{}".into(),
    });
    assert_ne!(k1, k2);
}

#[path = "support/pptx.rs"]
mod pptx;

#[test]
fn parse_pptx_bytes_extracts_real_slides_and_notes() {
    use pptx::build_zip;
    use studio_engine::parse_pptx_bytes;

    let slide1 = r#"<p:sld><a:p><a:r><a:t>工厂用电安全规范</a:t></a:r></a:p><a:p><a:r><a:t>断电挂牌 &amp; 验电</a:t></a:r></a:p></p:sld>"#;
    let notes1 = r#"<p:notes><p:sp><p:nvSpPr><p:nvPr><p:ph type="dt"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>1.7.2013</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>开场强调必须双人复核断电状态。</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>1</a:t></a:r></a:p></p:txBody></p:sp></p:notes>"#;
    let slide2 = r#"<p:sld><a:p><a:r><a:t>应急处置流程图</a:t></a:r></a:p><p:timing/></p:sld>"#;

    let presentation = r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="256" r:id="rId3"/><p:sldId id="309" r:id="rId5"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="/ppt/slides/slide2.xml"/><Relationship Target="slides/slide1.xml" Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide"/></Relationships>"#;
    let notes_rel = r#"<Relationships><Relationship Id='n1' Target='../notesSlides/notesSlide14.xml' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide'/></Relationships>"#;
    let mut files = vec![
        ("ppt/presentation.xml", presentation.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", rels.as_bytes()),
        ("ppt/slides/slide1.xml", slide1.as_bytes()),
        ("ppt/slides/_rels/slide1.xml.rels", notes_rel.as_bytes()),
        ("ppt/notesSlides/notesSlide14.xml", notes1.as_bytes()),
        // Orphan notes and slides must not be attributed to a live page by suffix.
        ("ppt/notesSlides/notesSlide2.xml", notes1.as_bytes()),
        ("ppt/slides/slide3.xml", slide1.as_bytes()),
        ("ppt/slides/slide2.xml", slide2.as_bytes()),
    ];
    let pptx = build_zip(&files);

    let dir = tempfile::tempdir().unwrap();
    let parsed = parse_pptx_bytes("工厂用电培训.pptx", &pptx, dir.path()).unwrap();
    assert_eq!(parsed.page_count, 2);
    assert_eq!(parsed.slides[0].title, "工厂用电安全规范");
    assert_eq!(parsed.slides[0].body_text, "断电挂牌 & 验电");
    assert_eq!(
        parsed.slides[0].source_notes,
        "开场强调必须双人复核断电状态。"
    );
    assert_eq!(parsed.slides[1].title, "应急处置流程图");
    assert!(parsed.slides[1].has_staticized_animation);
    assert_eq!(parsed.slide_size, Some([12192000, 6858000]));
    assert!(parsed
        .slides
        .iter()
        .all(|s| s.missing_image && s.image_data_url.is_none()));

    let reordered = presentation
        .replace("r:id", "office:id")
        .replace("xmlns:r", "xmlns:office")
        .replace("256", "310")
        .replace("rId3", "tmp")
        .replace("rId5", "rId3")
        .replace("tmp", "rId5");
    files[0].1 = reordered.as_bytes();
    let swapped =
        parse_pptx_bytes("副本.pptx", &build_zip(&files), dir.path().join("copy")).unwrap();
    assert_eq!(swapped.page_count, 2);
    assert_eq!(swapped.slides[0].slide_id, 310);
    assert_eq!(swapped.slides[0].title, "应急处置流程图");
    assert_eq!(swapped.slides[0].source_notes, "");
    assert_eq!(swapped.slides[1].page, 2);
    assert_eq!(
        swapped.slides[1].source_notes,
        "开场强调必须双人复核断电状态。"
    );
    assert_eq!(swapped.slides[1].title, "工厂用电安全规范");
    for bad in [
        presentation.replace("rId5", "dangling"),
        presentation.replace("rId5", "rId3"),
        presentation.replace("309", "256"),
        presentation.replace("</p:sldIdLst>", ""),
    ] {
        let mut invalid = files.clone();
        invalid[0].1 = bad.as_bytes();
        assert!(
            parse_pptx_bytes("bad.pptx", &build_zip(&invalid), dir.path().join("bad")).is_err()
        );
    }
    assert!(!dir.path().join("bad/source.pptx").exists());
    assert!(parse_pptx_bytes("bad.pptx", &build_zip(&files[2..]), dir.path()).is_err());
    for bad in [
        rels.replace("slides/slide1.xml", "../outside.xml"),
        rels.replace("slides/slide1.xml", "slides/missing.xml"),
        rels.replace("Id=\"rId5\"", "Id=\"rId3\""),
        rels.replace("/relationships/slide", "/relationships/slideLayout"),
    ] {
        let mut invalid = files.clone();
        invalid[1].1 = bad.as_bytes();
        assert!(parse_pptx_bytes("bad.pptx", &build_zip(&invalid), dir.path()).is_err());
    }
    let mut corrupt = pptx.clone();
    let pos = corrupt.windows(7).position(|b| b == b"<p:sld>").unwrap();
    corrupt[pos + 3] ^= 1;
    assert!(matches!(
        parse_pptx_bytes("bad.pptx", &corrupt, dir.path()),
        Err(DeckError::InvalidArchiveHeader)
    ));
    let external = notes_rel.replace("Target=", "TargetMode='External' Target=");
    files[3].1 = external.as_bytes();
    assert!(matches!(
        parse_pptx_bytes("bad.pptx", &build_zip(&files), dir.path()),
        Err(DeckError::ExternalMediaRejected)
    ));
    assert_eq!(std::fs::read(parsed.snapshot.snapshot_path).unwrap(), pptx);
}
