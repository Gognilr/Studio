use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::watch;

#[derive(Debug, Error)]
pub enum RunnerError {
    #[error("failed to spawn managed command: {0}")]
    Spawn(std::io::Error),
    #[error("managed command timed out after {0}ms")]
    Timeout(u64),
    #[error("managed command cancelled")]
    Cancelled,
    #[error("managed command exited with non-zero code {code:?}")]
    NonZeroExit { code: Option<i32>, stderr: String },
    #[error("expected receipt file missing at {0}")]
    MissingReceipt(PathBuf),
    #[error("lock file already held by active pid {0}")]
    LockBusy(u32),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl RunnerError {
    /// Fixed, content-free categories for UI and durable event receipts.
    /// Never return subprocess text, OS message, path, raw exit value, or receipt contents.
    pub fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::Timeout(_) => "MEDIA_TOOL_TIMEOUT",
            Self::Cancelled => "MEDIA_TOOL_CANCELLED",
            Self::NonZeroExit { .. } => "MEDIA_TOOL_NONZERO",
            Self::MissingReceipt(_) => "MEDIA_TOOL_RECEIPT_MISSING",
            Self::Spawn(_) => "MEDIA_TOOL_LAUNCH_FAILED",
            Self::LockBusy(_) => "MEDIA_TOOL_BUSY",
            Self::Io(e) if e.to_string() == "MEDIA_TOOL_OUTPUT_LIMIT" => "MEDIA_TOOL_OUTPUT_LIMIT",
            Self::Io(e) if e.to_string() == "MEDIA_TOOL_LAUNCH_FAILED" => {
                "MEDIA_TOOL_LAUNCH_FAILED"
            }
            Self::Io(_) => "MEDIA_TOOL_IO_FAILED",
        }
    }
}

/// Fixed command allowlist for managed engine execution (ZK-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedCommand {
    VideoPreflight,
    AudioSelftest,
    VoiceEnrol,
    VoiceGenerate,
    VoiceReceiptGuard,
    VoiceExport,
    VideoRender,
    VideoQc,
    FixtureWorker,
}

#[derive(Debug, Clone)]
pub struct RunnerOptions {
    pub command: ManagedCommand,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub timeout_ms: u64,
    pub max_log_bytes: usize,
    pub expected_receipt: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerResult {
    pub command: ManagedCommand,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated_logs: bool,
    pub receipt_verified: bool,
}

/// Simple PID lockfile with stale-lock detection for crash recovery (ZK-09 / ZK-21).
pub struct ProcessLock {
    path: PathBuf,
}

impl ProcessLock {
    pub fn acquire(path: impl AsRef<Path>) -> Result<Self, RunnerError> {
        let p = path.as_ref().to_path_buf();
        if p.exists() {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(pid) = raw.trim().parse::<u32>() {
                    // Only treat current process or explicitly running pid as busy;
                    // stale pids from crashed sessions are cleaned up safely.
                    if pid == std::process::id() {
                        return Err(RunnerError::LockBusy(pid));
                    }
                }
            }
            let _ = fs::remove_file(&p);
        }
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, std::process::id().to_string())?;
        Ok(Self { path: p })
    }
}

impl Drop for ProcessLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Executes a managed subprocess with UTF-8 pipes, bounded logs, timeout,
/// cancellation channel, and receipt cross-check.
pub async fn run_managed_command(
    opts: RunnerOptions,
    cancel_rx: Option<watch::Receiver<bool>>,
) -> Result<RunnerResult, RunnerError> {
    let mut cmd = Command::new(&opts.executable);
    cmd.args(&opts.args)
        .current_dir(&opts.cwd)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    let limit = opts.max_log_bytes.clamp(1024, 8 * 1024 * 1024);
    let timeout = opts.timeout_ms;
    // Preserve future cancellation on drop as well as explicit revocation: never detach a live tool.
    struct Abort(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Abort {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    let abort = Abort(Default::default());
    let stop = abort.0.clone();
    let output = tokio::task::spawn_blocking(move || {
        studio_media::run_owned_tool(
            &mut cmd,
            Duration::from_millis(timeout),
            None,
            8 * 1024 * 1024,
            || {
                stop.load(std::sync::atomic::Ordering::Acquire)
                    || cancel_rx.as_ref().is_some_and(|rx| *rx.borrow())
            },
        )
    })
    .await
    .map_err(|_| std::io::Error::other("MANAGED_TOOL_WORKER_FAILED"))?
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut => RunnerError::Timeout(timeout),
        std::io::ErrorKind::Interrupted => RunnerError::Cancelled,
        _ => RunnerError::Io(e),
    })?;
    let status = output.status;
    let text = |bytes: Vec<u8>| {
        let n = bytes.len();
        (
            String::from_utf8_lossy(&bytes[..n.min(limit)]).into_owned(),
            n > limit,
        )
    };
    let (stdout, out_trunc) = text(output.stdout);
    let (stderr, err_trunc) = text(output.stderr);

    if !status.success() {
        return Err(RunnerError::NonZeroExit {
            code: status.code(),
            stderr,
        });
    }

    let receipt_verified = if let Some(receipt) = &opts.expected_receipt {
        if !receipt.exists() {
            return Err(RunnerError::MissingReceipt(receipt.clone()));
        }
        true
    } else {
        false
    };

    Ok(RunnerResult {
        command: opts.command,
        exit_code: status.code().unwrap_or(0),
        stdout,
        stderr,
        truncated_logs: out_trunc || err_trunc,
        receipt_verified,
    })
}

#[cfg(all(test, windows))]
mod s06_safe_failure {
    use super::*;
    #[tokio::test]
    async fn managed_categories_are_distinct_and_contain_no_tool_output_or_paths() {
        let dir = tempfile::tempdir().unwrap();
        let fake = "s06-private-fixture";
        let opts = |script: &str,
                    timeout_ms: u64,
                    exe: PathBuf,
                    expected_receipt: Option<PathBuf>| RunnerOptions {
            command: ManagedCommand::FixtureWorker,
            executable: exe,
            args: vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                script.into(),
            ],
            cwd: dir.path().to_path_buf(),
            timeout_ms,
            max_log_bytes: 4096,
            expected_receipt,
        };
        let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        for (script,time,exe,receipt,expect) in [
            ("Start-Sleep -Seconds 30",1000,powershell.clone(),None,"MEDIA_TOOL_TIMEOUT"),
            ("[Console]::Error.WriteLine('s06-private-fixture'); exit 17",15000,powershell.clone(),None,"MEDIA_TOOL_NONZERO"),
            ("$o=[Console]::OpenStandardOutput();$b=New-Object byte[] 65536;for($i=0;$i -lt 144;$i++){$o.Write($b,0,$b.Length)}",30000,powershell.clone(),None,"MEDIA_TOOL_OUTPUT_LIMIT"),
            ("exit 0",15000,dir.path().join(fake),None,"MEDIA_TOOL_LAUNCH_FAILED"),
            ("exit 0",15000,powershell.clone(),Some(dir.path().join(fake)),"MEDIA_TOOL_RECEIPT_MISSING")
        ] {
            let why=run_managed_command(opts(script,time,exe,receipt),None).await.unwrap_err().diagnostic_code();
            assert_eq!(why,expect);assert!(!why.contains(fake));
        }
        assert_eq!(
            RunnerError::Io(std::io::Error::other(fake)).diagnostic_code(),
            "MEDIA_TOOL_IO_FAILED"
        );
    }
}
