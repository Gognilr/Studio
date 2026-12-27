//! Full native input preparation from a freshly persisted fictional project only.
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
        request_id: "s07-native-fixture".into(),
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
async fn persisted_f1b_manual_teaching() {
    assert_eq!(
        std::env::var("STUDIO_S07_TEST_REFERENCE").as_deref(),
        Ok("windows-system-current-test-only")
    );
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let store = StudioStore::open(&data).await.unwrap().store;
    let slug = "test-f1b";
    let deck_dir = project::images::allocate_deck(&data, slug).unwrap();
    let fixture = PathBuf::from(
        std::env::var_os("STUDIO_S07_F1B").expect("S01 synthetic F1b fixture directory"),
    );
    let out = PathBuf::from(
        std::env::var_os("STUDIO_S07_EVIDENCE").expect("S07 isolated evidence directory"),
    );
    let path = fixture.join("虚构 课件's.pptx");
    let b = fs::read(&path).unwrap();
    assert_eq!(
        sha256_hex(&b),
        "19716124c6684a6224e2ad996ea7a97e21769df862d822525ee88720adc1fa33",
        "use original synthetic S01 F1b v3 packet"
    );
    let deck = crate::parse_pptx_bytes("fictional.pptx", &b, &deck_dir).unwrap();
    assert_eq!(
        deck.slides.iter().map(|s| s.slide_id).collect::<Vec<_>>(),
        [256, 257, 258, 259]
    );
    let st = Command::new("powershell.exe")
        .current_dir(&repo)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-File",
            "adapters/office/export_slides.ps1",
            "-InputPptx",
        ])
        .arg(&path)
        .arg("-OutputDir")
        .arg(deck_dir.join("slides"))
        .args(["-ExpectedSlideIds", "256,257,258,259"])
        .status()
        .unwrap();
    assert!(st.success(), "native Office did not export F1b");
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
    let speaker_id = "s07_generated";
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
            "S07 local system fixture only",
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

    let draft: DraftCourse =
        serde_json::from_slice(&fs::read(out.join("f1b-draft.json")).unwrap()).unwrap();
    assert_eq!(draft.page_count, 4);
    assert_eq!(draft.source_sha256, sha256_hex(&b));
    assert_eq!(draft.chapters.len(), 2);
    for slide in &deck.slides {
        let original: String = draft
            .units
            .iter()
            .filter(|u| u.page == slide.page && u.question_id.is_none())
            .map(|u| u.narration.as_str())
            .collect();
        assert_eq!(
            original.replace(['\r', '\n'], ""),
            slide.source_notes.replace(['\r', '\n'], "")
        );
    }
    assert_eq!(
        draft
            .units
            .iter()
            .filter(|u| u.kind == studio_domain::UnitKind::Question && u.thinking_ms == 6000)
            .count(),
        2
    );
    assert!(draft
        .units
        .iter()
        .any(|u| u.page == 2 && u.visual.as_ref().and_then(|v| v.board.as_ref()).is_some()));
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
    let workspace:project::Workspace=serde_json::from_value(json!({"source_slug":slug,"last_unit":draft.units[0].id,"last_step":"script",
        "teaching_style":"practical","reviewed_ids":draft.units.iter().map(|u|u.id.clone()).collect::<Vec<_>>(),"annotations":[],
        "speaker_id":speaker_id,"speaker_rev":profile.speaker_rev})).unwrap();
    ok(project::save_workspace(
        &state.store,
        request(
            &project.id,
            1,
            workspace.bind_test_reviews(&project.id, 1, 1, &draft),
        ),
    )
    .await);
    let saved =
        ok(project::open(&state.store, request(&project.id, 1, project::OpenBody {})).await);
    assert_eq!(
        serde_json::to_value(&saved.draft).unwrap(),
        serde_json::to_value(&draft).unwrap()
    );
    let job = temp.path().join("job");
    fs::create_dir(&job).unwrap();
    let prep = prepare_selected(&state, &repo, (&project.id, 1, 1), &job, None, |i, id| {
        println!("F1b prepare: {i} {id:?}");
        Ok(())
    })
    .await;
    let prep = match prep {
        Ok(v) => v,
        Err(reason) => {
            fs::write(out.join("first-native-error.txt"), &reason).unwrap();
            if let Ok(pending) = crate::speech_review::list(&state, &repo, &project.id, 1, 1).await
            {
                fs::write(
                    out.join("native-pending-doubts.json"),
                    serde_json::to_vec_pretty(&pending).unwrap(),
                )
                .unwrap();
            }
            // Retain the original isolated synthetic project to permit actual listening to the
            // same failed audio instead of rerunning stochastic generation or inventing signoff.
            let kept = temp.keep();
            fs::write(
                out.join("retained-isolated-project.txt"),
                kept.display().to_string(),
            )
            .unwrap();
            panic!("F1b native preparation first refusal: {reason}")
        }
    };
    let titles = draft
        .chapters
        .iter()
        .map(|c| (c.id, c.title.clone()))
        .collect();
    let product = studio_media::native_render::render_named_project_course(
        &temp.path().join("render-v01"),
        &temp.path().join("shared-unit-assets"),
        &titles,
        &prep.ffmpeg,
        &prep.ffprobe,
        &prep.scenes,
        |_| Ok(()),
    )
    .unwrap();
    for (name, path) in &product.files {
        fs::copy(path, out.join(name)).unwrap();
    }
    for name in ["chapter-1", "chapter-2", "course"] {
        let file = out.join(format!("{name}.mp4"));
        let d = Command::new(&prep.ffmpeg)
            .args(["-v", "error", "-xerror", "-i"])
            .arg(&file)
            .args(["-f", "null", "-"])
            .status()
            .unwrap();
        assert!(d.success());
        assert!(fs::metadata(out.join(format!("{name}.srt"))).unwrap().len() > 0);
    }
    let probe = Command::new(&prep.ffprobe)
        .args(["-v", "error", "-show_chapters", "-of", "json"])
        .arg(out.join("course.mp4"))
        .output()
        .unwrap();
    assert!(probe.status.success());
    fs::write(out.join("f1b-chapters.json"), &probe.stdout).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    for (ch, row) in draft
        .chapters
        .iter()
        .zip(value["chapters"].as_array().unwrap())
    {
        assert_eq!(row["tags"]["title"].as_str(), Some(ch.title.as_str()));
    }
    println!("F1b native scoped preparation, named chapters and full decode passed, {} ms; Test workspace review bindings only, not person signoff.",product.duration_ms);
    state.store.pool().close().await;
}
