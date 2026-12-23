//! A verified candidate can be played, signed by the operator, and then copied
//! to a directory selected by the native OS dialog. There is no IPC accepting a
//! path, artifact descriptor, decoder result, digest or invented machine receipt.
use super::*;
use std::path::Path;
use std::process::Command;
use studio_jobs::FileTokenPurpose;

#[derive(Serialize)]
pub(crate) struct ReviewInfo {
    job_id: String,
    qc_receipt_id: String,
    scene_ids: Vec<String>,
    reviewed: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrimaryBody {
    job_id: String,
    qc_receipt_id: String,
    reviewed_scene_ids: Vec<String>,
    reviewer: String,
    continuous_listening: bool,
    continuous_watching: bool,
}
pub(crate) async fn matches_inputs<T>(
    state: &AppState,
    receipts: &delivery::NativeReceipts,
    req: &IpcRequest<T>,
    job: &str,
) -> bool {
    let Some((p, r, s)) = delivery::current(&state.jobs, req, job).await else {
        return false;
    };
    let binding = receipts
        .0
        .lock()
        .ok()
        .and_then(|m| m.get(job).map(|x| x.plan.course_plan_sha256.clone()));
    if let Some(d) = binding {
        render_inputs::validate_playback_source(state, p, r, s, &d)
            .await
            .is_ok()
    } else {
        false
    }
}

#[tauri::command]
pub(crate) async fn media_review_info(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<ReviewInfo>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::unavailable());
    }
    let guard = receipts.0.lock().map_err(|_| "制作回执不可用")?;
    let Some(r) = guard
        .get(job)
        .filter(|r| r.check(id, rev, seq, job).is_some())
    else {
        return Ok(delivery::unavailable());
    };
    Ok(IpcResponse::success(
        ReviewInfo {
            job_id: job.clone(),
            qc_receipt_id: r.machine.receipt_id.clone(),
            scene_ids: r.plan.scene_ids.clone(),
            reviewed: r.primary.is_some(),
        },
        Some(rev),
        Some(seq),
    ))
}

