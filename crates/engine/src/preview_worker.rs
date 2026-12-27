//! One audition worker for one live authorization. No exported subtitle/receipt can be
//! created from this lane. The UI's existing per-unit IPC remains compatible.
use super::*;
#[path = "formal_worker.rs"]
pub(super) mod formal;
use std::{collections::VecDeque, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot, watch, Mutex as AsyncMutex},
    time::timeout,
};
type ResultAudio = Result<VoiceOutput, String>;
const IDLE: Duration = Duration::from_secs(600);
const DEADLINE: Duration = Duration::from_secs(900);
const FAILED: &str = "本机试听引擎未返回有效结果。请检查离线组件后再试；未生成成片。";
const MEMORY_LIMIT: usize = 32 * MIB;
struct Request {
    units: Vec<OfflineUnit>,
    reply: oneshot::Sender<ResultAudio>,
}
struct Handle<T = Request> {
    resources: PathBuf,
    data: PathBuf,
    consent: watch::Receiver<bool>,
    requests: mpsc::Sender<T>,
    stop: watch::Sender<bool>,
    done: watch::Receiver<bool>,
}
static LIVE: AsyncMutex<Option<Handle>> = AsyncMutex::const_new(None);

pub(super) async fn render(
    resources: &Path,
    data: &Path,
    voice: ActiveVoice,
    units: Vec<OfflineUnit>,
) -> ResultAudio {
    #[cfg(all(test, unix))]
    if let Ok(resolve) = TEST_ROOT.try_with(|r| *r) {
        return render_via(resources, data, voice, units, resolve).await;
    }
    render_via(resources, data, voice, units, pinned_runtime).await
}
type Resolve = fn(&Path) -> Result<(PathBuf, VerifiedPins), String>;
// Test-only, task-scoped injection. No input/environment override in production.
#[cfg(all(test, unix))]
tokio::task_local! {static TEST_ROOT: Resolve;}
async fn render_via(
    resources: &Path,
    data: &Path,
    voice: ActiveVoice,
    units: Vec<OfflineUnit>,
    resolve: Resolve,
) -> ResultAudio {
    let mut slot = LIVE.lock().await;
    if !reuse_or_retire(&mut slot, resources, data, &voice.cancellation, RETIRE_WAIT).await? {
        let (requests, rx) = mpsc::channel(1);
        let (stop, stop_rx) = watch::channel(false);
        let res = resources.to_owned();
        let app = data.to_owned();
        let consent = voice.cancellation.clone();
        let (done_tx, done) = watch::channel(false);
        let task = actor(res.clone(), app.clone(), voice, rx, stop_rx, resolve);
        tokio::spawn(async move {
            if task.await.is_ok() {
                done_tx.send_replace(true);
            }
        });
        *slot = Some(Handle {
            resources: res,
            data: app,
            consent,
            requests,
            stop,
            done,
        });
    }
    let tx = slot.as_ref().ok_or(FAILED)?.requests.clone();
    drop(slot);
    let (reply, receive) = oneshot::channel();
    tx.send(Request { units, reply })
        .await
        .map_err(|_| FAILED)?;
    receive.await.map_err(|_| FAILED)?
}

const RETIRE_WAIT: Duration = Duration::from_secs(10);
const RETIRING: &str = "上一试听进程尚未确认退出，未启动第二个模型。";
async fn reuse_or_retire<T>(
    slot: &mut Option<Handle<T>>,
    resources: &Path,
    data: &Path,
    consent: &watch::Receiver<bool>,
    wait: Duration,
) -> Result<bool, String> {
    let reuse = slot.as_ref().is_some_and(|h| {
        h.resources == resources
            && h.data == data
            && h.consent.same_channel(consent)
            && !*h.stop.borrow()
            && !h.requests.is_closed()
    });
    if !reuse {
        retire(slot, wait).await?;
    }
    Ok(reuse)
}
async fn retire<T>(slot: &mut Option<Handle<T>>, wait: Duration) -> Result<(), String> {
    let Some(h) = slot.as_mut() else {
        return Ok(());
    };
    h.stop.send_replace(true);
    // Never detach a retiring handle. An elapsed timer, cancellation of the
    // caller, or an actor failure cannot authorize a new large model.
    // watch retains completion even when sender subsequently closes.
    if !*h.done.borrow() {
        timeout(wait, h.done.wait_for(|done| *done))
            .await
            .map_err(|_| RETIRING)?
            .map_err(|_| RETIRING)?;
    }
    *slot = None;
    Ok(())
}
pub(super) async fn release_for_final() -> Result<(), String> {
    let mut slot = LIVE.lock().await;
    retire(&mut slot, RETIRE_WAIT).await
}

