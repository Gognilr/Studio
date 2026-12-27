//! Fresh private F2 test. Outside the fixture no voice or personal file is read.
//! It can stage and decode, never assert that a human listened or publish.
#![cfg(windows)]
use std::{path::Path, sync::Mutex};
use studio_engine::{
    speaker::{LocalUse, VoiceGrant},
    voice::{standalone_plan, synthesize_standalone, VoiceMode, VoiceOutput, VoiceRequest},
    LegacySpeakerInput, SpeakerRegistry,
};
#[tokio::test]
#[ignore = "Windows native F2 one run, explicitly approved anonymous system test voice"]
async fn real_three_segment_stage_no_export() {
    assert_eq!(
        std::env::var("STUDIO_S02_TEST_REFERENCE").as_deref(),
        Ok("windows-system-current-test-only")
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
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
    let result = synthesize_standalone(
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
    )
    .await;
    assert!(
        !data.join("audio-exports").exists(),
        "no export even when guard fails"
    );
    let VoiceOutput::Standalone(st) =
        result.unwrap_or_else(|e| panic!("F2 first formal execution: {e}"))
    else {
        panic!("incorrect lane")
    };
    assert_eq!(st.segments.len(), 3);
    for seg in &st.segments {
        let w = st.segment_wav(&seg.id).unwrap();
        assert!(studio_media::audio_export::decode_pcm16(&w).unwrap().frames > 0);
        println!(
            "F2 stage {} frames={}",
            seg.id,
            seg.end_frame - seg.start_frame
        )
    }
    assert!(st.segment_wav("unknown").is_err());
    println!("F2 staged successfully; human listening/export NOT performed");
}
