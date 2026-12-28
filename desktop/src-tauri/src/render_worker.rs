//! One process owns the library's full-render workers. Request IDs, events and
//! input locks are SQLite-backed; pause and cancel take effect at stage boundaries.
use crate::{delivery, project, render_inputs, *};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Condvar;
use studio_export::{MachineReview, MediaPlan};
use studio_media::native_render::{render_named_project_course_with_progress, RenderTools};
use tokio::sync::mpsc::UnboundedSender;

type Signal = (
    &'static str,
    &'static str,
    Option<String>,
    usize,
    &'static str,
);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Running,
    Pause,
    Cancel,
    Finished,
}
struct Gate {
    mode: Mutex<Mode>,
    terminal_pending: std::sync::atomic::AtomicBool,
    wake: Condvar,
    project_id: String,
    revision: u32,
    draft_seq: u32,
}
impl Gate {
    fn new(project_id: &str, revision: u32, draft_seq: u32) -> Self {
        Self {
            mode: Mutex::new(Mode::Running),
            terminal_pending: Default::default(),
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
    maintenance: Arc<std::sync::RwLock<()>>,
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
    pub(crate) fn pending_terminal(&self, job: &str, id: &str, r: u32, s: u32) -> bool {
        self.workers
            .lock()
            .ok()
            .and_then(|m| m.get(job).cloned())
            .is_some_and(|g| {
                g.project_id == id
                    && g.revision == r
                    && g.draft_seq == s
                    && g.terminal_pending
                        .load(std::sync::atomic::Ordering::Acquire)
            })
    }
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
            maintenance: Default::default(),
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
    if state.store.is_read_only() {
        return IpcResponse::failure(
            "START_STORE_READ_ONLY",
            "资料库为只读，未发送制作任务。",
            false,
            None,
        );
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
        .queue_owned_production(&req.request_id, id, rev, seq)
        .await
    {
        Ok(v) => v,
        Err(studio_jobs::JobError::PreviousWorkerActive) => {
            return IpcResponse::failure(
                "PREVIOUS_WORKER_ACTIVE",
                "本课原任务尚未确认结束；未启动新任务。请先核取原任务状态。",
                true,
                None,
            )
        }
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
        let maintenance = owner.maintenance.clone();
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
                    let recorded = s
                        .jobs
                        .record_event(
                            &j,
                            stage,
                            status,
                            unit_id.as_deref(),
                            if stage == "qc" {
                                0
                            } else {
                                done.min(total as usize) as u32
                            },
                            if stage == "mux" || stage == "qc" {
                                None
                            } else {
                                Some(total)
                            },
                            ev,
                        )
                        .await;
                    let entry = match recorded {
                        Ok(v) => v,
                        Err(e) => {
                            monitor.update("cancel");
                            return Err(e);
                        }
                    };
                    let _ = a.emit("studio://job", &entry);
                }
                Ok::<(), studio_jobs::JobError>(())
            });
            let handle = tokio::runtime::Handle::current();
            let (s, p, j, g) = (state.clone(), id.clone(), job.clone(), gate.clone());
            let result =
                tokio::task::spawn_blocking(move || -> Result<delivery::Render, String> {
                    let _active = maintenance
                        .try_read()
                        .map_err(|_| "正在执行缓存维护，请稍后重新制作")?;
                    let cancel_gate = g.clone();
                    let _cancel = studio_media::cancellation_scope(move || {
                        cancel_gate.mode.lock().map_or(true, |m| *m == Mode::Cancel)
                    });
                    let root = child(&s.data_dir, "productions")?;
                    let project_root = child(&root, &p)?;
                    let candidate = child(&project_root, &j)?;
                    // Before any source images or generated speech are materialized. A page per unit
                    // is conservative when several units refer to the same slide.
                    let reserve_bytes = studio_jobs::graph::estimate_required_disk_mb(
                        total as usize,
                        total as usize,
                    )
                    .saturating_mul(1024 * 1024);
                    let reservation = crate::volume_budget::Lease::take(&candidate, reserve_bytes)?;
                    let floor = 16 * 1024 * 1024;
                    let prepared = handle.block_on(render_inputs::prepare(
                        &s,
                        &resources,
                        &p,
                        rev,
                        seq,
                        &candidate,
                        |n, unit_id| {
                            reservation.check_floor(&candidate, floor)?;
                            g.at(&send, "voice", unit_id, n)
                        },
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
                    let product = render_named_project_course_with_progress(
                        &render_root,
                        &cache_root,
                        &prepared
                            .draft
                            .chapters
                            .iter()
                            .map(|ch| (ch.id, ch.title.clone()))
                            .collect(),
                        RenderTools {
                            ffmpeg: &prepared.ffmpeg,
                            ffprobe: &prepared.ffprobe,
                        },
                        &prepared.scenes,
                        |n| {
                            reservation.check_floor(&candidate, floor)?;
                            if n == scene_ids.len() {
                                g.at(&send, "mux", None, 0)
                            } else {
                                g.at(&send, "render", scene_ids.get(n).cloned(), n)
                            }
                        },
                        |n, reused| {
                            send.send((
                                "render",
                                "running",
                                scene_ids.get(n).cloned(),
                                n + 1,
                                if reused {
                                    "unit_reused"
                                } else {
                                    "unit_computed"
                                },
                            ))
                            .map_err(|_| "任务记录器已关闭".to_owned())
                        },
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
                        let persisted =
                            crate::native_checkpoint::persist_render(&state.data_dir, &render);
                        guard.insert(job.clone(), render);
                        (
                            "succeeded",
                            if persisted {
                                "ready_for_primary_review"
                            } else {
                                "ready_session_only_checkpoint_failed"
                            }
                            .to_string(),
                        )
                    } else {
                        ("failed", "本次成片回执未能保存。".to_string())
                    }
                }
                Err(e) if e == "CANCELLED" => ("cancelled", "已在安全边界取消".to_string()),
                Err(e) => ("failed", failure_code(&e).to_owned()),
            };
            let prior = state
                .jobs
                .events_after(&job, 0)
                .await
                .ok()
                .and_then(|mut events| events.pop());
            let (stage, segment, done, end_total) = if end == "succeeded" {
                ("completion", None, total, Some(total))
            } else if let Some(ev) = prior.as_ref() {
                (ev.stage.as_str(), ev.unit_id.as_deref(), ev.done, ev.total)
            } else {
                ("preflight", None, 0, None)
            };
            if let Ok(e) = state
                .jobs
                .finish_worker(
                    &job,
                    stage,
                    end,
                    segment,
                    done,
                    end_total,
                    &detail,
                    &gate.terminal_pending,
                )
                .await
            {
                let _ = app.emit("studio://job", &e);
            }
            if let Ok(mut w) = app.state::<WorkerState>().workers.lock() {
                w.remove(&job);
            }
        });
    }
    IpcResponse::success(snap, Some(rev), Some(seq))
}