#[tokio::test]
#[cfg(test)]
async fn timed_out_retiring_handle_blocks_a_second_model_until_confirmed() {
    let (_grant, consent) = watch::channel(false);
    let (_other, other) = watch::channel(false);
    let (requests, _rx) = mpsc::channel(1);
    let (stop, stop_rx) = watch::channel(false);
    let (exited, done) = watch::channel(false);
    let mut slot: Option<Handle> = Some(Handle {
        resources: "old".into(),
        data: "data".into(),
        consent: consent.clone(),
        requests,
        stop,
        done,
    });
    let brief = Duration::from_millis(10);
    assert!(
        matches!(reuse_or_retire(&mut slot,Path::new("new"),Path::new("data"),&other,brief).await,Err(ref e) if e==RETIRING)
    );
    assert!(*stop_rx.borrow());
    assert!(slot.as_ref().unwrap().consent.same_channel(&consent));
    // Even a repeat from the same speaker cannot reuse a stopping worker;
    // and a course request cannot launch its separate model either.
    assert!(reuse_or_retire(
        &mut slot,
        Path::new("old"),
        Path::new("data"),
        &consent,
        brief
    )
    .await
    .is_err());
    assert!(retire(&mut slot, brief).await.is_err());
    assert!(slot.is_some());
    exited.send_replace(true);
    assert!(!reuse_or_retire(
        &mut slot,
        Path::new("new"),
        Path::new("data"),
        &other,
        brief
    )
    .await
    .unwrap());
    assert!(slot.is_none());
}
#[cfg(windows)]
fn own_process_tree(child: &Child) -> Result<std::os::windows::io::OwnedHandle, String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // SAFETY: unnamed, non-inheritable handle, owned and closed exactly once;
    // the live child handle and sized info struct outlive their respective calls.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(FAILED.into());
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
            || AssignProcessToJobObject(job.as_raw_handle(), child.raw_handle().ok_or(FAILED)?) == 0
        {
            return Err(FAILED.into());
        }
        Ok(job)
    }
}

