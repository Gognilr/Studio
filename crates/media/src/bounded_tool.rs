//! Native media subcommands: deadline includes pipe drain. Ownership attaches before
//! Windows executes the first user-mode instruction. No name lookup or globally supplied PID.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{
    io::{self, Read, Write},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};
const CAP: usize = 8 * 1024 * 1024;
fn drain(mut r: impl Read, overflow: &AtomicBool, cap: usize) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    let mut block = [0u8; 8192];
    loop {
        let n = r.read(&mut block)?;
        if n == 0 {
            return Ok(v);
        }
        // Never truncate a QC diagnostic and then report a pass (e.g. black-frame markers).
        if n > cap.saturating_sub(v.len()) {
            overflow.store(true, Ordering::Release);
            return Err(io::Error::other("MEDIA_TOOL_OUTPUT_LIMIT"));
        }
        v.extend_from_slice(&block[..n]);
    }
}
#[cfg(windows)]
mod owner {
    use super::*;
    use std::os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    };
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD,
                THREADENTRY32,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
                SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Threading::{
                OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
            },
        },
    };
    pub fn configure(c: &mut Command) {
        c.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }
    pub struct Tree(#[allow(dead_code)] OwnedHandle);
    impl Tree {
        pub fn attach(child: &Child) -> io::Result<Self> {
            unsafe {
                let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if raw.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(raw);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    raw,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    std::mem::size_of_val(&info) as u32,
                ) == 0
                    || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
                if snap == INVALID_HANDLE_VALUE {
                    return Err(io::Error::last_os_error());
                }
                let _snapshot = OwnedHandle::from_raw_handle(snap);
                let mut entry: THREADENTRY32 = std::mem::zeroed();
                entry.dwSize = std::mem::size_of_val(&entry) as u32;
                let mut ok = Thread32First(snap, &mut entry);
                while ok != 0 {
                    if entry.th32OwnerProcessID == child.id() {
                        let t = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                        if t.is_null() {
                            return Err(io::Error::last_os_error());
                        }
                        let _thread = OwnedHandle::from_raw_handle(t);
                        if ResumeThread(t) != 1 {
                            return Err(io::Error::other("MEDIA_TOOL_RESUME_FAILED"));
                        }
                        return Ok(Tree(job));
                    }
                    entry.dwSize = std::mem::size_of_val(&entry) as u32;
                    ok = Thread32Next(snap, &mut entry);
                }
                Err(io::Error::other("MEDIA_TOOL_THREAD_MISSING"))
            }
        }
    }
}
#[cfg(unix)]
mod owner {
    use super::*;
    use std::os::unix::process::CommandExt;
    pub fn configure(c: &mut Command) {
        c.process_group(0);
    }
    pub struct Tree(i32);
    impl Tree {
        pub fn attach(c: &Child) -> io::Result<Self> {
            Ok(Tree(i32::try_from(c.id()).map_err(io::Error::other)?))
        }
    }
    impl Tree {
        pub fn terminate(&self) {
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            unsafe {
                kill(-self.0, 9);
            }
        }
    }
}
thread_local! { static CANCEL: std::cell::RefCell<Option<Box<dyn Fn()->bool>>>=const{std::cell::RefCell::new(None)}; }
pub struct CancellationScope(Option<Box<dyn Fn() -> bool>>);
impl Drop for CancellationScope {
    fn drop(&mut self) {
        CANCEL.with(|c| {
            c.replace(self.0.take());
        });
    }
}
pub fn cancellation_scope(test: impl Fn() -> bool + 'static) -> CancellationScope {
    CancellationScope(CANCEL.with(|c| c.replace(Some(Box::new(test)))))
}
pub(crate) fn output(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    run_owned_tool(command, timeout, None, CAP, || false)
}
/// Only Rust-native callers construct the allowlisted command. Not a WebView/IPC command.
pub fn run_owned_tool(
    command: &mut Command,
    timeout: Duration,
    input: Option<Vec<u8>>,
    stdout_cap: usize,
    cancel: impl Fn() -> bool,
) -> io::Result<Output> {
    let start = Instant::now();
    owner::configure(command);
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| io::Error::other("MEDIA_TOOL_LAUNCH_FAILED"))?;
    let tree = match owner::Tree::attach(&child) {
        Ok(t) => t,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let writer = input.map(|bytes| {
        let mut pipe = child.stdin.take().expect("piped stdin");
        std::thread::spawn(move || pipe.write_all(&bytes))
    });
    let out = child.stdout.take().expect("piped stdout");
    let err = child.stderr.take().expect("piped stderr");
    let over = Arc::new(AtomicBool::new(false));
    let a = over.clone();
    let b = over.clone();
    let out = std::thread::spawn(move || drain(out, &a, stdout_cap.min(16 * 1024 * 1024)));
    let err = std::thread::spawn(move || drain(err, &b, CAP));
    let mut status = None;
    let result = loop {
        if cancel() || CANCEL.with(|c| c.borrow().as_ref().is_some_and(|f| f())) {
            break Err(io::Error::new(io::ErrorKind::Interrupted, "CANCELLED"));
        }
        if over.load(Ordering::Acquire) {
            break Err(io::Error::other("MEDIA_TOOL_OUTPUT_LIMIT"));
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(s) => status = s,
                Err(e) => break Err(e),
            }
        }
        if status.is_some()
            && out.is_finished()
            && err.is_finished()
            && writer.as_ref().is_none_or(|t| t.is_finished())
        {
            break Ok(());
        }
        if start.elapsed() >= timeout {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "MEDIA_TOOL_TIMEOUT",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    #[cfg(unix)]
    if result.is_err() {
        tree.terminate();
    }
    #[cfg(windows)]
    drop(tree);
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result?;
    if let Some(t) = writer {
        t.join()
            .map_err(|_| io::Error::other("MEDIA_TOOL_INPUT_FAILED"))??;
    }
    let stdout = out
        .join()
        .map_err(|_| io::Error::other("MEDIA_TOOL_PIPE_FAILED"))??;
    let stderr = err
        .join()
        .map_err(|_| io::Error::other("MEDIA_TOOL_PIPE_FAILED"))??;
    Ok(Output {
        status: status.expect("finished successfully"),
        stdout,
        stderr,
    })
}
#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn drain_and_timeout_belong_to_one_group() {
        let out = output(
            Command::new("sh").args(["-c", "head -c 131072 /dev/zero"]),
            Duration::from_secs(3),
        )
        .unwrap();
        assert_eq!(out.stdout.len(), 131072);
        let mut neighbor = Command::new("sleep").arg("7").spawn().unwrap();
        let start = Instant::now();
        let error = output(
            Command::new("sh").args(["-c", "sleep 8 & wait"]),
            Duration::from_millis(120),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(neighbor.try_wait().unwrap().is_none());
        neighbor.kill().unwrap();
        neighbor.wait().unwrap();
    }
}

