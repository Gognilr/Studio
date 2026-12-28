//! Actual default Python child boundary under the native owned-process runner.
//! Uses no audio, model, account or outside service.
#![cfg(windows)]
use std::{fs, path::Path, time::Duration};
use studio_engine::{run_managed_command, ManagedCommand, RunnerError, RunnerOptions};
use tokio::sync::watch;
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
};
#[tokio::test]
#[ignore = "Windows, explicit test Python executable (stub models only)"]
async fn cancellation_reaps_actual_default_python_child() {
    let python = std::path::PathBuf::from(std::env::var_os("STUDIO_S08_TEST_PYTHON").unwrap());
    assert!(python.is_absolute());
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("fake-engine/app");
    fs::create_dir_all(&app).unwrap();
    let cli = app.join("cli.py");
    fs::copy(repo.join("engines/TrainingVoiceOffline/app/cli.py"), &cli).unwrap();
    fs::write(
        app.join("speech_engine.py"),
        r#"
import json,os,time
from pathlib import Path
def read(p):return json.loads(Path(p).read_bytes())
def save(p,v):Path(p).write_text(json.dumps(v),encoding='utf8')
def run(*a):raise AssertionError('unexpected media')
def sha(*a):raise AssertionError('unexpected hash')
def voice(root,ids=None):
    r=Path(root)
    save(r/'descendant.json',{'pid':os.getpid(),'parent':os.getppid()})
    print('synthetic child started',flush=True)
    time.sleep(60)
def align(root,ids=None):
    save(Path(root)/'unexpected-alignment.json',{})
"#,
    )
    .unwrap();
    let speaker = d.path().join("speaker.json");
    let script = d.path().join("script.json");
    let out = d.path().join("scratch");
    fs::write(&speaker,r#"{"status":"READY","voice_consent":true,"speaker_id":"synthetic","references":{"neutral":{"file":"unused"}}}"#).unwrap();
    fs::write(
        &script,
        r#"{"units":[{"id":"u0001","narration":"synthetic"}]}"#,
    )
    .unwrap();
    let (cancel, rx) = watch::channel(false);
    let marker = out.join("descendant.json");
    let observer = tokio::spawn(async move {
        // Wait for the real private child to be inside its work, not an arbitrary delay.
        let started = std::time::Instant::now();
        loop {
            if let Ok(raw) = fs::read(&marker) {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                    let pid = v["pid"].as_u64().unwrap() as u32;
                    let parent = v["parent"].as_u64().unwrap() as u32;
                    assert_ne!(pid, parent);
                    // Hold the actual process handle across cancellation; avoid PID reuse.
                    let child = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
                    let owner = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent) };
                    assert!(!child.is_null() && !owner.is_null());
                    cancel.send(true).unwrap();
                    let stopped = unsafe { WaitForSingleObject(child, 5000) } == WAIT_OBJECT_0
                        && unsafe { WaitForSingleObject(owner, 5000) } == WAIT_OBJECT_0;
                    unsafe {
                        CloseHandle(child);
                        CloseHandle(owner);
                    }
                    return stopped;
                }
            }
            if started.elapsed() > Duration::from_secs(15) {
                let _ = cancel.send(true);
                return false;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    });
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let result = run_managed_command(
        RunnerOptions {
            command: ManagedCommand::FixtureWorker,
            executable: python,
            cwd: d.path().to_path_buf(),
            args: vec![
                "-I".into(),
                "-B".into(),
                "-X".into(),
                "utf8".into(),
                path(&cli),
                "generate".into(),
                "--speaker".into(),
                path(&speaker),
                "--script".into(),
                path(&script),
                "--out".into(),
                path(&out),
            ],
            timeout_ms: 30000,
            max_log_bytes: 65536,
            expected_receipt: None,
        },
        Some(rx),
    )
    .await;
    assert!(matches!(result, Err(RunnerError::Cancelled)));
    assert!(
        observer.await.unwrap(),
        "managed parent and actual Python TTS child must both exit"
    );
    assert!(!out.join("unexpected-alignment.json").exists());
    assert!(fs::read_dir(out.join("output")).unwrap().next().is_none());
}