#[derive(Default)]
struct AudioCache {
    entries: VecDeque<(String, Vec<u8>, u64)>,
    bytes: usize,
}
impl AudioCache {
    fn put(&mut self, key: String, wav: Vec<u8>, duration: u64) {
        if wav.len() > MEMORY_LIMIT {
            return;
        }
        while self.bytes + wav.len() > MEMORY_LIMIT || self.entries.len() >= 32 {
            if let Some((_, old, _)) = self.entries.pop_front() {
                self.bytes -= old.len();
            } else {
                break;
            }
        }
        self.bytes += wav.len();
        self.entries.push_back((key, wav, duration));
    }
    fn get(&mut self, key: &str) -> Option<VoiceOutput> {
        let idx = self.entries.iter().position(|e| e.0 == key)?;
        let entry = self.entries.remove(idx)?;
        let result = VoiceOutput::Preview {
            wav: entry.1.clone(),
            duration_ms: entry.2,
            needs_review: true,
        };
        self.entries.push_back(entry);
        Some(result)
    }
}
const ENROLMENT_CHANGED: &str = "本机授权参考录音或登记资料发生变化；试听进程已停止，须重新生成。";
struct EnrolledFile {
    path: PathBuf,
    handle: same_file::Handle,
    digest: String,
    #[cfg(not(windows))]
    limit: usize,
}
impl EnrolledFile {
    // Read the exact file through the handle that remains leased. Acquiring
    // both leases before checking content prevents replacing either after
    // validation on Windows, including in-place writes and delete/rename.
    fn capture(root: &Path, rel: &str, limit: usize) -> Result<(Self, Vec<u8>), String> {
        let path = root.join(rel);
        let changed = || ENROLMENT_CHANGED.to_owned();
        if path.canonicalize().map_err(|_| changed())? != path {
            return Err(changed());
        }
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(1); // FILE_SHARE_READ only
        }
        let mut file = opts.open(&path).map_err(|_| changed())?;
        let mut bytes = Vec::new();
        let meta = file.metadata().map_err(|_| changed())?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
            return Err(changed());
        }
        std::io::Read::take(&mut file, limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| changed())?;
        if bytes.len() as u64 != meta.len() {
            return Err(changed());
        }
        let handle = same_file::Handle::from_file(file).map_err(|_| changed())?;
        let digest = sha256_hex(&bytes);
        let pin = Self {
            path,
            handle,
            digest,
            #[cfg(not(windows))]
            limit,
        };
        pin.check()?;
        Ok((pin, bytes))
    }
    fn check(&self) -> Result<(), String> {
        let changed = || ENROLMENT_CHANGED.to_owned();
        let path = &self.path;
        if path.canonicalize().ok().as_ref() != Some(path)
            || same_file::Handle::from_path(path).ok().as_ref() != Some(&self.handle)
        {
            return Err(changed());
        }
        // Non-Windows targets lack mandatory file-share locks. Even an
        // unchanged file identity must have its original digest, both before
        // inference/cache lookup and after the worker returns.
        #[cfg(not(windows))]
        {
            let file = fs::File::open(path).map_err(|_| changed())?;
            let mut bytes = Vec::new();
            std::io::Read::take(file, self.limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| changed())?;
            if bytes.len() > self.limit || sha256_hex(&bytes) != self.digest {
                return Err(changed());
            }
        }
        Ok(())
    }
}
struct EnrolmentPins {
    metadata: EnrolledFile,
    reference: EnrolledFile,
}
impl EnrolmentPins {
    fn capture(work: &Path, voice: &ActiveVoice, witness: &Value) -> Result<Self, String> {
        let root = work.canonicalize().map_err(|_| ENROLMENT_CHANGED)?;
        let (metadata, sp) = EnrolledFile::capture(&root, "speaker/speaker.json", 4 * MIB)?;
        let (reference, wav) =
            EnrolledFile::capture(&root, "speaker/references/neutral.wav", 8 * MIB)?;
        let value: Value = serde_json::from_slice(&sp).map_err(|_| ENROLMENT_CHANGED)?;
        // The trusted bundled CLI's ready frame and the independent file
        // bytes must agree, not just two subsequently editable files.
        if witness["metadata_sha256"] != metadata.digest
            || witness["neutral_sha256"] != reference.digest
        {
            return Err(ENROLMENT_CHANGED.into());
        }
        validate_enrolment(&value, &wav, voice)?;
        let pins = Self {
            metadata,
            reference,
        };
        pins.check()?;
        Ok(pins)
    }
    fn check(&self) -> Result<(), String> {
        self.metadata.check()?;
        self.reference.check()
    }
}
struct Runtime {
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    enrolment: Option<EnrolmentPins>,
    scratch: tempfile::TempDir,
    root: PathBuf,
    pins: VerifiedPins,
    cache: AudioCache,
}
impl Runtime {
    fn new(
        root: PathBuf,
        pins: VerifiedPins,
        data: &Path,
        voice: &ActiveVoice,
    ) -> Result<Self, String> {
        Self::new_lane(root, pins, data, voice, false)
    }
    fn new_lane(
        root: PathBuf,
        pins: VerifiedPins,
        data: &Path,
        voice: &ActiveVoice,
        formal: bool,
    ) -> Result<Self, String> {
        if *voice.cancellation.borrow() {
            return Err(REVOKED.into());
        }
        fs::create_dir_all(data).map_err(|_| IO)?;
        let scratch = Builder::new()
            .prefix(if formal {
                ".formal-worker-"
            } else {
                ".audition-"
            })
            .tempdir_in(data)
            .map_err(|_| IO)?;
        let reference = scratch.path().join("reference.wav");
        fs::write(&reference, &voice.bytes).map_err(|_| IO)?;
        write_json(
            &scratch.path().join("recordings.json"),
            &json!({"recordings":[{
                "id":"neutral","file":strip_windows_verbatim(&reference),"text":voice.profile.reference_text,"text_confirmed":true
            }]}),
        )?;
        let mut cmd = Command::new(strip_windows_verbatim(&root.join(PYTHON)));
        cmd.args(["-I", "-B", "-X", "utf8"])
            .arg(strip_windows_verbatim(&root.join(CLI)))
            .args([
                if formal {
                    "formal-worker"
                } else {
                    "preview-worker"
                },
                "--out",
            ])
            .arg(strip_windows_verbatim(scratch.path()))
            .args(["--speaker-id", &voice.profile.id])
            .current_dir(strip_windows_verbatim(&root))
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let mut child = cmd.spawn().map_err(|_| FAILED)?;
        #[cfg(windows)]
        let job = own_process_tree(&child)?;
        let input = child.stdin.take().ok_or(FAILED)?;
        let output = BufReader::new(child.stdout.take().ok_or(FAILED)?);
        Ok(Self {
            #[cfg(windows)]
            _job: job,
            child,
            input,
            output,
            enrolment: None,
            scratch,
            root,
            pins,
            cache: AudioCache::default(),
        })
    }
    async fn shutdown(mut self) -> Result<(), String> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::{
                JobObjectBasicAccountingInformation, QueryInformationJobObject, TerminateJobObject,
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
            };
            // SAFETY: job handle is live and info is initialized with the
            // exact win32 ABI size; successful query supplies process count.
            unsafe {
                // May already be empty; query is authoritative even if terminate
                // failed. Keep KILL_ON_JOB_CLOSE as a fail-safe on abnormal drop.
                let _ = TerminateJobObject(self._job.as_raw_handle(), 1);
            }
            loop {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                    unsafe { std::mem::zeroed() };
                let ok = unsafe {
                    QueryInformationJobObject(
                        self._job.as_raw_handle(),
                        JobObjectBasicAccountingInformation,
                        (&raw mut info).cast(),
                        std::mem::size_of_val(&info) as u32,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    return Err(RETIRING.into());
                }
                if info.ActiveProcesses == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = self.child.start_kill();
        }
        self.child.wait().await.map_err(|_| RETIRING)?;
        // self is dropped before actor acknowledges completion. This closes
        // its Windows Job Object and reference leases, then removes scratch.
        Ok(())
    }