#[cfg(all(windows, test))]
mod windows_tests {
    use super::*;
    fn ps(script: &str) -> Command {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        c
    }
    #[test]
    fn owned_tree_fixture() {
        let Some(mode) = std::env::var_os("STUDIO_S06_FIXTURE_MODE") else {
            return;
        };
        if mode == "parent" {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "bounded_tool::windows_tests::owned_tree_fixture",
                    "--nocapture",
                ])
                .env("STUDIO_S06_FIXTURE_MODE", "child")
                .spawn()
                .unwrap();
            std::fs::write(
                std::env::var_os("STUDIO_FAKE_PID").unwrap(),
                child.id().to_string(),
            )
            .unwrap();
            std::thread::sleep(Duration::from_secs(60));
            let _ = child.wait();
        } else {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    #[test]
    fn timeout_reaps_own_descendant_not_same_named_neighbor() {
        let d = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let fixture = [
            "--exact",
            "bounded_tool::windows_tests::owned_tree_fixture",
            "--nocapture",
        ];
        let mut neighbor = Command::new(&exe)
            .args(fixture)
            .env("STUDIO_S06_FIXTURE_MODE", "child")
            .spawn()
            .unwrap();
        let mut c = Command::new(exe);
        let f = d.path().join("fixture.pid");
        c.args(fixture)
            .env("STUDIO_S06_FIXTURE_MODE", "parent")
            .env("STUDIO_FAKE_PID", &f);
        let result = output(&mut c, Duration::from_secs(6));
        let alive = neighbor.try_wait().unwrap().is_none();
        let _ = neighbor.kill();
        let _ = neighbor.wait();
        assert!(alive);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        let id = std::fs::read_to_string(f).unwrap().parse::<u32>().unwrap();
        let out = ps(&format!(
            "if(Get-Process -Id {id} -ErrorAction SilentlyContinue){{exit 5}};exit 0"
        ))
        .status()
        .unwrap();
        assert!(out.success());
    }
    #[test]
    fn output_flood_cancel_and_normal_slow_complete() {
        let flood=output(&mut ps("$o=[Console]::OpenStandardOutput();$b=New-Object byte[] 65536;for($i=0;$i -lt 144;$i++){$o.Write($b,0,$b.Length)}"),Duration::from_secs(20)).unwrap_err();
        assert!(flood.to_string().contains("MEDIA_TOOL_OUTPUT_LIMIT"));
        let done = output(
            &mut ps("Start-Sleep -Milliseconds 100;Write-Output ok"),
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(done.status.success());
        let _guard = cancellation_scope(|| true);
        assert_eq!(
            output(&mut ps("Start-Sleep -Seconds 60"), Duration::from_secs(10))
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }
}
