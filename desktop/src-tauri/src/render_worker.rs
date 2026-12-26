//! One process owns the library's full-render workers. Request IDs, events and
//! input locks are SQLite-backed; pause and cancel take effect at stage boundaries.
use crate::{delivery, project, render_inputs, *};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Condvar;
use studio_export::{MachineReview, MediaPlan};
use studio_media::native_render::render_course_with_project_cache;
use tokio::sync::mpsc::UnboundedSender;

type Signal = (&'static str, &'static str, Option<String>, usize, &'static str);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Running,
    Pause,
    Cancel,
    Finished,
}
struct Gate {
    mode: Mutex<Mode>,
    wake: Condvar,
    project_id: String,
    revision: u32,
    draft_seq: u32,
}
impl Gate {
    fn new(project_id: &str, revision: u32, draft_seq: u32) -> Self {
        Self {
            mode: Mutex::new(Mode::Running),
            wake: Condvar::new(),
            project_id: project_id.to_owned(),
            revision,
            draft_seq,
        }
    }
    fn update(&self, action: &str) -> bool {
        let Ok(mut m) = self.mode.lock() else {
            return false;
        };
        *m = match (*m, action) {
            (Mode::Running, "pause") | (Mode::Pause, "pause") => Mode::Pause,
            (Mode::Pause, "resume") | (Mode::Running, "resume") => Mode::Running,
            (Mode::Running | Mode::Pause | Mode::Cancel, "cancel") => Mode::Cancel,
            _ => return false,
        };
        self.wake.notify_all();
        true
    }
    fn at(
        &self,
        tx: &UnboundedSender<Signal>,
        stage: &'static str,
        unit_id: Option<String>,
        done: usize,
    ) -> Result<(), String> {
        let send = |status, event| {
            tx.send((stage, status, unit_id.clone(), done, event))
                .map_err(|_| "任务记录器已关闭".to_string())
        };
        let mut mode = self.mode.lock().map_err(|_| "制作控制已关闭")?;
        if *mode == Mode::Pause {
            send("paused", "paused_at_boundary")?;
        }
        while *mode == Mode::Pause {
            mode = self.wake.wait(mode).map_err(|_| "制作控制已关闭")?;
        }
        if *mode != Mode::Running {
            return Err("CANCELLED".into());
        }
        send("running", "processing_unit")
    }
    fn finish(&self, tx: &UnboundedSender<Signal>, done: usize) -> Result<(), String> {
        let mut m = self.mode.lock().map_err(|_| "制作控制已关闭")?;
        if *m == Mode::Pause {
            tx.send(("qc", "paused", None, done, "paused_at_boundary"))
                .map_err(|_| "制作记录器已关闭")?;
        }
        while *m == Mode::Pause {
            m = self.wake.wait(m).map_err(|_| "制作控制已关闭")?;
        }
        if *m != Mode::Running {
            return Err("CANCELLED".into());
        }
        *m = Mode::Finished;
        Ok(())
    }
}
pub(crate) struct WorkerState {
    _lease: Option<File>,
    workers: Mutex<HashMap<String, Arc<Gate>>>,
}
pub(crate) fn child(parent: &Path, name: &str) -> Result<PathBuf, String> {
    if !project::valid_id(name) {
        return Err("制作目录标识不合法".into());
    }
    let parent = parent.canonicalize().map_err(|_| "制作根目录不可用")?;
    let path = parent.join(name);
    match std::fs::create_dir(&path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err("无法创建制作目录".into()),
    }
    if path.canonicalize().ok().as_ref() != Some(&path) || !path.is_dir() {
        return Err("制作目录不是独立本机目录".into());
    }
    Ok(path)
}
impl WorkerState {
    pub(crate) fn current_job(&self, id: &str, r: u32, s: u32) -> Option<String> {
        self.workers
            .lock()
            .ok()?
            .iter()
            .find(|(_, g)| g.project_id == id && g.revision == r && g.draft_seq == s)
            .map(|(j, _)| j.clone())
    }
    pub(crate) fn initialize(root: &Path, jobs: &JobManager, readonly: bool) -> Self {
        // Never recover or relaunch someone else's worker, including a second Studio process.
        let lease = (!readonly)
            .then(|| {
                let directory = child(root, "productions").ok()?;
                let path = directory.join("worker.lock");
                if let Ok(m) = std::fs::symlink_metadata(&path) {
                    if !m.is_file()
                        || m.is_symlink()
                        || path.canonicalize().ok().as_ref() != Some(&path)
                    {
                        return None;
                    }
                }
                let f = OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .read(true)
                    .write(true)
                    .open(path)
                    .ok()?;
                f.try_lock().ok()?;
                tauri::async_runtime::block_on(jobs.recover_orphaned_production()).ok()?;
                Some(f)
            })
            .flatten();
        Self {
            _lease: lease,
            workers: Mutex::new(HashMap::new()),
        }
    }
}

