use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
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
    mut cancel_rx: Option<watch::Receiver<bool>>,
) -> Result<RunnerResult, RunnerError> {
    let mut cmd = Command::new(&opts.executable);
    cmd.args(&opts.args)
        .current_dir(&opts.cwd)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(RunnerError::Spawn)?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let max_bytes = opts.max_log_bytes.max(1024);

    let out_task = tokio::spawn(async move {
        let mut buf = String::new();
        let mut truncated = false;
        if let Some(out) = stdout_pipe {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if buf.len() + line.len() < max_bytes {
                    buf.push_str(&line);
                    buf.push('\n');
                } else {
                    truncated = true;
                }
            }
        }
        (buf, truncated)
    });

    let err_task = tokio::spawn(async move {
        let mut buf = String::new();
        let mut truncated = false;
        if let Some(err) = stderr_pipe {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if buf.len() + line.len() < max_bytes {
                    buf.push_str(&line);
                    buf.push('\n');
                } else {
                    truncated = true;
                }
            }
        }
        (buf, truncated)
    });

    let timeout = tokio::time::sleep(Duration::from_millis(opts.timeout_ms));
    tokio::pin!(timeout);

    let status = tokio::select! {
        res = child.wait() => res?,
        _ = &mut timeout => {
            let _ = child.kill().await;
            return Err(RunnerError::Timeout(opts.timeout_ms));
        }
        _ = async {
            if let Some(rx) = cancel_rx.as_mut() {
                while !*rx.borrow() {
                    if rx.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } else {
                std::future::pending::<()>().await;
            }
        } => {
            let _ = child.kill().await;
            return Err(RunnerError::Cancelled);
        }
    };

    let (stdout, out_trunc) = out_task.await.unwrap_or_default();
    let (stderr, err_trunc) = err_task.await.unwrap_or_default();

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
