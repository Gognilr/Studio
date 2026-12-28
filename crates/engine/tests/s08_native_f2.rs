//! Fresh private F2 test. Outside the fixture no voice or personal file is read.
//! It can stage and decode, never assert that a human listened or publish.
#![cfg(windows)]
use std::{path::Path, sync::Mutex};
use studio_engine::{
    speaker::{LocalUse, VoiceGrant},
    voice::{
        standalone_plan, synthesize_standalone_diagnosed, VoiceMode, VoiceOutput, VoiceRequest,
    },
    LegacySpeakerInput, SpeakerRegistry,
};
#[tokio::test]
#[ignore = "Windows native F2 one run, explicitly approved anonymous system test voice"]
async fn real_three_segment_stage_no_export() {
    assert_eq!(
        std::env::var("STUDIO_S02_TEST_REFERENCE").as_deref(),
        Ok("windows-system-current-test-only")
    );
    let root = std::env::var_os("STUDIO_S08_TEST_RESOURCE_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .canonicalize()
        .unwrap();
    let d = tempfile::tempdir().unwrap();
    let phrase = "请把文件放在桌面上，再打开文档，查看第一页。";
    let ps = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let cmd=format!("$ErrorActionPreference='Stop';Add-Type -AssemblyName System.Speech;$s=[System.Speech.Synthesis.SpeechSynthesizer]::new();try{{$s.SelectVoice('Microsoft Huihui Desktop');$fmt=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(32000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono);$s.SetOutputToWaveFile((Join-Path (Get-Location) 'test.wav'),$fmt);$s.Speak('{phrase}')}}finally{{$s.Dispose()}}");
    assert!(std::process::Command::new(ps)
        .current_dir(d.path())
        .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
        .status()
        .unwrap()
        .success());
    let mut reg = SpeakerRegistry::default();
    let p = reg
        .import_scoped(
            LegacySpeakerInput {
                id: "s08_generated".into(),
                display_name: "TEST_ONLY".into(),
                external_authorized_flag: false,
                reference_text: phrase.into(),
                reference_audio_bytes: std::fs::read(d.path().join("test.wav")).unwrap(),
            },
            true,
            "TEST_ONLY",
            VoiceGrant {
                scope: LocalUse::Delivery,
                keep_playback: false,
                expires_unix: None,
            },
            0,
            "S08-private-acceptance".into(),
        )
        .unwrap();
    let reg = Mutex::new(reg);
    let text = "甲段整理文件。\n乙段核对日期。\n丙段保存结果。";
    let alt = std::collections::BTreeMap::new();
    assert_eq!(standalone_plan(text, "", Some(&alt)).unwrap().len(), 3);
    let data = d.path().join("app");
    let out = std::env::var_os("STUDIO_S08_TEST_EVIDENCE").map(std::path::PathBuf::from);
    let mut alt = alt;
    let mut outcomes = Vec::new();
    for label in ["first", "retry"] {
        if label == "retry" {
            if out.is_none()
                || outcomes
                    .first()
                    .is_none_or(|(_, error): &(&str, Option<String>)| {
                        error.as_deref()
                            != Some(
                                "第 u0003 段转写与读音不一致，需核对讲稿或词表后重新生成，未导出。",
                            )
                    })
            {
                break;
            }
            let plan = studio_engine::voice::inspect_standalone_plan(text, "", None).unwrap();
            let third = plan.into_iter().find(|u| u.unit.id == "u0003").unwrap();
            assert_eq!(third.unit.narration, "丙段保存结果。");
            alt.insert(third.source_key, "丙段，保存结果。".to_owned());
        }
        let mut diagnostic = None;
        let planned = standalone_plan(text, "", Some(&alt)).unwrap();
        assert_eq!(planned.len(), 3);
        for u in &planned {
            eprintln!("F2 PLAN {} {:?} => {:?}", u.id, u.narration, u.tts_input);
        }
        if let Some(e) = &out {
            assert!(e.join(label).is_dir());
            std::fs::write(e.join("phase.txt"), label).unwrap();
        }
        let timer = std::time::Instant::now();
        let result = synthesize_standalone_diagnosed(
            &root,
            &data,
            &reg,
            VoiceRequest {
                speaker_id: &p.id,
                speaker_rev: p.speaker_rev,
                script: text,
                glossary: "",
                speed: 1.,
                mode: VoiceMode::Standalone,
            },
            &alt,
            &mut diagnostic,
        )
        .await;
        assert!(
            !data.join("audio-exports").exists(),
            "no formal export/approval"
        );
        match result {
            Err(err) => {
                eprintln!(
                    "F2 {label} REJECT elapsed={:.2}s {err}",
                    timer.elapsed().as_secs_f64()
                );
                if let Some(d) = diagnostic {
                    let decoded = studio_media::audio_export::decode_pcm16(&d.wav).unwrap();
                    use sha2::Digest;
                    assert_eq!(format!("{:x}", sha2::Sha256::digest(&d.wav)), d.wav_sha);
                    eprintln!(
                        "F2 {label} DIAGNOSTIC {} {:?} {:?} {:?} {} {}",
                        d.unit_id, d.original, d.reading, d.recognized, d.wav_sha, decoded.frames
                    );
                    if let Some(e) = &out {
                        let dir = e.join(label);
                        std::fs::write(dir.join("diagnostic.wav"), &d.wav).unwrap();
                        let desc = serde_json::json!({"unit":d.unit_id,"original":d.original,"reading":d.reading,"recognized":d.recognized,"wav_sha256":d.wav_sha,"frames":decoded.frames,"rate":decoded.rate,"elapsed_s":timer.elapsed().as_secs_f64(),"error":err,"formal_exported":false,"approved":false});
                        std::fs::write(
                            dir.join("diagnostic.json"),
                            serde_json::to_vec_pretty(&desc).unwrap(),
                        )
                        .unwrap();
                    }
                }
                outcomes.push((label, Some(err)));
            }
            Ok(VoiceOutput::Standalone(st)) => {
                assert_eq!(st.segments.len(), 3);
                assert!(st.segment_wav("unknown").is_err());
                for (i, seg) in st.segments.iter().enumerate() {
                    assert_eq!(seg.original, planned[i].narration);
                    assert_eq!(seg.reading, planned[i].tts_input);
                    let wav = st.segment_wav(&seg.id).unwrap();
                    let dec = studio_media::audio_export::decode_pcm16(&wav).unwrap();
                    assert!(dec.frames > 0);
                    eprintln!(
                        "F2 {label} STAGE {} {:?} {:?} {} {} {}",
                        seg.id,
                        seg.original,
                        seg.reading,
                        seg.start_frame,
                        seg.end_frame,
                        seg.pcm_sha256
                    );
                    if let Some(e) = &out {
                        std::fs::write(e.join(label).join(format!("{}.wav", seg.id)), &wav)
                            .unwrap();
                    }
                }
                eprintln!(
                    "F2 {label} STAGED, no human listening or export, elapsed={:.2}s",
                    timer.elapsed().as_secs_f64()
                );
                outcomes.push((label, None));
            }
            Ok(_) => panic!("incorrect lane"),
        }
    }
    for (phase, error) in outcomes {
        assert!(error.is_none(), "F2 {phase} formal execution: {error:?}");
    }
}