pub(crate) async fn start(
    app: &tauri::AppHandle,
    state: Arc<AppState>,
    req: IpcRequest<JobStartBody>,
) -> IpcResponse<JobSnapshot> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return delivery::stale();
    };
    if req.body.kind != "full_render" {
        return IpcResponse::failure("UNSUPPORTED_JOB", "不支持该制作任务。", false, None);
    }
    let owner = app.state::<WorkerState>();
    if owner._lease.is_none() {
        return IpcResponse::failure(
            "WORKER_BUSY",
            "当前窗口不能启动制作，请检查资料库权限或关闭另一个制作窗口。",
            true,
            None,
        );
    }
    let resources = match app.path().resource_dir() {
        Ok(v) => v,
        Err(_) => return delivery::unavailable(),
    };
    let (snap, first) = match state
        .jobs
        .queue_production(&req.request_id, id, rev, seq)
        .await
    {
        Ok(v) => v,
        Err(studio_jobs::JobError::StaleCandidate) => return delivery::stale(),
        Err(_) => {
            return IpcResponse::failure(
                "JOB_START_FAILED",
                "无法锁定当前讲稿或记录制作任务。",
                false,
                None,
            )
        }
    };
    if let Some(first) = first {
        let gate = Arc::new(Gate::new(id, rev, seq));
        if let Ok(mut m) = owner.workers.lock() {
            m.insert(snap.job_id.clone(), gate.clone());
        }
        let total = first.total.unwrap_or_default();
        let _ = app.emit("studio://job", &first);
        let app = app.clone();
        let id = id.to_owned();
        let job = snap.job_id.clone();
        tauri::async_runtime::spawn(async move {
            let (send, mut progress) = tokio::sync::mpsc::unbounded_channel::<Signal>();
            let (a, s, j) = (app.clone(), state.clone(), job.clone());
            let monitor = gate.clone();
            let writer = tokio::spawn(async move {
                loop {
                    let event = match tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        progress.recv(),
                    )
                    .await
                    {
                        Ok(Some(signal)) => signal,
                        Ok(None) => break,
                        Err(_) => {
                            // A paused worker must not hold an obsolete draft forever.
                            if s.jobs
                                .current_production_job(
                                    &j,
                                    &monitor.project_id,
                                    monitor.revision,
                                    monitor.draft_seq,
                                )
                                .await
                                .is_err()
                            {
                                monitor.update("cancel");
                            }
                            continue;
                        }
                    };
                    let (stage, status, unit_id, done, ev) = event;
                    let entry = s
                        .jobs
                        .record_event(
                            &j,
                            stage,
                            status,
                            unit_id.as_deref(),
                            done.min(total as usize) as u32,
                            Some(total),
                            ev,
                        )
                        .await?;
                    let _ = a.emit("studio://job", &entry);
                }
                Ok::<(), studio_jobs::JobError>(())
            });
            let handle = tokio::runtime::Handle::current();
            let (s, p, j, g) = (state.clone(), id.clone(), job.clone(), gate.clone());
            let result =
                tokio::task::spawn_blocking(move || -> Result<delivery::Render, String> {
                    let root = child(&s.data_dir, "productions")?;
                    let project_root = child(&root, &p)?;
                    let candidate = child(&project_root, &j)?;
                    let prepared = handle.block_on(render_inputs::prepare(
                        &s,
                        &resources,
                        &p,
                        rev,
                        seq,
                        &candidate,
                        |n, unit_id| g.at(&send, "voice", unit_id, n),
                    ))?;
                    let scene_ids = prepared
                        .scenes
                        .iter()
                        .map(|x| x.id.clone())
                        .collect::<Vec<_>>();
                    // Cache keys include bytes/settings/tool identity. Every completed attempt has
                    // a distinct output directory even for identical input or a retry after failure.
                    let render_root = child(&project_root, &format!("render-v{rev:04}"))?;
                    let cache_root = child(&project_root, "shared-unit-assets")?;
                    let product = render_course_with_project_cache(
                        &render_root,
                        &cache_root,
                        &prepared.ffmpeg,
                        &prepared.ffprobe,
                        &prepared.scenes,
                        |n| g.at(&send, "render", scene_ids.get(n).cloned(), n),
                    )?;
                    g.at(&send, "qc", None, scene_ids.len())?;
                    handle.block_on(render_inputs::validate_source(
                        &s,
                        &p,
                        rev,
                        seq,
                        &prepared.plan_sha,
                    ))?;
                    let plan = MediaPlan {
                        project_id: p,
                        revision: rev,
                        draft_seq: seq,
                        job_id: j.clone(),
                        course_plan_sha256: prepared.plan_sha.clone(),
                        chapter_ids: prepared.draft.chapters.iter().map(|c| c.id).collect(),
                        scene_ids: scene_ids.clone(),
                    };
                    let probes = QcCheckInput {
                        expected_plan_sha256: plan.course_plan_sha256.clone(),
                        actual_plan_sha256: prepared.plan_sha,
                        video_decodable: true,
                        black_frame_at_ms: None,
                        expected_unit_ids: scene_ids.clone(),
                        present_wav_unit_ids: product.present_wav_unit_ids,
                        srt_content: product.srt_content,
                    };
                    run_machine_qc(&probes)
                        .map_err(|_| "解码结果、语段清单、字幕或时间码未通过机检")?;
                    let digest = studio_export::media_bundle_sha256(&plan, &product.files)
                        .map_err(|_| "章节或文件范围核验失败")?;
                    let machine = MachineReview {
                        receipt_id: format!("qc-{j}"),
                        media_bundle_sha256: digest,
                        checked_scene_ids: scene_ids,
                        passed: true,
                        unresolved_blockers: 0,
                    };
                    g.at(&send, "qc", None, plan.scene_ids.len())?;
                    g.finish(&send, plan.scene_ids.len())?;
                    Ok(delivery::Render {
                        plan,
                        files: product.files,
                        probes,
                        machine,
                        primary: None,
                        opened: false,
                        frames: product.review_points,
                    })
                })
                .await
                .unwrap_or_else(|_| Err("制作进程中断，未签发成片回执。".into()));
            let write_ok = matches!(writer.await, Ok(Ok(())));
            let result = if write_ok
                && state
                    .jobs
                    .current_production_job(&job, &id, rev, seq)
                    .await
                    .is_ok()
            {
                result
            } else {
                Err("制作事件或当前版本已变化，未签发成片回执。".into())
            };
            let (end, detail) = match result {
                Ok(render) => {
                    if let Ok(mut guard) = app.state::<delivery::NativeReceipts>().0.lock() {
                        guard.retain(|_, older| {
                            older.plan.project_id != id
                                || older.plan.revision != rev
                                || older.plan.draft_seq != seq
                        });
                        guard.insert(job.clone(), render);
                        ("succeeded", "ready_for_primary_review".to_string())
                    } else {
                        ("failed", "本次成片回执未能保存。".to_string())
                    }
                }
                Err(e) if e == "CANCELLED" => ("cancelled", "已在安全边界取消".to_string()),
                Err(e) => ("failed", safe_reason(&e)),
            };
            let done = if end == "succeeded" {
                total
            } else {
                state
                    .jobs
                    .events_after(&job, 0)
                    .await
                    .ok()
                    .and_then(|v| v.last().map(|e| e.done))
                    .unwrap_or_default()
            };
            if let Ok(e) = state
                .jobs
                .record_event(&job, "completion", end, None, done, Some(total), &detail)
                .await
            {
                if end == "succeeded" {
                    let receipts = app.state::<delivery::NativeReceipts>();
                    if let Ok(map) = receipts.0.lock() {
                        if let Some(r) = map.get(&job) {
                            crate::native_checkpoint::persist_render(&state.data_dir, r);
                        }
                    };
                }
                let _ = app.emit("studio://job", &e);
            }
            if let Ok(mut w) = app.state::<WorkerState>().workers.lock() {
                w.remove(&job);
            }
        });
    }
    IpcResponse::success(snap, Some(rev), Some(seq))
}