    async fn frame(&mut self) -> Result<Value, String> {
        let mut line = Vec::new();
        (&mut self.output)
            .take(8193)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| FAILED)?;
        if line.len() > 8192 || line.last() != Some(&b'\n') {
            return Err(FAILED.into());
        }
        let v: Value = serde_json::from_slice(&line).map_err(|_| FAILED)?;
        if v["v"] != 1 {
            return Err(FAILED.into());
        }
        Ok(v)
    }
    async fn run(
        &mut self,
        voice: &ActiveVoice,
        units: &[OfflineUnit],
        key: &str,
        data: &Path,
    ) -> ResultAudio {
        if self.enrolment.is_none() {
            // The subprocess may not spawn ffmpeg until it is bound to our job.
            self.input
                .write_all(b"START-AUDITION-V1\n")
                .await
                .map_err(|_| FAILED)?;
            self.input.flush().await.map_err(|_| FAILED)?;
            let report = self.frame().await?;
            check_selftest(&report["ready"].to_string(), &self.root)?;
            self.enrolment = Some(EnrolmentPins::capture(
                self.scratch.path(),
                voice,
                &report["enrolment"],
            )?);
            // The normalized reference and transcript are still needed by the
            // checked engine; the redundant private source copy is not.
            fs::remove_file(self.scratch.path().join("reference.wav")).map_err(|_| IO)?;
            fs::remove_file(self.scratch.path().join("recordings.json")).map_err(|_| IO)?;
        }
        self.pins.check_paths(&self.root)?;
        self.enrolment.as_ref().ok_or(ENROLMENT_CHANGED)?.check()?;
        let plan = json!({"title":"本机试听","units":units});
        if let Some(v) = self.cache.get(key) {
            return Ok(v);
        }
        if let Some(v) = voice.cache.lock().map_err(|_| REVOKED)?.get(key) {
            return Ok(v);
        }
        let job = Builder::new()
            .prefix("unit-")
            .tempdir_in(self.scratch.path())
            .map_err(|_| IO)?;
        let name = job.path().file_name().and_then(|s| s.to_str()).ok_or(IO)?;
        write_json(&job.path().join("script.json"), &plan)?;
        let request = format!("{}\n", json!({"v":1,"job":name}));
        self.input
            .write_all(request.as_bytes())
            .await
            .map_err(|_| FAILED)?;
        self.input.flush().await.map_err(|_| FAILED)?;
        let result = self.frame().await?;
        if result["job"] != name
            || result["kind"] != "audition_only"
            || read_json(job.path(), "script.json")? != plan
        {
            return Err(BAD_RECEIPT.into());
        }
        self.enrolment.as_ref().ok_or(ENROLMENT_CHANGED)?.check()?;
        let out = job.path().join("session");
        let mut samples = Vec::new();
        let mut rate = 0;
        for unit in units {
            let id = &unit.id;
            if out.join(format!("subtitle/{id}.json")).exists() {
                return Err(BAD_RECEIPT.into());
            }
            let audio = read_output(&out, &format!("voice/{id}.wav"), 32 * MIB)?;
            let receipt = read_json(&out, &format!("voice/{id}.json"))?;
            let pcm = decode_pcm16(&audio).map_err(|_| BAD_RECEIPT)?;
            if pcm.channels != 1
                || (rate != 0 && rate != pcm.rate)
                || receipt["rate"] != pcm.rate
                || receipt["speaker_id"] != voice.profile.id
                || receipt["sha256"] != sha256_hex(&audio)
                || receipt["reference"] != "neutral"
                || receipt["model_hash"] != json!([T2S, VITS])
                || receipt["request"]["text"] != unit.tts_input
                || receipt["request"]["speed_factor"].as_f64() != Some(unit.speed)
            {
                return Err(BAD_RECEIPT.into());
            }
            rate = pcm.rate;
            let gap = (unit.pause_after * f64::from(rate)).round() as usize * 2;
            if samples.len() + pcm.data.len() + gap > 32 * MIB {
                return Err("试听过长，请拆分讲稿。".into());
            }
            samples.extend_from_slice(pcm.data);
            samples.resize(samples.len() + gap, 0);
        }
        let wav = mono_wave(rate, &samples).map_err(|_| BAD_RECEIPT)?;
        let duration_ms = decode_pcm16(&wav).map_err(|_| BAD_RECEIPT)?.duration_ms();
        self.enrolment.as_ref().ok_or(ENROLMENT_CHANGED)?.check()?;
        self.pins.check_paths(&self.root)?;
        if let Ok(mut cache) = voice.cache.lock() {
            cache.put(data, key, &wav);
        }
        self.cache.put(key.to_owned(), wav.clone(), duration_ms);
        Ok(VoiceOutput::Preview {
            wav,
            duration_ms,
            needs_review: true,
        })
    }
}
async fn invalid(rx: &mut watch::Receiver<bool>) {
    if !*rx.borrow() {
        let _ = rx.changed().await;
    }
}
async fn actor(
    resources: PathBuf,
    data: PathBuf,
    voice: ActiveVoice,
    mut rx: mpsc::Receiver<Request>,
    mut stop: watch::Receiver<bool>,
    resolve: Resolve,
) -> Result<(), String> {
    let mut consent = voice.cancellation.clone();
    let mut runtime: Option<Runtime> = None;
    loop {
        let r = tokio::select! {biased;
            _=invalid(&mut consent)=>break, _=invalid(&mut stop)=>break,
            r=timeout(IDLE,rx.recv())=>match r{Ok(Some(r))=>r,_=>break},
        };
        let result = tokio::select! {biased;
            _=invalid(&mut consent)=>Err(REVOKED.into()), _=invalid(&mut stop)=>Err(REVOKED.into()),
            v=timeout(DEADLINE,async {
                let key=crate::audition_cache::key(&((PINNED,crate::runtime_inventory::version_key()),&voice.profile.id,voice.profile.speaker_rev,
                    &voice.profile.reference_audio_sha256,&voice.profile.reference_text,&r.units))?;
                if runtime.is_none(){
                    let res=resources.clone();
                    let (root,pins)=tokio::task::spawn_blocking(move||resolve(&res)).await.map_err(|_|IO)??;
                    if let Some(v)=voice.cache.lock().map_err(|_|REVOKED)?.get(&key){return Ok(v);}
                    runtime=Some(Runtime::new(root,pins,&data,&voice)?);
                }
                runtime.as_mut().ok_or(FAILED)?.run(&voice,&r.units,&key,&data).await
            })=>v.unwrap_or_else(|_|Err("本机试听超时；本次工作进程已停止。".into())),
        };
        let failed = result.is_err();
        if failed {
            rx.close();
            if let Ok(mut cache) = voice.cache.lock() {
                cache.clear();
            }
        }
        let _ = r.reply.send(result);
        if failed {
            break;
        }
    }
    if let Some(rt) = runtime {
        rt.shutdown().await?;
    }
    Ok(())
}
#[cfg(all(test, windows))]
#[test]
fn windows_reference_lease_blocks_write_and_rename() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let p = root.join("synthetic.dat");
    fs::write(&p, b"fixture").unwrap();
    let (lease, bytes) = EnrolledFile::capture(&root, "synthetic.dat", 20).unwrap();
    assert_eq!(bytes, b"fixture");
    assert!(fs::write(&p, b"tampered").is_err());
    assert!(fs::rename(&p, root.join("swapped.dat")).is_err());
    assert!(fs::remove_file(&p).is_err());
    assert!(lease.check().is_ok());
    drop(lease);
    assert!(fs::write(&p, b"changed after release").is_ok());
}
#[cfg(all(test, unix))]
mod checks {
    use super::*;
    use crate::LegacySpeakerInput;
    use std::os::unix::fs::PermissionsExt;