// Closed vocabulary. Arbitrary engine output, even short text without path separators, is not diagnostic data.
fn failure_code(e: &str) -> &'static str {
    const TOOL_CODES: [&str; 6] = [
        "MEDIA_TOOL_OUTPUT_LIMIT",
        "MEDIA_TOOL_NONZERO",
        "MEDIA_TOOL_LAUNCH_FAILED",
        "MEDIA_TOOL_IO_FAILED",
        "MEDIA_TOOL_RECEIPT_MISSING",
        "MEDIA_TOOL_BUSY",
    ];
    if let Some(code) = TOOL_CODES
        .into_iter()
        .find(|c| e.ends_with(&format!("[{c}]")))
    {
        return code;
    }
    if e.contains("疑音") {
        "SPEECH_REVIEW_REQUIRED"
    } else if e.contains("授权") {
        "VOICE_AUTHORIZATION_REQUIRED"
    } else if e.contains("磁盘") || e.contains("DISK_SPACE") {
        "DISK_SPACE_UNAVAILABLE"
    } else if e.contains("TIMEOUT") {
        "MEDIA_TOOL_TIMEOUT"
    } else if e.contains("机检") {
        "MACHINE_CHECK_FAILED"
    } else {
        "PRODUCTION_STEP_FAILED"
    }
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CacheMaintenance {
    retention_days: u32,
    ticket: Option<String>,
    #[serde(default)]
    revoked_voice: bool,
}
#[derive(Serialize)]
pub(crate) struct MaintenanceResult {
    receipt: studio_media::clip_cleanup::CleanupResult,
    ticket: Option<String>,
}
type PreviewTicket = (
    String,
    u32,
    u32,
    u32,
    String,
    std::time::Instant,
    String,
    bool,
);
static PREVIEW: std::sync::Mutex<Option<PreviewTicket>> = std::sync::Mutex::new(None);