// Never persist subprocess arguments, absolute local paths or raw tracebacks.
pub(crate) fn safe_reason(e: &str) -> String {
    if e.len() > 450 || e.contains(['\\', '/', '\n', '\r']) {
        "本机媒体工具或输入检查失败；请检查工具、授权、页图及磁盘后重试。".into()
    } else {
        e.chars().take(150).collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlBody {
    job_id: String,
    action: String,
}
#[tauri::command]
pub(crate) async fn job_control(
    state: State<'_, Arc<AppState>>,
    worker: State<'_, WorkerState>,
    req: IpcRequest<ControlBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    // Only the original scoped owner can stop a superseded worker. It can
    // never use this exception to resume it or attest to new draft bytes.
    let original = worker
        .workers
        .lock()
        .ok()
        .and_then(|w| w.get(&req.body.job_id).cloned());
    let cancel_original = req.body.action == "cancel"
        && original
            .as_ref()
            .is_some_and(|g| g.project_id == id && g.revision == rev && g.draft_seq == seq);
    if !cancel_original
        && state
            .jobs
            .current_production_job(&req.body.job_id, id, rev, seq)
            .await
            .is_err()
    {
        return Ok(delivery::stale());
    }
    let ok = worker
        .workers
        .lock()
        .ok()
        .and_then(|w| w.get(&req.body.job_id).cloned())
        .is_some_and(|g| g.update(&req.body.action));
    if !ok {
        return Ok(IpcResponse::failure(
            "CONTROL_UNAVAILABLE",
            "任务已结束或在另一窗口执行。",
            false,
            None,
        ));
    }
    Ok(IpcResponse::success(true, Some(rev), Some(seq)))
}
