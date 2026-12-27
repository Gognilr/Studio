//! Windows-only rights smoke. Accepts no recorded input or arbitrary paths.
#![cfg(windows)]
use std::{path::Path, sync::Mutex};
use studio_engine::{
    speaker::{LocalUse, VoiceGrant},
    voice::{synthesize, VoiceMode, VoiceOutput, VoiceRequest},
    LegacySpeakerInput, SpeakerRegistry,
};
#[tokio::test]
#[ignore = "real offline engine; explicitly approved synthetic Windows test voice only"]
async fn scoped_preview_then_revoked_cache_is_rejected_before_runtime() {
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
    let cmd=format!("$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; $s=[System.Speech.Synthesis.SpeechSynthesizer]::new();try {{ $s.SelectVoice('Microsoft Huihui Desktop');$f=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(32000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono);$s.SetOutputToWaveFile((Join-Path (Get-Location) 'system.wav'),$f);$s.Speak('{phrase}') }}finally {{$s.Dispose()}}");
    assert!(std::process::Command::new(ps)
        .current_dir(d.path())
        .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
        .status()
        .unwrap()
        .success());
    let mut r = SpeakerRegistry::default();
    let p = r
        .import_scoped(
            LegacySpeakerInput {
                id: "s05_generated".into(),
                display_name: "TEST_ONLY".into(),
                external_authorized_flag: false,
                reference_text: phrase.into(),
                reference_audio_bytes: std::fs::read(d.path().join("system.wav")).unwrap(),
            },
            true,
            "TEST_ONLY",
            VoiceGrant {
                scope: LocalUse::Audition,
                keep_playback: false,
                expires_unix: None,
            },
            0,
            "S05-isolated-real-model".into(),
        )
        .unwrap();
    let r = Mutex::new(r);
    let req = || VoiceRequest {
        speaker_id: &p.id,
        speaker_rev: p.speaker_rev,
        script: "请打开文档。",
        glossary: "",
        speed: 1.0,
        mode: VoiceMode::Preview,
    };
    let data = d.path().join("app");
    let before = std::time::Instant::now();
    let VoiceOutput::Preview {
        wav, duration_ms, ..
    } = synthesize(&root, &data, &r, req())
        .await
        .unwrap_or_else(|e| panic!("authorized preview: {e}"))
    else {
        panic!("unexpected lane")
    };
    assert!(wav.starts_with(b"RIFF") && wav.len() > 44 && duration_ms > 0);
    println!(
        "S05 native authorized preview elapsed_ms={} wav_bytes={} duration_ms={duration_ms}",
        before.elapsed().as_millis(),
        wav.len()
    );
    r.lock().unwrap().revoke(&p.id).unwrap();
    let absent = d.path().join("nonexistent-runtime");
    let start = std::time::Instant::now();
    assert!(
        matches!(synthesize(&absent,&data,&r,req()).await,Err(ref e) if e.contains("授权") || e.contains("撤销"))
    );
    println!(
        "S05 revoked same text/cache rejected before nonexistent runtime elapsed_ms={}",
        start.elapsed().as_millis()
    );
}