#[cfg(target_os = "windows")]
fn system_exe(tail: &str) -> Result<PathBuf, String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("找不到系统目录")?;
    let path = root.join(tail);
    if !path.is_file() {
        return Err("系统工具不可用".into());
    }
    Ok(path)
}
pub(crate) fn show_movie(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut c = Command::new(system_exe("explorer.exe")?);
    #[cfg(target_os = "linux")]
    let mut c = Command::new("/usr/bin/xdg-open");
    #[cfg(target_os = "macos")]
    let mut c = Command::new("/usr/bin/open");
    // Always an internally selected, canonical course.mp4; never command-line text.
    c.arg(path)
        .spawn()
        .map(|mut process| {
            std::thread::spawn(move || {
                let _ = process.wait();
            });
        })
        .map_err(|_| "无法打开系统播放器，请检查默认视频播放程序".into())
}
pub(crate) fn pick_directory(legacy: bool) -> Result<Option<PathBuf>, String> {
    select_directory(if legacy { "选择旧课目录（只读）" } else { "选择课程交付目录" })
}
pub(crate) fn select_directory(title: &'static str) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os="windows")]
    let output=Command::new(system_exe("System32/WindowsPowerShell/v1.0/powershell.exe")?).env("STUDIO_PICK_TITLE",title)
        .args(["-NoProfile","-NonInteractive","-STA","-Command",r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);Add-Type -AssemblyName System.Windows.Forms;$d=New-Object Windows.Forms.FolderBrowserDialog;$d.Description=$env:STUDIO_PICK_TITLE;try {if($d.ShowDialog() -eq 'OK'){[Console]::Write($d.SelectedPath)}}finally{$d.Dispose()}"#]).output();
    #[cfg(target_os = "linux")]
    let output = Command::new("/usr/bin/zenity")
        .args([
            "--file-selection",
            "--directory",
            "--title", title,
        ])
        .output();
    #[cfg(target_os = "macos")]
    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv\nreturn POSIX path of (choose folder with prompt (item 1 of argv))\nend run", title,
        ])
        .output();
    let o = output.map_err(|_| "系统目录选择框不可用")?;
    if !o.status.success() {
        return Ok(None);
    }
    let s = String::from_utf8(o.stdout).map_err(|_| "目录不是有效文本")?;
    let name = s.trim_end_matches(['\n', '\r']);
    if name.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(name);
    if !path.is_absolute() || !path.is_dir() {
        return Err("所选目录不可用".into());
    }
    Ok(Some(path))
}
fn confirm_review(prompt: &str) -> Result<bool, String> {
    #[cfg(target_os="windows")]
    let outcome=Command::new(system_exe("System32/WindowsPowerShell/v1.0/powershell.exe")?)
        .env("STUDIO_HUMAN_REVIEW",prompt)
        .args(["-NoProfile","-NonInteractive","-STA","-Command",r#"Add-Type -AssemblyName System.Windows.Forms;$r=[Windows.Forms.MessageBox]::Show($env:STUDIO_HUMAN_REVIEW,'签署本次成片主审','YesNo','Question','Button2');if($r -eq 'Yes'){exit 0}else{exit 1}"#]).status();
    #[cfg(target_os = "linux")]
    let outcome = Command::new("/usr/bin/zenity")
        .args([
            "--question",
            "--default-cancel",
            "--title=签署本次成片主审",
            "--text",
            prompt,
        ])
        .status();
    #[cfg(target_os="macos")]
    let outcome=Command::new("/usr/bin/osascript").args(["-e",r#"on run argv
display dialog (item 1 of argv) with title "签署本次成片主审" buttons {"取消","同意签署"} default button "取消" cancel button "取消"
end run"#,prompt]).status();
    outcome
        .map(|s| s.success())
        .map_err(|_| "独立系统确认框不可用，尚未签署。".into())
}

#[tauri::command]
pub(crate) async fn media_open_candidate(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::unavailable());
    }
    let mut guard = receipts.0.lock().map_err(|_| "成片回执不可用")?;
    let Some(r) = guard
        .get_mut(job)
        .filter(|r| r.check(id, rev, seq, job).is_some())
    else {
        return Ok(delivery::unavailable());
    };
    let Some((_, path)) = r.files.iter().find(|(name, _)| name == "course.mp4") else {
        return Ok(delivery::unavailable());
    };
    if let Err(e) = show_movie(path) {
        return Ok(IpcResponse::failure("PLAYER_UNAVAILABLE", e, true, None));
    }
    r.opened = true;
    Ok(IpcResponse::success(true, Some(rev), Some(seq)))
}
fn attests(body: &PrimaryBody, r: &delivery::Render) -> bool {
    let reviewer = body.reviewer.trim();
    r.opened
        && !reviewer.is_empty()
        && reviewer.chars().count() <= 64
        && !reviewer.chars().any(char::is_control)
        && body.continuous_listening
        && body.continuous_watching
        && body.qc_receipt_id == r.machine.receipt_id
        && body.reviewed_scene_ids.len() == r.plan.scene_ids.len()
        && body.reviewed_scene_ids.iter().collect::<BTreeSet<_>>()
            == r.plan.scene_ids.iter().collect::<BTreeSet<_>>()
}
#[tauri::command]
pub(crate) async fn media_primary_review(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<PrimaryBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let b = &req.body;
    if !matches_inputs(&state, &receipts, &req, &b.job_id).await {
        return Ok(delivery::unavailable());
    }
    {
        let guard = receipts.0.lock().map_err(|_| "制作回执不可用")?;
        if !guard
            .get(&b.job_id)
            .is_some_and(|r| attests(b, r) && r.check(id, rev, seq, &b.job_id).is_some())
        {
            return Ok(IpcResponse::failure(
                "REVIEW_INCOMPLETE",
                "请先打开当前成片，逐段核对并确认完整看听。",
                false,
                None,
            ));
        }
    }
    let prompt=format!("复核人：{}\n课程版本 {} / 草稿 {}，共 {} 段。\n\n仅在已实际完整听过和观看本次成片、逐段确认完毕后签署。是否签署？",b.reviewer.trim(),rev,seq,b.reviewed_scene_ids.len());
    let accepted = tokio::task::spawn_blocking(move || confirm_review(&prompt))
        .await
        .map_err(|_| "主审确认窗口关闭")??;
    if !accepted {
        return Ok(IpcResponse::success(false, Some(rev), Some(seq)));
    }
    if !matches_inputs(&state, &receipts, &req, &b.job_id).await {
        return Ok(delivery::stale());
    }
    let mut guard = receipts.0.lock().map_err(|_| "制作回执不可用")?;
    let Some(r) = guard
        .get_mut(&b.job_id)
        .filter(|r| attests(b, r) && r.check(id, rev, seq, &b.job_id).is_some())
    else {
        return Ok(delivery::stale());
    };
    r.primary = Some(PrimaryReviewAttestation {
        reviewer: b.reviewer.trim().to_owned(),
        approved: true,
        reviewed_scene_ids: r.plan.scene_ids.clone(),
        basis: "本机播放器完整看听、逐段确认和独立系统签署".into(),
        media_bundle_sha256: r.machine.media_bundle_sha256.clone(),
        qc_receipt_id: r.machine.receipt_id.clone(),
        continuous_human_listening_performed: true,
        continuous_motion_watch_performed: true,
    });
    Ok(IpcResponse::success(true, Some(rev), Some(seq)))
}
#[tauri::command]
pub(crate) async fn export_pick_dir(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<String>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::unavailable());
    }
    let signed = receipts
        .0
        .lock()
        .map_err(|_| "制作回执不可用")?
        .get(job)
        .is_some_and(|r| r.primary.is_some());
    if !signed {
        return Ok(IpcResponse::failure(
            "PRIMARY_REVIEW_REQUIRED",
            "尚未签署当前版本。",
            false,
            None,
        ));
    }
    let selected = tokio::task::spawn_blocking(|| pick_directory(false))
        .await
        .map_err(|_| "目录选择中断")??;
    let Some(p) = selected else {
        return Ok(IpcResponse::failure(
            "CANCELLED",
            "未选择导出目录。",
            true,
            None,
        ));
    };
    let token = state
        .tokens
        .register(
            &p,
            None,
            FileTokenPurpose::ExportDir,
            Some(id.to_owned()),
            600,
        )
        .map_err(|_| "此目录不适合用于交付")?;
    Ok(IpcResponse::success(token, Some(rev), Some(seq)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SceneFrameRequest {
    job_id: String,
    scene_id: String,
}
#[derive(Serialize)]
pub(crate) struct SceneFrame {
    label: String,
    time_ms: u64,
    jpeg_base64: String,
}
#[derive(Serialize)]
pub(crate) struct SceneFrameResult {
    scene_id: String,
    frames: Vec<SceneFrame>,
}
#[tauri::command]
pub(crate) async fn media_review_scene(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<SceneFrameRequest>,
) -> Result<IpcResponse<SceneFrameResult>, String> {
    let Some((p, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::stale());
    }
    let selected = {
        let lock = receipts.0.lock().map_err(|_| "成片证据不可用")?;
        lock.get(job)
            .filter(|x| x.check(p, r, s, job).is_some())
            .and_then(|x| {
                let points = x.frames.get(&req.body.scene_id)?.clone();
                let movie = x.files.iter().find(|(n, _)| n == "course.mp4")?.1.clone();
                Some((points, movie))
            })
    };
    let Some((points, movie)) = selected else {
        return Ok(delivery::unavailable());
    };
    let resources = app.path().resource_dir().map_err(|_| "渲染引擎未就绪")?;
    let frames = tokio::task::spawn_blocking(move || -> Result<Vec<SceneFrame>, String> {
        let (ffmpeg, _) = studio_engine::voice::production_media_tools(&resources)?;
        points
            .into_iter()
            .map(|pt| {
                let data =
                    studio_media::native_render::actual_review_jpeg(&ffmpeg, &movie, pt.time_ms)?;
                Ok(SceneFrame {
                    label: pt.label,
                    time_ms: pt.time_ms,
                    jpeg_base64: encode_base64_std(&data),
                })
            })
            .collect()
    })
    .await
    .map_err(|_| "提取成片画面中断")?;
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::stale());
    }
    if !receipts
        .0
        .lock()
        .ok()
        .is_some_and(|g| g.get(job).is_some_and(|v| v.check(p, r, s, job).is_some()))
    {
        return Ok(delivery::stale());
    }
    Ok(match frames {
        Ok(frames) => IpcResponse::success(
            SceneFrameResult {
                scene_id: req.body.scene_id,
                frames,
            },
            Some(r),
            Some(s),
        ),
        Err(_) => IpcResponse::failure(
            "REVIEW_FRAME_UNAVAILABLE",
            "未能解码当前成片中的这组实帧。",
            true,
            None,
        ),
    })
}
