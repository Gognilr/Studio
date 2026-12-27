//! TEST_ONLY: authorized, explicit D01 alternate-reading recovery on a new saved draft.
//! Original attempt22 fixture and evidence are not modified.
use super::*;
use crate::{
    create_in_store, CredentialVault, FileRefRegistry, IpcRequest, IpcResponse, JobManager,
    LegacySpeakerInput, ProjectCreateBody, SpeakerRegistry, StudioStore, IPC_PROTOCOL_VERSION,
};
use serde_json::json;
use std::{process::Command, sync::Mutex};
fn request<T>(id: &str, seq: u32, body: T) -> IpcRequest<T> {
    IpcRequest {
        v: IPC_PROTOCOL_VERSION,
        request_id: "s02-native-fixture".into(),
        project_id: Some(id.into()),
        base_revision: Some(1),
        draft_seq: Some(seq),
        body,
    }
}
fn ok<T>(r: IpcResponse<T>) -> T {
    match r {
        IpcResponse::Ok { data, .. } => data,
        IpcResponse::Err { error, .. } => panic!("{error:?}"),
    }
}
#[tokio::test]
async fn persisted_f1_explicit_question_reading_recovery() {
    assert_eq!(
        std::env::var("STUDIO_S02_TEST_REFERENCE").as_deref(),
        Ok("windows-system-current-test-only")
    );
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let store = StudioStore::open(&data).await.unwrap().store;
    let slug = "test-f1";
    let deck_dir = project::images::allocate_deck(&data, slug).unwrap();
    let b = fs::read(repo.join(".local/evidence/S01/F1.pptx")).unwrap();
    assert_eq!(
        sha256_hex(&b),
        "4ef14edc773ad8ccc2384d6ad41746f8e9348fcdcfc84b49b211baa35382b1c1"
    );
    let deck = crate::parse_pptx_bytes("fictional.pptx", &b, &deck_dir).unwrap();
    assert_eq!(
        deck.slides.iter().map(|s| s.slide_id).collect::<Vec<_>>(),
        [256, 257, 258]
    );
    let st = Command::new("powershell.exe")
        .current_dir(&repo)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-File",
            "adapters/office/export_slides.ps1",
            "-InputPptx",
            ".local/evidence/S01/F1.pptx",
            "-OutputDir",
        ])
        .arg(deck_dir.join("slides"))
        .args(["-ExpectedSlideIds", "256,257,258"])
        .status()
        .unwrap();
    assert!(st.success(), "native Office did not export F1");
    project::images::record_native_images(&deck_dir, &deck).unwrap();
    project::index_deck(&data, slug, &deck).unwrap();
    let phrase = "请把文件放在桌面上，再打开文档，查看第一页。";
    let script=format!("$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; $s=[System.Speech.Synthesis.SpeechSynthesizer]::new();try {{ $s.SelectVoice('Microsoft Huihui Desktop');$f=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(32000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono);$s.SetOutputToWaveFile((Join-Path (Get-Location) 'system-generated.wav'),$f);$s.Speak('{phrase}') }}finally {{$s.Dispose()}}");
    assert!(Command::new("powershell.exe")
        .current_dir(temp.path())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .unwrap()
        .success());
    let mut speakers = SpeakerRegistry::default();
    let speaker_id = "s02_generated";
    let profile = speakers
        .import_with_attestation(
            LegacySpeakerInput {
                id: speaker_id.into(),
                display_name: "匿名系统发音测试".into(),
                reference_text: phrase.into(),
                reference_audio_bytes: fs::read(temp.path().join("system-generated.wav")).unwrap(),
                external_authorized_flag: false,
            },
            true,
            "S02 local system fixture only",
        )
        .unwrap();
    let jobs = JobManager::new(store.clone());
    let state = AppState {
        store,
        jobs,
        tokens: FileRefRegistry::new(),
        speakers: Mutex::new(speakers),
        credentials: Mutex::new(CredentialVault::default()),
        app_root: repo.clone(),
        data_dir: data,
    };
    let cores=deck.slides.iter().map(|s|json!({"id":format!("k{}",s.page),"page":s.page,"text":format!("虚构要点{}",s.page)})).collect::<Vec<_>>();
    let mut units=deck.slides.iter().map(|s|json!({"id":format!("u{}",s.page),"page":s.page,"chapter":if s.page<3{1}else{2},"kind":"lecture","narration":s.source_notes,"core_ids":[format!("k{}",s.page)],"seed":100,"temperature":0.7,"pause_after_ms":0,"thinking_ms":0})).collect::<Vec<_>>();
    // Append cards after all ordinary lectures, never replace a source slide.
    for (stage, text) in [
        ("question", "演练时第一步应核对什么？"),
        ("answer", "先核对记录，再操作。"),
    ] {
        let mut row = units[2].clone();
        row["id"] = json!(stage);
        row["kind"] = json!(stage);
        row["narration"] = json!(text);
        row["question_id"] = json!("f1-check");
        row["card"] =
            json!({"question":"演练时第一步应核对什么？","options":["A. 核对记录","B. 直接执行"]});
        if stage == "question" {
            row["thinking_ms"] = json!(6000);
        } else {
            row["card"]["answer"] = json!("A. 核对记录");
            row["card"]["takeaway"] = json!("先核对，再操作。");
        }
        units.push(row);
    }
    let draft:DraftCourse=serde_json::from_value(json!({"schema_version":1,"title":"S02虚构课程","audience":"测试","source_sha256":deck.snapshot.sha256,"page_count":3,"chapters":[{"id":1,"title":"第一章"},{"id":2,"title":"第二章"}],"core_items":cores,"units":units})).unwrap();
    let project = ok(create_in_store(
        &state.store,
        request(
            "",
            0,
            ProjectCreateBody {
                title: draft.title.clone(),
                source_sha256: draft.source_sha256.clone(),
                draft: draft.clone(),
            },
        ),
    )
    .await
    .unwrap());
    let workspace:project::Workspace=serde_json::from_value(json!({"source_slug":slug,"last_unit":"u1","last_step":"script","teaching_style":"practical","reviewed_ids":["u1","u2","u3","question","answer"],"annotations":[],"speaker_id":speaker_id,"speaker_rev":profile.speaker_rev})).unwrap();
    ok(project::save_workspace(
        &state.store,
        request(
            &project.id,
            1,
            workspace.bind_test_reviews(&project.id, 1, 1, &draft),
        ),
    )
    .await);
    let persisted =
        ok(project::open(&state.store, request(&project.id, 1, project::OpenBody {})).await);
    for (u, s) in persisted.draft.units.iter().zip(&deck.slides) {
        assert_eq!(u.narration, s.source_notes);
    }
    // Start a new revision sequence by the same validated save API as the
    // desktop, with a newly and explicitly checked TEST_ONLY workspace.
    // Original question card, subtitle, source, seed and all other units stay identical.
    let original = inputs(&state, &project.id, 1, 1, false, None)
        .await
        .unwrap();
    let mut corrected = persisted.draft.clone();
    let q = corrected
        .units
        .iter_mut()
        .find(|u| u.id == "question")
        .unwrap();
    assert_eq!(q.narration, "演练时第一步应核对什么？");
    assert_eq!(q.seed, 100);
    assert!(q.tts_input.is_none());
    q.tts_input = Some("演练时，第一步应当核对什么？".into());
    let mut expected = serde_json::to_value(&persisted.draft).unwrap();
    let q_json = expected["units"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|u| u["id"] == "question")
        .unwrap();
    q_json["tts_input"] = json!("演练时，第一步应当核对什么？");
    assert_eq!(serde_json::to_value(&corrected).unwrap(), expected);
    let new_seq = ok(crate::save_in_store(
        &state.store,
        request(
            &project.id,
            1,
            crate::DraftSaveBody {
                draft: corrected.clone(),
            },
        ),
    )
    .await
    .unwrap());
    assert_eq!(new_seq, 2);
    // This synthetic selection represents a new explicit script review, never
    // an imported speaker consent or an old acceptance for the failed sound.
    let workspace:project::Workspace=serde_json::from_value(json!({"source_slug":slug,"last_unit":"question","last_step":"script","teaching_style":"practical","reviewed_ids":["u1","u2","u3","question","answer"],"annotations":[],"speaker_id":speaker_id,"speaker_rev":profile.speaker_rev})).unwrap();
    ok(project::save_workspace(
        &state.store,
        request(
            &project.id,
            2,
            workspace.bind_test_reviews(&project.id, 1, 2, &corrected),
        ),
    )
    .await);
    assert!(inputs(&state, &project.id, 1, 1, false, None)
        .await
        .is_err());
    let saved =
        ok(project::open(&state.store, request(&project.id, 2, project::OpenBody {})).await);
    assert_eq!(serde_json::to_value(&saved.draft).unwrap(), expected);
    let current = inputs(&state, &project.id, 1, 2, false, None)
        .await
        .unwrap();
    assert_ne!(current.snapshot_sha, original.snapshot_sha);
    assert_ne!(current.plan_sha, original.plan_sha);
    println!("TEST_ONLY saved explicit alternate reading, source unchanged, rev1 seq1 -> seq2; old plan {}, new plan {}", original.plan_sha, current.plan_sha);
    let only_question = BTreeSet::from(["question".to_owned()]);
    assert!(
        inputs(&state, &project.id, 1, 2, false, Some(&only_question))
            .await
            .is_err()
    );
    let pair_ids = BTreeSet::from(["question".to_owned(), "answer".to_owned()]);
    let pair_dir = temp.path().join("corrected-pair");
    fs::create_dir(&pair_dir).unwrap();
    // First verify the paired question and answer in the ordinary native
    // representative preparation. Any hard speech failure halts this run.
    let pair = prepare_selected(
        &state,
        &repo,
        (&project.id, 1, 2),
        &pair_dir,
        Some(&pair_ids),
        |_, _| Ok(()),
    )
    .await
    .unwrap();
    assert_eq!(
        pair.scenes
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["question", "answer"]
    );
    assert_eq!(pair.scenes[0].narration, "演练时第一步应核对什么？");
    assert_eq!(pair.scenes[0].thinking_ms, 6000);
    let mut pair_hashes = BTreeMap::new();
    for scene in &pair.scenes {
        let cue_text = scene
            .cues
            .iter()
            .map(|c| c.text.replace('\n', ""))
            .collect::<String>();
        assert_eq!(cue_text, scene.narration);
        let sha = sha256_hex(&fs::read(&scene.wav).unwrap());
        println!(
            "TEST_ONLY paired native formal audio {} SHA {} original caption {:?}",
            scene.id, sha, cue_text
        );
        pair_hashes.insert(scene.id.clone(), sha);
    }
    if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
        let out = PathBuf::from(v);
        fs::create_dir_all(&out).unwrap();
        for scene in &pair.scenes {
            fs::copy(&scene.wav, out.join(format!("corrected-{}.wav", scene.id))).unwrap();
            fs::write(
                out.join(format!("corrected-{}-cues.json", scene.id)),
                serde_json::to_vec_pretty(&scene.cues).unwrap(),
            )
            .unwrap();
        }
    }
    // The original failed full run remains separate: this is new active consent
    // and seq2. Freshly reproduce/review the eligible first-page doubt, not an old decision.
    let blocked = temp.path().join("full-blocked");
    fs::create_dir(&blocked).unwrap();
    let attempt = prepare_selected(
        &state,
        &repo,
        (&project.id, 1, 2),
        &blocked,
        None,
        |_, _| Ok(()),
    )
    .await;
    let err = match attempt {
        Err(e) => e,
        Ok(_) => panic!("expected exact known production doubt before review"),
    };
    assert!(err.contains("正式疑音待复听"), "{err}");
    let queued = crate::speech_review::list(&state, &repo, &project.id, 1, 2)
        .await
        .unwrap();
    assert_eq!(queued.len(), 1);
    let item = &queued[0];
    assert_eq!(
        (&item.unit_id[..], item.page, &item.segment_id[..]),
        ("u1", 1, "u0002")
    );
    assert_eq!(item.decision, "pending");
    assert!(item.recognized.contains("第一夜"));
    let p = crate::speech_review::play(
        &state,
        &repo,
        &project.id,
        1,
        2,
        &item.unit_id,
        &item.review_id,
        &item.segment_id,
    )
    .await
    .unwrap();
    assert_eq!(studio_domain::sha256_hex(&p.wav), item.wav_sha);
    println!("TEST_ONLY exact formal failed WAV {} bytes {}, original {:?}, recorded {:?}, SRT {}, receipt {}",p.wav.len(),item.wav_sha,item.source,item.recognized,item.srt_sha,item.machine_receipt_sha);
    if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
        let out = PathBuf::from(v);
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("formal-u1-u0002.wav"), &p.wav).unwrap();
        fs::write(
            out.join("formal-u1-u0002-review.json"),
            serde_json::to_vec_pretty(item).unwrap(),
        )
        .unwrap();
    }
    let i = inputs(&state, &project.id, 1, 2, false, None)
        .await
        .unwrap();
    let u = i.draft.units.iter().find(|u| u.id == item.unit_id).unwrap();
    let (binding, voice) = speech_binding(
        &state,
        &project.id,
        1,
        2,
        &i.draft.source_sha256,
        &i.snapshot_sha,
        &i.plan_sha,
        u,
        &i.speaker_id,
        i.speaker_rev,
    )
    .unwrap();
    use studio_engine::voice::voice_review;
    assert!(voice_review::decide_test(
        &state.data_dir,
        &binding,
        &voice,
        &item.segment_id,
        "stale",
        true,
        true
    )
    .is_err());
    assert!(voice_review::decide_test(
        &state.data_dir,
        &binding,
        &voice,
        &item.segment_id,
        &p.ticket,
        true,
        false
    )
    .is_err());
    let mut stale = binding.clone();
    stale.draft_seq += 1;
    assert!(voice_review::playback(&state.data_dir, &stale, &voice, &item.segment_id).is_err());
    // Test-only delay satisfies the same server-side minimum playback time.
    tokio::time::sleep(std::time::Duration::from_millis(
        (item.seconds * 1000.0).ceil() as u64 + 100,
    ))
    .await;
    voice_review::decide_test(
        &state.data_dir,
        &binding,
        &voice,
        &item.segment_id,
        &p.ticket,
        true,
        true,
    )
    .unwrap();
    let after = crate::speech_review::list(&state, &repo, &project.id, 1, 2)
        .await
        .unwrap();
    assert_eq!(after[0].decision, "accepted");
    assert!(after[0]
        .reviewer
        .as_deref()
        .unwrap()
        .starts_with("TEST_ONLY"));
    if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
        fs::write(
            PathBuf::from(v).join("formal-u1-u0002-TEST_ONLY-decision.json"),
            serde_json::to_vec_pretty(&after).unwrap(),
        )
        .unwrap();
    }
    assert!(voice_review::playback(&state.data_dir, &binding, &voice, &item.segment_id).is_err());
    let label = "corrected-full";
    let job = temp.path().join("full-resumed");
    fs::create_dir(&job).unwrap();
    let prep = prepare_selected(
        &state,
        &repo,
        (&project.id, 1, 2),
        &job,
        None,
        |_, _| Ok(()),
    )
    .await
    .unwrap();
    assert_eq!(prep.scenes.len(), 5);
    for scene in &prep.scenes {
        if let Some(prior) = pair_hashes.get(&scene.id) {
            assert_eq!(&sha256_hex(&fs::read(&scene.wav).unwrap()), prior);
            println!(
                "TEST_ONLY reused verified paired formal audio {} {}",
                scene.id, prior
            );
        }
    }
    assert!(job.join("native-inputs/speech-review-0000.dpapi").is_file());
    {
        let product = studio_media::native_render::render_course_with_project_cache(
            &temp.path().join(format!("render-{label}")),
            &temp.path().join("shared-unit-assets"),
            &prep.ffmpeg,
            &prep.ffprobe,
            &prep.scenes,
            |_| Ok(()),
        )
        .unwrap();
        for scene in &prep.scenes {
            for line in scene.narration.lines() {
                assert!(product.srt_content.contains(line))
            }
        }
        println!(
            "persisted project {label}: {} scenes, {} ms, {} files; version 1/2 source {}",
            prep.scenes.len(),
            product.duration_ms,
            product.files.len(),
            prep.plan_sha
        );
        if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
            let out = PathBuf::from(v).join(format!("native-{label}"));
            fs::create_dir(&out).unwrap();
            for (name, file) in product.files {
                fs::copy(file, out.join(Path::new(&name).file_name().unwrap())).unwrap();
            }
        }
    }
    state.store.pool().close().await;
}