    // Production defaults to pinned_runtime. Substitute ONLY the approved root
    // in this test: its interpreter drives the actual Python CLI and guard with
    // an instrumented mock model. Production has no alternate runtime option.
    fn fixture(root: &Path) -> Result<(PathBuf, VerifiedPins), String> {
        assert!(root.join("SYNTHETIC_FIXTURE_ONLY").is_file());
        Ok((root.to_owned(), VerifiedPins { files: Vec::new() }))
    }
    fn count(root: &Path, name: &str) -> usize {
        fs::read_to_string(root.join("counts"))
            .unwrap_or_default()
            .lines()
            .filter(|l| *l == name)
            .count()
    }
    async fn render_one(
        root: &Path,
        data: &Path,
        reg: &Mutex<SpeakerRegistry>,
        id: &str,
        text: &str,
        speed: f64,
    ) -> ResultAudio {
        TEST_ROOT
            .scope(
                fixture,
                synthesize(
                    root,
                    data,
                    reg,
                    VoiceRequest {
                        speaker_id: id,
                        speaker_rev: 1,
                        script: text,
                        glossary: "",
                        speed,
                        mode: VoiceMode::Preview,
                    },
                ),
            )
            .await
    }
    #[tokio::test]
    #[ignore = "explicit Linux cloud integration needs python3 and numpy; uses no trained model"]
    async fn real_preview_lane_three_segments_replay_revocation_and_restart() {
        let _serial = super::super::TEST_SERIAL.lock().await;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("中文 synthetic-runtime");
        let data = tmp.path().join("data");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sources = repo.join("engines/TrainingVoiceOffline");
        for d in [
            "app",
            "runtime/python",
            "runtime/ffmpeg/bin",
            "runtime/GPT-SoVITS",
            "runtime/asr_models",
            "runtime/nltk_data",
            "skill/training-voice-producer/scripts",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("SYNTHETIC_FIXTURE_ONLY"), b"test").unwrap();
        fs::write(root.join("runtime/ffmpeg/bin/ffmpeg.exe"), b"test").unwrap();
        for f in [CLI, "app/speech_engine.py", GUARD] {
            fs::copy(sources.join(f), root.join(f)).unwrap();
        }
        fs::copy(
            repo.join("scripts/fixture_preview_runtime.py"),
            root.join(PYTHON),
        )
        .unwrap();
        fs::set_permissions(root.join(PYTHON), fs::Permissions::from_mode(0o755)).unwrap();
        let mut reg = SpeakerRegistry::default();
        for id in ["fixture_a", "fixture_b"] {
            let pcm = (0..(32000 * 4))
                .flat_map(|i| (if i % 40 < 20 { 2000i16 } else { -2000i16 }).to_le_bytes())
                .collect::<Vec<_>>();
            reg.import_with_attestation(
                LegacySpeakerInput {
                    id: id.into(),
                    display_name: id.into(),
                    external_authorized_flag: false,
                    reference_text: "虚构参考句".into(),
                    reference_audio_bytes: mono_wave(32000, &pcm).unwrap(),
                },
                true,
                "tester",
            )
            .unwrap();
        }
        let reg = std::sync::Arc::new(Mutex::new(reg));
        // Course passes VoiceMode::Preview internally. It must not accept this audition-only mock.
        let blocked = TEST_ROOT
            .scope(
                fixture,
                synthesize_course_unit(
                    &root,
                    &data,
                    &reg,
                    VoiceRequest {
                        speaker_id: "fixture_a",
                        speaker_rev: 1,
                        script: "原文。",
                        glossary: "",
                        speed: 1.,
                        mode: VoiceMode::Preview,
                    },
                    CourseVoiceControls {
                        cache_scope:
                            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        subtitle_text: "原文。",
                        temperature: 0.6,
                        seed: 7,
                        critical_phrases: &[],
                        protected_terms: &[],
                        review_binding: None,
                    },
                ),
            )
            .await;
        assert!(blocked.is_err());
        assert_eq!(count(&root, "selftest"), 0);
        for text in [
            "第一句。",
            "第二句。",
            "第三句。",
            "第一句。",
            "第二句。",
            "第三句。",
        ] {
            let out = render_one(&root, &data, &reg, "fixture_a", text, 1.)
                .await
                .unwrap();
            assert!(
                matches!(out,VoiceOutput::Preview{needs_review:true,duration_ms,..} if duration_ms>300)
            );
        }
        assert_eq!(
            (
                count(&root, "selftest"),
                count(&root, "enrol"),
                count(&root, "TTS_load"),
                count(&root, "model_hash"),
                count(&root, "inference"),
                count(&root, "ASR_UNEXPECTED")
            ),
            (1, 1, 1, 2, 3, 0)
        );
        println!("Three segments + replay: one worker/self-test/enrol/model load; two weight reads; three inferences; zero ASR.");
        let scratch = fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".audition-")
            })
            .unwrap();
        let wav = scratch.join("speaker/references/neutral.wav");
        let profile = scratch.join("speaker/speaker.json");
        let changed_pcm = (0..32000 * 4)
            .flat_map(|i| (if i % 40 < 20 { 3000i16 } else { -3000i16 }).to_le_bytes())
            .collect::<Vec<_>>();
        let changed_wave = mono_wave(32000, &changed_pcm).unwrap();
        // Preserve source_sha256, prompt, duration, and identity; forge the
        // normalized wav and its self-reported hash together.
        fs::write(&wav, &changed_wave).unwrap();
        let mut forged: Value = read_json(&scratch, "speaker/speaker.json").unwrap();
        forged["references"]["neutral"]["sha256"] = json!(sha256_hex(&changed_wave));
        write_json(&profile, &forged).unwrap();
        let voice = reg.lock().unwrap().snapshot("fixture_a", 1).unwrap();
        assert!(
            check_enrolment(&scratch, &voice).is_ok(),
            "old self-consistency check accepted this forged pair"
        );
        let rejected = render_one(&root, &data, &reg, "fixture_a", "第一句。", 1.).await;
        assert!(matches!(rejected,Err(ref e) if e==ENROLMENT_CHANGED));
        assert_eq!(
            count(&root, "inference"),
            3,
            "rejected before cache return or inference"
        );
        // Fresh request must use newly enrolled original, not the corrupted
        // session or any wrong cache, and the old worker scratch is removed.
        render_one(&root, &data, &reg, "fixture_a", "第一句。", 1.)
            .await
            .unwrap();
        assert!(!scratch.exists());
        assert_eq!(count(&root, "selftest"), 2);
        assert_eq!(count(&root, "inference"), 4);
        println!("Forged reference + metadata (same file identities, matching forged hash) rejected before cached replay; original re-enrolled.");
        // Speed is semantic input; errors cannot produce fake output or poison a fresh worker.
        render_one(&root, &data, &reg, "fixture_a", "第一句。", 1.15)
            .await
            .unwrap();
        assert_eq!(count(&root, "inference"), 5);
        assert!(render_one(&root, &data, &reg, "fixture_a", "崩溃。", 1.)
            .await
            .is_err());
        render_one(&root, &data, &reg, "fixture_a", "重新开始。", 1.)
            .await
            .unwrap();
        assert_eq!(count(&root, "selftest"), 3);
        let waiting = tokio::spawn({
            let root = root.clone();
            let data = data.clone();
            let reg = reg.clone();
            async move { render_one(&root, &data, &reg, "fixture_a", "阻塞。", 1.).await }
        });
        timeout(Duration::from_secs(10), async {
            while count(&root, "inference") < 8 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        reg.lock().unwrap().revoke("fixture_a").unwrap();
        assert!(timeout(Duration::from_secs(3), waiting)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert!(reg.lock().unwrap().snapshot("fixture_a", 1).is_err());
        timeout(Duration::from_secs(4), async {
            while fs::read_dir(&data).unwrap().count() != 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        render_one(&root, &data, &reg, "fixture_b", "第一句。", 1.)
            .await
            .unwrap();
        assert_eq!(count(&root, "selftest"), 4);
        reg.lock().unwrap().revoke("fixture_b").unwrap();
    }
    #[test]
    fn plan_keys_and_cache_respect_scope() {
        let mut buf = AudioCache::default();
        for i in 0..36 {
            buf.put(i.to_string(), vec![i; 2], 1)
        }
        assert_eq!(buf.entries.len(), 32);
        assert!(buf.get("0").is_none());
        let key = |id: &str, rev: u32, text: &str, speed: f64| {
            crate::audition_cache::key(&(PINNED, id, rev, "refhash", "reference text", text, speed))
                .unwrap()
        };
        let a = key("a", 1, "甲", 1.0);
        for b in [
            key("b", 1, "甲", 1.0),
            key("a", 2, "甲", 1.0),
            key("a", 1, "乙", 1.0),
            key("a", 1, "甲", 1.2),
        ] {
            assert_ne!(a, b);
        }
    }
}
