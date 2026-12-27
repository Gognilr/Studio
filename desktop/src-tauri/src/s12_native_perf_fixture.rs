//! S12 only. The original S02 recovery fixture and forced-doubt assertion remain unchanged.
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
#[ignore = "explicit authorized performance fixture, synthetic speech only"]
async fn s12_native_formal_f1_measurement() {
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
    // No acceptance simulation here. This fixture measures a normal, unchanged course.
    // It does not require an ASR mistake to occur and may never approve a doubt.
    let reference_sha = sha256_hex(&fs::read(temp.path().join("system-generated.wav")).unwrap());
    println!("S12_REF_SHA={reference_sha}");
    for mode in ["cold", "warm"] {
        println!("S12_BEGIN={mode}");
        let job = temp.path().join(format!("perf-{mode}"));
        fs::create_dir(&job).unwrap();
        let t = std::time::Instant::now();
        let prep = prepare_selected(
            &state,
            &repo,
            (&project.id, 1, 2),
            &job,
            None,
            |_, _| Ok(()),
        )
        .await;
        let prep = match prep {
            Ok(v) => v,
            Err(err) => {
                let class = if err.contains("正式语音待复听") || err.contains("复听") {
                    "human_review_required"
                } else {
                    "formal_prepare_refused"
                };
                eprintln!(
                    "S12_STOP={class} mode={mode} elapsed_ms={}",
                    t.elapsed().as_millis()
                );
                if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
                    let q = crate::speech_review::list(&state, &repo, &project.id, 1, 2)
                        .await
                        .ok()
                        .map(|rows| rows.len());
                    fs::write(
                        PathBuf::from(&v).join(format!("{mode}-synthetic-failure.txt")),
                        err.as_bytes(),
                    )
                    .unwrap();
                    fs::write(PathBuf::from(v).join(format!("{mode}-stop.json")),serde_json::to_vec(&json!({"class":class,"pending":q,"elapsed_ms":t.elapsed().as_millis(),"human_accepted":false})).unwrap()).unwrap();
                }
                panic!("S12 formal production halted, {class}; no product");
            }
        };
        let synth_ms = t.elapsed().as_millis();
        assert_eq!(prep.scenes.len(), 5);
        let watch = std::time::Instant::now();
        let product = studio_media::native_render::render_course_with_project_cache(
            &temp.path().join(format!("render-{mode}")),
            &temp.path().join("shared-unit-assets"),
            &prep.ffmpeg,
            &prep.ffprobe,
            &prep.scenes,
            |_| Ok(()),
        )
        .unwrap();
        assert!(product.duration_ms > 0);
        let mut wave_hashes = vec![];
        let mut audio_ms = 0;
        for s in &prep.scenes {
            let b = fs::read(&s.wav).unwrap();
            let pcm = studio_media::audio_export::decode_pcm16(&b).unwrap();
            audio_ms += (pcm.frames * 1000) / u64::from(pcm.rate);
            wave_hashes.push(sha256_hex(&b));
            for line in s.narration.lines() {
                assert!(product.srt_content.contains(line))
            }
        }
        let mux_ms = watch.elapsed().as_millis();
        let mut decoded = 0;
        let mut files = vec![];
        for (name, file) in &product.files {
            if name.ends_with(".mp4") {
                let st = Command::new(&prep.ffmpeg)
                    .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                    .arg(file)
                    .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"])
                    .status()
                    .unwrap();
                assert!(st.success(), "real A/V decode failed");
                decoded += 1;
            }
            files.push((name, sha256_hex(&fs::read(file).unwrap())));
        }
        assert_eq!(decoded, 3);
        let evidence = json!({"mode":mode,"prepare_ms":synth_ms,"render_ms":mux_ms,"with_full_decode_ms":t.elapsed().as_millis(),"scene_count":5,"decoded_mp4":decoded,"media_ms":product.duration_ms,"audio_ms":audio_ms,"formally_prepared_wavs":wave_hashes,"file_hashes":files,"human_signoff":false,"reference_sha256":reference_sha});
        println!(
            "S12_PHASE {} {} {} {}",
            mode, synth_ms, mux_ms, product.duration_ms
        );
        if let Some(v) = std::env::var_os("STUDIO_S02_EVIDENCE") {
            let out = PathBuf::from(v);
            fs::write(
                out.join(format!("{mode}-summary.json")),
                serde_json::to_vec_pretty(&evidence).unwrap(),
            )
            .unwrap();
            if mode == "cold" {
                let media = out.join("cold-media");
                fs::create_dir(&media).unwrap();
                for (n, f) in product.files {
                    fs::copy(f, media.join(n)).unwrap();
                }
            }
        }
    }
    state.store.pool().close().await;
}
