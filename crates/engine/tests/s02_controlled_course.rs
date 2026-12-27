//! Generated F1; only generated reference signals. Never accepts a recording path.
#![cfg(windows)]
use std::{path::Path, sync::Mutex};
use studio_engine::{
    parse_pptx_bytes,
    voice::{synthesize_course_unit, CourseVoiceControls, VoiceMode, VoiceOutput, VoiceRequest},
    LegacySpeakerInput, SpeakerRegistry,
};
use studio_media::audio_export::mono_wave;

#[tokio::test]
#[ignore = "controlled known offline runtime, synthetic deck, actual local model/ASR"]
async fn offline_f1_two_paragraphs_with_synthetic_vowels() {
    verify_f1(false).await;
}

#[tokio::test]
#[ignore = "explicit local Windows system Chinese reference, actual offline model/ASR"]
async fn offline_f1_two_paragraphs_with_windows_system_reference() {
    verify_f1(true).await;
}

async fn verify_f1(system_reference: bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let input = std::fs::read(root.join(".local/evidence/S01/F1.pptx"))
        .expect("use the generated S01 F1 fixture");
    let dir = tempfile::tempdir().unwrap();
    let deck = parse_pptx_bytes("fictional.pptx", &input, dir.path()).unwrap();
    assert_eq!(deck.page_count, 3);
    let raw = &deck.slides[0].source_notes;
    assert_eq!(raw.lines().count(), 2);
    assert!(
        raw.contains("核对虚构记录") && raw.contains("等待6分钟"),
        "not the fictional fixture"
    );
    // Distinct synthetic vowels with no identifiable speaker, captured device or file input.
    let mut pcm = Vec::new();
    for n in 0..9 {
        let formants = [
            [750., 1220., 2600.],
            [300., 2250., 2900.],
            [300., 700., 2300.],
        ][n % 3];
        for i in 0..15360 {
            let t = i as f64 / 32000.;
            let envelope = (t / 0.03).clamp(0., 1.) * ((0.45 - t) / 0.035).clamp(0., 1.);
            let mut signal = 0.;
            for k in 1..35 {
                let f = 120. * k as f64;
                let weight = formants
                    .iter()
                    .map(|x| (-((f - x) / 160_f64).powi(2)).exp())
                    .sum::<f64>()
                    + 0.03;
                signal += weight * (std::f64::consts::TAU * f * t).sin() / (k as f64).sqrt();
            }
            pcm.extend(((signal * envelope * 7000.).clamp(-30000., 30000.) as i16).to_le_bytes());
        }
    }
    let (reference_text, reference_audio_bytes) = if system_reference {
        assert_eq!(
            std::env::var("STUDIO_S02_TEST_REFERENCE").as_deref(),
            Ok("windows-system-current-test-only")
        );
        let ps = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let phrase = "请把文件放在桌面上，再打开文档，查看第一页。";
        let script = format!("$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; $s=[System.Speech.Synthesis.SpeechSynthesizer]::new(); try {{ $s.SelectVoice('Microsoft Huihui Desktop'); $fmt=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(32000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono); $s.SetOutputToWaveFile((Join-Path (Get-Location) 'generated.wav'),$fmt); $s.Speak('{phrase}') }} finally {{ $s.Dispose() }}");
        let status = std::process::Command::new(ps)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(
            status.success(),
            "anonymous Windows system fixture unavailable"
        );
        (
            phrase,
            std::fs::read(dir.path().join("generated.wav")).unwrap(),
        )
    } else {
        (
            "啊，咿，乌，啊，咿，乌，啊，咿，乌。",
            mono_wave(32000, &pcm).unwrap(),
        )
    };
    let mut reg = SpeakerRegistry::default();
    let id = "s02_computed";
    let profile = reg
        .import_with_attestation(
            LegacySpeakerInput {
                id: id.into(),
                display_name: "S02 人工合成测试信号".into(),
                external_authorized_flag: false,
                reference_text: reference_text.into(),
                reference_audio_bytes,
            },
            true,
            "S02 synthetic fixture generator",
        )
        .unwrap();
    let reg = Mutex::new(reg);
    let full = std::env::var("STUDIO_S02_F1_FULL").as_deref() == Ok("1");
    let mut scenes = Vec::new();
    let evidence = std::env::var_os("STUDIO_S02_EVIDENCE").map(std::path::PathBuf::from);
    let office_dir = dir.path().join("office");
    if full {
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-File"])
            .current_dir(&root)
            .arg("adapters/office/export_slides.ps1")
            .arg("-InputPptx")
            .arg(".local/evidence/S01/F1.pptx")
            .arg("-OutputDir")
            .arg(&office_dir)
            .args(["-ExpectedSlideIds", "256,257,258"])
            .status()
            .unwrap();
        assert!(status.success());
        if let Some(path) = &evidence {
            std::fs::create_dir(path.join("f1")).unwrap();
        }
    }
    for slide in deck.slides.iter().take(if full { 3 } else { 1 }) {
        let raw = &slide.source_notes;
        let spoken =
            if std::env::var("STUDIO_S02_NUMBER_READING").as_deref() == Ok("explicit-paired") {
                raw.replace('1', "一")
                    .replace('2', "二")
                    .replace('3', "三")
                    .replace('6', "六")
            } else {
                raw.to_owned()
            };
        let output = synthesize_course_unit(
            &root,
            dir.path(),
            &reg,
            VoiceRequest {
                speaker_id: id,
                speaker_rev: profile.speaker_rev,
                script: &spoken,
                glossary: "",
                speed: 1.0,
                mode: VoiceMode::Preview,
            },
            CourseVoiceControls {
                cache_scope: &"a".repeat(64),
                subtitle_text: raw,
                temperature: 0.7,
                seed: 100,
                critical_phrases: &[],
                protected_terms: &[],
                review_binding: None,
            },
        )
        .await;
        let VoiceOutput::Course {
            cues,
            char_times_ms,
            wav,
            ..
        } = output.unwrap_or_else(|e| panic!("F1 real ASR/engine: {e}"))
        else {
            panic!("not a course receipt")
        };
        assert_eq!(
            cues.iter()
                .map(|c| c.text.replace('\n', ""))
                .collect::<String>(),
            raw.replace(['\n', '\r'], "")
        );
        assert_eq!(char_times_ms.len(), raw.chars().count() + 1);
        assert!(wav.len() > 44);
        println!(
            "F1 original paragraph mapping, actual model/ASR and PCM verified; cues {}",
            cues.len()
        );
        if full {
            let image = office_dir.join(format!("slide_{:03}.png", slide.page));
            let path = dir.path().join(format!("p{}.wav", slide.page));
            std::fs::write(&path, wav).unwrap();
            let cues: Vec<_> = cues
                .into_iter()
                .map(|c| studio_media::native_render::RelativeCue {
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    text: c.text,
                })
                .collect();
            if let Some(ev) = &evidence {
                std::fs::write(ev.join("f1").join(format!("page-{}-receipt.json",slide.page)),
            serde_json::to_vec_pretty(&serde_json::json!({"page":slide.page,"slide_id":slide.slide_id,"original":raw,"cues":cues,"source_char_times":char_times_ms})).unwrap()).unwrap();
            }
            scenes.push(studio_media::native_render::RenderScene {
                id: format!("slide-{}", slide.slide_id),
                chapter: if slide.page == 3 { 2 } else { 1 },
                image,
                wav: path,
                motion_video: None,
                review_points: vec![],
                narration: raw.clone(),
                cues,
                pause_ms: 0,
                thinking_ms: if slide.page == 2 { 6000 } else { 0 },
            });
            if slide.page == 1 || slide.page == 3 {
                let kind = if slide.page == 1 {
                    "representative"
                } else {
                    "full"
                };
                let bin = root.join("engines/TrainingVoiceOffline/runtime/ffmpeg/bin");
                let result = studio_media::native_render::render_course(
                    &dir.path().join(kind),
                    &bin.join("ffmpeg.exe"),
                    &bin.join("ffprobe.exe"),
                    &scenes,
                    |_| Ok(()),
                )
                .unwrap();
                for scene in &scenes {
                    for line in scene.narration.lines() {
                        assert!(result.srt_content.contains(line));
                    }
                }
                println!(
                    "F1 {kind}: {} ms, {} files",
                    result.duration_ms,
                    result.files.len()
                );
                if let Some(ev) = &evidence {
                    let dst = ev.join("f1").join(kind);
                    std::fs::create_dir(&dst).unwrap();
                    for (name, file) in &result.files {
                        std::fs::copy(
                            file,
                            dst.join(std::path::Path::new(name).file_name().unwrap()),
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
}