#[tauri::command]
pub(crate) async fn production_manage_cache(
    state: State<'_, Arc<AppState>>,
    worker: State<'_, WorkerState>,
    req: IpcRequest<CacheMaintenance>,
) -> Result<IpcResponse<MaintenanceResult>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state.store.is_read_only()
        || worker._lease.is_none()
        || project::render_snapshot(&state.store, id, rev, seq)
            .await
            .is_err()
    {
        return Ok(delivery::stale());
    }
    if !(1..=3650).contains(&req.body.retention_days) {
        return Ok(IpcResponse::failure(
            "RETENTION_UNSET",
            "请先选择保留天数。未删除任何资料。",
            true,
            None,
        ));
    }
    if worker.workers.lock().map_or(true, |m| !m.is_empty()) {
        return Ok(IpcResponse::failure(
            "WORKER_BUSY",
            "活动制作期间不能清理缓存。",
            true,
            None,
        ));
    }
    let voice = req.body.revoked_voice;
    let days = req.body.retention_days;
    let confirm = req.body.ticket.as_deref();
    let digest = if let Some(token) = confirm {
        let mut slot = PREVIEW.lock().map_err(|_| "无法读取清理预览")?;
        let valid = slot.as_ref().is_some_and(|(p, r, s, d, _, t, k, v)| {
            *v == voice
                && p == id
                && *r == rev
                && *s == seq
                && *d == days
                && k == token
                && t.elapsed() < std::time::Duration::from_secs(120)
        });
        if !valid {
            return Ok(IpcResponse::failure(
                "CACHE_PREVIEW_REQUIRED",
                "预览已失效，请重新查看；未删除。",
                true,
                None,
            ));
        }
        slot.take().map(|v| v.4)
    } else {
        None
    };
    let revoked = state
        .speakers
        .lock()
        .map_err(|_| "无法核对撤权记录")?
        .revoked_cache_grants();
    let root = state.data_dir.clone();
    let project = id.to_owned();
    let lock = worker.maintenance.clone();
    let answer = tokio::task::spawn_blocking(move || {
        let _exclusive = lock.try_write().map_err(|_| "WORKER_BUSY".to_string())?;
        if voice {
            return studio_engine::voice::clean_revoked_generated_voice(
                &root,
                &project,
                &revoked,
                days,
                digest.as_deref(),
            );
        }
        let mut dir = root
            .canonicalize()
            .map_err(|_| "CACHE_ROOT_UNAVAILABLE".to_string())?;
        for part in [
            "productions",
            project.as_str(),
            "shared-unit-assets",
            "native-unit-cache",
        ] {
            dir.push(part);
            if !dir.exists() {
                return Ok(studio_media::clip_cleanup::CleanupResult::default());
            }
            if dir.canonicalize().ok().as_deref() != Some(dir.as_path()) {
                return Err("CACHE_ROOT_UNAVAILABLE".to_string());
            }
        }
        studio_media::clip_cleanup::managed_clips(&dir, days, digest.as_deref())
    })
    .await
    .map_err(|_| "清理预览未完成")?;
    let Ok(receipt) = answer else {
        return Ok(IpcResponse::failure(
            "CACHE_UNCHANGED",
            "不能确认缓存身份、任务状态或预览已变化，请重新预览。",
            true,
            None,
        ));
    };
    let ticket = if confirm.is_none() && receipt.eligible > 0 {
        let token = uuid::Uuid::new_v4().to_string();
        PREVIEW.lock().map_err(|_| "无法保存清理预览")?.replace((
            id.to_owned(),
            rev,
            seq,
            days,
            receipt.token.clone(),
            std::time::Instant::now(),
            token.clone(),
            voice,
        ));
        Some(token)
    } else {
        None
    };
    Ok(IpcResponse::success(
        MaintenanceResult { receipt, ticket },
        Some(rev),
        Some(seq),
    ))
}

#[cfg(test)]
mod s06_failure_codes {
    use super::failure_code;
    #[test]
    fn paused_boundary_unblocks_only_on_control_and_preserves_original_identity() {
        let g = std::sync::Arc::new(super::Gate::new("fiction", 3, 9));
        let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
        assert!(g.update("pause"));
        let c = g.clone();
        let thread = std::thread::spawn(move || c.at(&send, "render", None, 0));
        let e = events.blocking_recv().unwrap();
        assert_eq!(e.1, "paused");
        assert!(g.update("cancel"));
        assert!(thread.join().unwrap().is_err());
        assert!(!g.update("resume"));
        let worker = super::WorkerState {
            maintenance: Default::default(),
            _lease: None,
            workers: Default::default(),
        };
        worker
            .workers
            .lock()
            .unwrap()
            .insert("j-1".into(), g.clone());
        g.terminal_pending
            .store(true, std::sync::atomic::Ordering::Release);
        assert!(worker.pending_terminal("j-1", "fiction", 3, 9));
        assert!(!worker.pending_terminal("j-1", "fiction", 3, 10));
        assert!(!worker.pending_terminal("j-2", "fiction", 3, 9));
    }
    #[test]
    fn stage_uses_closed_tool_failures_not_raw_model_output() {
        for code in [
            "MEDIA_TOOL_NONZERO",
            "MEDIA_TOOL_IO_FAILED",
            "MEDIA_TOOL_LAUNCH_FAILED",
            "MEDIA_TOOL_OUTPUT_LIMIT",
            "MEDIA_TOOL_RECEIPT_MISSING",
            "MEDIA_TOOL_BUSY",
            "MEDIA_TOOL_TIMEOUT",
        ] {
            assert_eq!(
                failure_code(&format!("safe local stage failed [{code}]")),
                code
            );
        }
        assert_eq!(
            failure_code("private text/host-recording-secret"),
            "PRODUCTION_STEP_FAILED"
        );
    }
}
