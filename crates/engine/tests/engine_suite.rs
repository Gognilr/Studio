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
    let dir = tempdir().unwrap();
    let receipt = dir.path().join("ok.receipt.json");
    let lock_path = dir.path().join("job.lock");
    let _lock = ProcessLock::acquire(&lock_path).unwrap();
    assert!(ProcessLock::acquire(&lock_path).is_err());

    let res = run_managed_command(
        RunnerOptions {
            command: ManagedCommand::FixtureWorker,
            executable: "python3".into(),
            args: vec![
                "-c".into(),
                format!(
                    "open(r'{}', 'w').write('ok'); print('hello-worker')",
                    receipt.display()
                ),
            ],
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
        reference_duration_ms: 5200,
        reference_audio_bytes: vec![1, 2, 3, 4],
    };

    assert!(matches!(
        reg.import_with_attestation(input.clone(), false, "operator"),
        Err(SpeakerAuthorizationError::MissingOperatorAttestation)
    ));

    let profile = reg
        .import_with_attestation(input, true, "admin-local")
        .unwrap();
    assert_eq!(profile.speaker_rev, 1);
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

#[test]
fn parse_pptx_bytes_extracts_real_slides_and_notes() {
    use studio_engine::parse_pptx_bytes;

    fn build_stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            let size = data.len() as u32;
            // Local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes()); // version
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&0u16.to_le_bytes()); // method = stored
            out.extend_from_slice(&0u16.to_le_bytes()); // time
            out.extend_from_slice(&0u16.to_le_bytes()); // date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            // Central directory header
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        // EOCD
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    let slide1 = r#"<p:sld><a:p><a:r><a:t>工厂用电安全规范</a:t></a:r></a:p><a:p><a:r><a:t>断电挂牌 &amp; 验电</a:t></a:r></a:p></p:sld>"#;
    let notes1 = r#"<p:notes><p:sp><p:nvSpPr><p:nvPr><p:ph type="dt"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>1.7.2013</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="body"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>开场强调必须双人复核断电状态。</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>1</a:t></a:r></a:p></p:txBody></p:sp></p:notes>"#;
    let slide2 = r#"<p:sld><a:p><a:r><a:t>应急处置流程图</a:t></a:r></a:p><p:timing/></p:sld>"#;

    let pptx = build_stored_zip(&[
        ("ppt/slides/slide1.xml", slide1.as_bytes()),
        ("ppt/notesSlides/notesSlide1.xml", notes1.as_bytes()),
        ("ppt/slides/slide2.xml", slide2.as_bytes()),
    ]);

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
}
