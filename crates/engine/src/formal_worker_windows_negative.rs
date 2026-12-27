//! Runs the *real* actor/stdio framing/Windows Job on a deliberately non-model
//! child. The fixture's private nested child holds a file until killed.
use super::*;
use crate::{LegacySpeakerInput, SpeakerRegistry};

fn fixture(root: &Path) -> Result<(PathBuf, VerifiedPins), String> {
    assert!(root.join("SYNTHETIC_FIXTURE_ONLY").is_file());
    Ok((
        root.canonicalize().unwrap(),
        VerifiedPins { files: Vec::new() },
    ))
}
async fn wait_file(file: &Path) {
    timeout(Duration::from_secs(12), async {
        while !file.is_file() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("synthetic fixture did not arm");
}

#[tokio::test]
#[ignore = "explicit Windows Job test with approved bundled Python, no model or user voice"]
async fn actual_actor_cancels_its_child_tree_and_rejects_bad_frames() {
    let py = PathBuf::from(
        std::env::var_os("STUDIO_TEST_S12_PYTHON").expect("explicit bundled python directory"),
    );
    let reference: Vec<u8> = (0..32000 * 4)
        .flat_map(|i| (if i % 40 < 20 { 2000_i16 } else { -2000_i16 }).to_le_bytes())
        .collect();
    for mode in [
        "revoke",
        "cancel",
        "expiry",
        "switch_grant",
        "switch_data",
        "timeout",
        "wrong_job",
        "stale_script",
        "bad_frame",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("root");
        let data = temp.path().join("data");
        let bin = root.join("runtime/python");
        fs::create_dir_all(&bin).unwrap();
        for f in [
            "python.exe",
            "python3.dll",
            "python312.dll",
            "vcruntime140.dll",
            "vcruntime140_1.dll",
        ] {
            fs::copy(py.join(f), bin.join(f)).unwrap();
        }
        // The fixture borrows only the existing standard library; no site,
        // internet, model, user's references, project files or new permissions.
        fs::write(
            bin.join("python312._pth"),
            format!(
                "{}\n{}\n{}\n",
                py.join("Lib").display(),
                py.join("DLLs").display(),
                py.display()
            ),
        )
        .unwrap();
        fs::create_dir_all(root.join("app")).unwrap();
        fs::write(
            root.join(CLI),
            include_bytes!("../../../scripts/tests/s12-formal-negative-child.py"),
        )
        .unwrap();
        fs::write(root.join("SYNTHETIC_FIXTURE_ONLY"), mode.as_bytes()).unwrap();
        let mut reg = SpeakerRegistry::default();
        let sample = |id: &str| LegacySpeakerInput {
            id: id.into(),
            display_name: id.into(),
            external_authorized_flag: false,
            reference_text: "虚构参考句".into(),
            reference_audio_bytes: mono_wave(32000, &reference).unwrap(),
        };
        let profile = reg
            .import_scoped(
                sample("fixture"),
                true,
                "test",
                crate::speaker::VoiceGrant {
                    scope: crate::speaker::LocalUse::Production,
                    keep_playback: false,
                    expires_unix: if mode == "expiry" {
                        Some(crate::speaker::unix_now() + 7)
                    } else {
                        None
                    },
                },
                0,
                "fixture-grant".into(),
            )
            .unwrap();
        let voice = reg.snapshot("fixture", profile.speaker_rev).unwrap();
        let (tx, rx) = mpsc::channel(1);
        let (stop, signal) = watch::channel(false);
        let deadline = Duration::from_secs(if mode == "timeout" { 6 } else { 25 });
        let transport = voice.cancellation.clone();
        let (confirmed, done) = watch::channel(false);
        let rr = root.clone();
        let dd = data.clone();
        let actor = tokio::spawn(async move {
            let result = FIXTURE_POLICY
                .scope((fixture, deadline), actor_formal(rr, dd, voice, rx, signal))
                .await;
            if result.is_ok() {
                confirmed.send_replace(true);
            }
            result
        });
        let (reply, answer) = oneshot::channel();
        tx.send(FormalRequest {
            plan: json!({"synthetic":true}),
            units: vec![],
            can_review: false,
            reply,
        })
        .await
        .ok()
        .unwrap();
        wait_file(&root.join("armed")).await;
        let lock = root.join("nested.lock");
        assert!(
            lock.is_file() && fs::remove_file(&lock).is_err(),
            "nested process must keep lock open"
        );
        match mode {
            "revoke" => {
                reg.revoke("fixture").unwrap();
            }
            "cancel" => {
                stop.send_replace(true);
            }
            "timeout" | "expiry" => {}
            "switch_grant" | "switch_data" => {
                *FORMAL.lock().await = Some(Handle {
                    resources: root.clone(),
                    data: data.clone(),
                    consent: transport,
                    requests: tx.clone(),
                    stop: stop.clone(),
                    done,
                });
                let same = reg.snapshot("fixture", profile.speaker_rev).unwrap();
                retire_unrelated(&root, &data, &same, true).await.unwrap();
                assert!(FORMAL.lock().await.is_some() && fs::remove_file(&lock).is_err());
                if mode == "switch_data" {
                    retire_unrelated(&root, &temp.path().join("other-data"), &same, true)
                        .await
                        .unwrap();
                } else {
                    let other_profile = reg
                        .import_with_attestation(sample("second"), true, "test")
                        .unwrap();
                    let other = reg.snapshot("second", other_profile.speaker_rev).unwrap();
                    retire_unrelated(&root, &data, &other, true).await.unwrap();
                }
                assert!(
                    FORMAL.lock().await.is_none(),
                    "old identity must be gone before switching"
                );
            }
            _ => {
                fs::write(root.join("advance"), b"1").unwrap();
            }
        }
        let e = match timeout(Duration::from_secs(14), answer)
            .await
            .expect("reply deadline")
            .expect("channel")
        {
            Ok(_) => panic!("unauthorized content escaped {mode}"),
            Err(e) => e,
        };
        match mode {
            "revoke" | "cancel" | "expiry" | "switch_data" | "switch_grant" => {
                assert_eq!(e, REVOKED)
            }
            "wrong_job" | "stale_script" => assert_eq!(e, BAD_RECEIPT),
            "timeout" => assert!(e.contains("超时")),
            _ => assert_eq!(e, FAILED),
        }
        timeout(Duration::from_secs(8), actor)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        // shutdown returned only after QueryInformationJobObject reported zero
        // active members. Independently confirm the private child lock released.
        fs::remove_file(&lock).unwrap();
        assert_eq!(
            fs::read_dir(data).unwrap().count(),
            0,
            "scratch was not retired"
        );
        eprintln!(
            "S12_FORMAL_NATIVE mode={mode} denied=true surviving_nested_lock=false outputs=0"
        );
    }
}
