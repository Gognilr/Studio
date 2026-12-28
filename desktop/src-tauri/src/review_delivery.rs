//! A verified candidate can be played, signed by the operator, and then copied
//! to a directory selected by the native OS dialog. There is no IPC accepting a
//! path, artifact descriptor, decoder result, digest or invented machine receipt.
use super::*;
use std::path::Path;
use std::process::Command;
use studio_jobs::FileTokenPurpose;

/// The durable recovery key discloses neither the destination nor reviewer in the database.
pub(crate) fn publication_proof(target: &Path, index: &DeliveryIndex) -> Result<String, String> {
    let path = target.to_str().ok_or("目标目录不可编码")?;
    let bytes = serde_json::to_vec(&(path, index)).map_err(|_| "交付索引不可编码")?;
    Ok(studio_engine::registry::sha256_hex(&bytes))
}
pub(crate) async fn verify_existing(path: &Path) -> Result<(String, DeliveryIndex), String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> Result<_, String> {
        let (raw_hash, i) = studio_export::verified_publication(&path)
            .map_err(|_| "交付目录或文件与原清单不一致")?;
        let exact = serde_json::to_vec_pretty(&i).map_err(|_| "无法核对交付索引")?;
        if studio_engine::registry::sha256_hex(&exact) != raw_hash {
            return Err("交付索引字节已改变".into());
        }
        let abs = path.canonicalize().map_err(|_| "无法核对交付目录")?;
        Ok((publication_proof(&abs, &i)?, i))
    })
    .await
    .map_err(|_| "文件核对中断")?
}
pub(crate) async fn register_existing(
    store: &StudioStore,
    id: &str,
    r: u32,
    s: u32,
    path: &Path,
) -> Result<(), String> {
    let (proof, i) = verify_existing(path).await?;
    register_verified(store, id, r, s, &proof, i).await
}
pub(crate) async fn register_verified(
    store: &StudioStore,
    id: &str,
    r: u32,
    s: u32,
    proof: &str,
    i: DeliveryIndex,
) -> Result<(), String> {
    if !store.publication_prepared(id, r, s, proof).await? {
        return Err("所选目录没有与当前项目、版本及文件相符的交付恢复凭据。".into());
    }
    store
        .record_native_delivery(
            id,
            &i.media_bundle_sha256,
            studio_store::delivery_history::DeliveryRecord {
                media_bundle_sha256: String::new(),
                delivered_at: i.exported_at,
                version: r,
                seq: s,
                delivery_name: i.bundle_name,
                files: i.files.into_iter().map(|f| f.relative_path).collect(),
            },
        )
        .await
}
#[tauri::command]
pub(crate) async fn export_recover_history(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<legacy_commands::Empty>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state
        .store
        .project_delivery_records(id, r, s)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    let picked = tokio::task::spawn_blocking(|| {
        select_directory("选择已写出的交付包目录，仅核对并补记历史")
    })
    .await
    .map_err(|_| "目录选择中断")??;
    let Some(path) = picked else {
        return Ok(IpcResponse::failure(
            "CANCELLED",
            "未选择交付包，不修改历史。",
            true,
            None,
        ));
    };
    if state
        .store
        .project_delivery_records(id, r, s)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    match register_existing(&state.store, id, r, s, &path).await {
        Ok(()) => Ok(IpcResponse::success(true, Some(r), Some(s))),
        Err(e) => Ok(IpcResponse::failure("HISTORY_UNCONFIRMED", &e, true, None)),
    }
}

#[derive(Serialize)]
pub(crate) struct ReviewInfo {
    media_bundle_sha256: String,
    reviewer: Option<String>,
    job_id: String,
    qc_receipt_id: String,
    scene_ids: Vec<String>,
    reviewed: bool,
    source_files: Vec<studio_export::ExportedFileEntry>,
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

/// Viewing a bound old film is not renewed permission to sign or to deliver it.
pub(crate) async fn delivery_voice<T>(
    state: &AppState,
    req: &IpcRequest<T>,
) -> Option<(String, u32)> {
    let (id, r, s) = delivery::scope(req)?;
    let (_, w, _) = project::render_snapshot(&state.store, id, r, s)
        .await
        .ok()?;
    Some((w.speaker_id?, w.speaker_rev?))
}
pub(crate) async fn matches_delivery<T>(
    state: &AppState,
    receipts: &delivery::NativeReceipts,
    req: &IpcRequest<T>,
    job: &str,
) -> bool {
    if !matches_inputs(state, receipts, req, job).await {
        return false;
    }
    let Some((id, rev)) = delivery_voice(state, req).await else {
        return false;
    };
    state.speakers.lock().ok().is_some_and(|reg| {
        reg.verify_use(&id, rev, studio_engine::speaker::LocalUse::Delivery)
            .is_ok()
    })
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
            media_bundle_sha256: r.machine.media_bundle_sha256.clone(),
            reviewer: r
                .primary
                .as_ref()
                .map(|p| studio_export::scrub_absolute_paths(&p.reviewer)),
            job_id: job.clone(),
            qc_receipt_id: r.machine.receipt_id.clone(),
            scene_ids: r.plan.scene_ids.clone(),
            reviewed: r.primary.is_some(),
            source_files: studio_export::source_inventory(&r.plan, &r.files)
                .map_err(|_| "原件已变动，不提供清单")?,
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
    select_directory(if legacy {
        "选择旧课目录（只读）"
    } else {
        "选择课程交付目录"
    })
}
pub(crate) fn select_directory(title: &'static str) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os="windows")]
    let output=Command::new(system_exe("System32/WindowsPowerShell/v1.0/powershell.exe")?).env("STUDIO_PICK_TITLE",title)
        .args(["-NoProfile","-NonInteractive","-STA","-Command",r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);Add-Type -AssemblyName System.Windows.Forms;$d=New-Object Windows.Forms.FolderBrowserDialog;$d.Description=$env:STUDIO_PICK_TITLE;try {if($d.ShowDialog() -eq 'OK'){[Console]::Write($d.SelectedPath)}}finally{$d.Dispose()}"#]).output();
    #[cfg(target_os = "linux")]
    let output = Command::new("/usr/bin/zenity")
        .args(["--file-selection", "--directory", "--title", title])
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

// An external player can still preview other media but cannot attest completion.
// Play only this internally derived candidate, without a seek bar or speed controls.
// A completed playback is an observation, not evidence a human paid attention.
pub(crate) fn review_pins(files: &[(String, PathBuf)]) -> std::io::Result<Vec<std::fs::File>> {
    files
        .iter()
        .map(|(_, p)| {
            let mut o = std::fs::OpenOptions::new();
            o.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                o.share_mode(1);
            } // FILE_SHARE_READ only.
            o.open(p)
        })
        .collect()
}
fn watch_course(path: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let code = Command::new(system_exe(
            "System32/WindowsPowerShell/v1.0/powershell.exe",
        )?)
        .env("STUDIO_REVIEW_COURSE", path)
        .env("STUDIO_REVIEW_OWNER", std::process::id().to_string())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            include_str!("review_player.ps1"),
        ])
        .status()
        .map_err(|_| "无法启动连续播放窗口")?;
        match code.code() {
            Some(0) => Ok(true),
            Some(2) => Ok(false),
            _ => Err("成片未能连续播放，请检查本机视频解码器后重试。".into()),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("本平台尚无可验证的完整播放窗口，不能签收。".into())
    }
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
    let (path, qc, hash, _pins) = {
        let mut map = receipts.0.lock().map_err(|_| "成片回执不可用")?;
        let Some(r) = map.get_mut(job) else {
            return Ok(delivery::unavailable());
        };
        let pins = review_pins(&r.files).map_err(|_| "不能取得候选文件的只读共享锁，不可复核")?;
        if r.check(id, rev, seq, job).is_none() {
            return Ok(delivery::unavailable());
        }
        let Some((_, path)) = r.files.iter().find(|(name, _)| name == "course.mp4") else {
            return Ok(delivery::unavailable());
        };
        (
            path.clone(),
            r.machine.receipt_id.clone(),
            r.machine.media_bundle_sha256.clone(),
            pins,
        )
    };
    match tokio::task::spawn_blocking(move || watch_course(&path))
        .await
        .map_err(|_| "播放窗口异常关闭")?
    {
        Ok(true) => {}
        Ok(false) => return Ok(IpcResponse::success(false, Some(rev), Some(seq))),
        Err(e) => return Ok(IpcResponse::failure("PLAYER_UNAVAILABLE", e, true, None)),
    }
    if !matches_inputs(&state, &receipts, &req, job).await {
        return Ok(delivery::stale());
    }
    let mut map = receipts.0.lock().map_err(|_| "成片回执不可用")?;
    let Some(r) = map.get_mut(job).filter(|r| {
        r.machine.receipt_id == qc
            && r.machine.media_bundle_sha256 == hash
            && r.check(id, rev, seq, job).is_some()
    }) else {
        return Ok(delivery::stale());
    };
    r.opened = true;
    Ok(IpcResponse::success(true, Some(rev), Some(seq)))
}
fn attests(body: &PrimaryBody, r: &delivery::Render) -> bool {
    r.opened
        && studio_export::valid_reviewer(&body.reviewer)
        && body.continuous_listening
        && body.continuous_watching
        && body.qc_receipt_id == r.machine.receipt_id
        && body.reviewed_scene_ids == r.plan.scene_ids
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
    if !matches_delivery(&state, &receipts, &req, &b.job_id).await {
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
    if !matches_delivery(&state, &receipts, &req, &b.job_id).await {
        return Ok(delivery::stale());
    }
    let Some((speaker, version)) = delivery_voice(&state, &req).await else {
        return Ok(delivery::stale());
    };
    let mut guard = receipts.0.lock().map_err(|_| "制作回执不可用")?;
    let Some(r) = guard
        .get_mut(&b.job_id)
        .filter(|r| attests(b, r) && r.check(id, rev, seq, &b.job_id).is_some())
    else {
        return Ok(delivery::stale());
    };
    // Check at actual sign, after the system dialog and media readbacks, not just on entry.
    let registry = state.speakers.lock().map_err(|_| "声音授权不可用")?;
    if registry
        .verify_use(
            &speaker,
            version,
            studio_engine::speaker::LocalUse::Delivery,
        )
        .is_err()
    {
        return Ok(delivery::unavailable());
    }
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PickBody {
    job_id: String,
    qc_receipt_id: String,
    bundle_name: String,
}
#[derive(Serialize)]
pub(crate) struct PickPlan {
    token: String,
    target: String,
}
pub(crate) struct Permit {
    pub project: String,
    pub rev: u32,
    pub seq: u32,
    pub job: String,
    pub qc: String,
    pub digest: String,
    pub name: String,
    pub target: PathBuf,
    pub issued: std::time::Instant,
}
#[derive(Default)]
pub(crate) struct DeliveryDesk {
    pub permits: std::sync::Mutex<std::collections::HashMap<String, Permit>>,
    pub pending: std::sync::Mutex<
        std::collections::HashMap<(String, String, u32, u32), ExportDeliverResult>,
    >,
}
#[tauri::command]
pub(crate) async fn export_pick_dir(
    state: State<'_, Arc<AppState>>,
    desk: State<'_, DeliveryDesk>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<PickBody>,
) -> Result<IpcResponse<PickPlan>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    if !matches_delivery(&state, &receipts, &req, job).await {
        return Ok(delivery::unavailable());
    }
    let signed = receipts
        .0
        .lock()
        .map_err(|_| "制作回执不可用")?
        .get(job)
        .is_some_and(|r| {
            r.machine.receipt_id == req.body.qc_receipt_id
                && r.primary.is_some()
                && r.check(id, rev, seq, job).is_some()
        });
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
    if !matches_delivery(&state, &receipts, &req, job).await {
        return Ok(delivery::stale());
    }
    let bind = {
        let map = receipts.0.lock().map_err(|_| "制作回执不可用")?;
        let Some(r) = map.get(job).filter(|r| {
            r.primary.is_some()
                && r.machine.receipt_id == req.body.qc_receipt_id
                && r.check(id, rev, seq, job).is_some()
        }) else {
            return Ok(delivery::stale());
        };
        r.machine.media_bundle_sha256.clone()
    };
    let parent = p.canonicalize().map_err(|_| "所选目录已变化")?;
    let target = studio_export::next_delivery_path(&parent, &req.body.bundle_name)
        .map_err(|_| "交付名称或目录不可用")?;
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
    let permit = Permit {
        project: id.to_owned(),
        rev,
        seq,
        job: job.clone(),
        qc: req.body.qc_receipt_id.clone(),
        digest: bind,
        name: req.body.bundle_name.clone(),
        target: target.clone(),
        issued: std::time::Instant::now(),
    };
    let mut permits = desk.permits.lock().map_err(|_| "目录授权不可用")?;
    permits.retain(|_, p| p.issued.elapsed().as_secs() < 600 && p.project != id);
    permits.insert(token.clone(), permit);
    Ok(IpcResponse::success(
        PickPlan {
            token,
            target: target.to_string_lossy().into_owned(),
        },
        Some(rev),
        Some(seq),
    ))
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
    cues: Vec<studio_media::sample_stream::Cue>,
}
// This proof is for *viewing* only. It is not serializable, cannot be supplied
// by the renderer, and is never consulted by signing or export.
type FrameLeaseSlot = Arc<std::sync::Mutex<Option<Arc<FrameProof>>>>;
#[derive(Default)]
pub(crate) struct FrameReads(FrameLeaseSlot);
struct FrameProof {
    owner: (String, u32, u32, String),
    fingerprint: String,
    _pins: Vec<std::fs::File>,
}
impl FrameProof {
    fn matches(&self, p: &str, r: u32, s: u32, job: &str, c: &delivery::Render) -> bool {
        self.owner.0 == p
            && self.owner.1 == r
            && self.owner.2 == s
            && self.owner.3 == job
            && Self::fingerprint(c).as_ref() == Some(&self.fingerprint)
    }
    fn fingerprint(c: &delivery::Render) -> Option<String> {
        // Every property covered by Render::check, plus frame times and paths.
        Some(studio_engine::registry::sha256_hex(
            &serde_json::to_vec(&(&c.plan, &c.files, &c.machine, &c.probes, &c.frames)).ok()?,
        ))
    }
}
#[cfg(windows)]
fn frame_pins(files: &[(String, PathBuf)]) -> Option<Vec<std::fs::File>> {
    use std::collections::BTreeSet;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let dirs: BTreeSet<_> = files
        .iter()
        .flat_map(|(_, f)| f.ancestors().skip(1))
        .filter(|d| d.parent().is_some())
        .collect();
    let mut holds = Vec::new();
    for d in dirs {
        // Never lock a drive root, follow a junction, or lease a network share.
        let absolute = d.canonicalize().ok()?;
        if !matches!(absolute.components().next()?,std::path::Component::Prefix(prefix)
            if matches!(prefix.kind(),std::path::Prefix::VerbatimDisk(_)|std::path::Prefix::Disk(_)))
        {
            return None;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x02200000)
            .open(d)
            .ok()?;
        let meta = file.metadata().ok()?; // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return None;
        }
        holds.push(file);
    }
    for (_, p) in files {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x00200000)
            .open(p)
            .ok()?;
        let m = file.metadata().ok()?;
        if !m.is_file() || m.file_attributes() & 0x400 != 0 {
            return None;
        }
        holds.push(file);
    }
    Some(holds)
}
#[cfg(not(windows))]
fn frame_pins(_: &[(String, PathBuf)]) -> Option<Vec<std::fs::File>> {
    None
}
impl FrameReads {
    fn proof(
        &self,
        c: &delivery::Render,
        p: &str,
        r: u32,
        s: u32,
        job: &str,
    ) -> Option<Arc<FrameProof>> {
        if std::env::var_os("STUDIO_S12_FRAME_LEASE").as_deref() != Some(std::ffi::OsStr::new("1"))
        {
            return None;
        }
        let mut state = self.0.lock().ok()?;
        if let Some(proof) = state.as_ref().filter(|x| x.matches(p, r, s, job, c)) {
            return Some(proof.clone());
        }
        state.take();
        let pins = frame_pins(&c.files)?;
        c.check(p, r, s, job)?; // full contents, QC, subtitle exactly once under all leases
        let proof = Arc::new(FrameProof {
            owner: (p.into(), r, s, job.into()),
            fingerprint: FrameProof::fingerprint(c)?,
            _pins: pins,
        });
        *state = Some(proof.clone());
        let weak = Arc::downgrade(&proof);
        let slot = Arc::downgrade(&self.0);
        // Abandoned WebViews must not hold files indefinitely.
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(90)).await;
            if let (Some(slot), Some(proof)) = (slot.upgrade(), weak.upgrade()) {
                if let Ok(mut state) = slot.lock() {
                    if state.as_ref().is_some_and(|v| Arc::ptr_eq(v, &proof)) {
                        state.take();
                    }
                };
            }
        });
        Some(proof)
    }
}
#[tauri::command]
pub(crate) fn media_end_review_frames(
    reads: State<'_, FrameReads>,
    req: IpcRequest<MachineQcBody>,
) -> IpcResponse<bool> {
    let Some((p, r, s)) = delivery::scope(&req) else {
        return delivery::stale();
    };
    if let Ok(mut lease) = reads.0.lock() {
        if lease.as_ref().is_some_and(|x| {
            x.owner.0 == p && x.owner.1 == r && x.owner.2 == s && x.owner.3 == req.body.job_id
        }) {
            lease.take();
        }
    }
    IpcResponse::success(true, Some(r), Some(s))
}
#[tauri::command]
pub(crate) async fn media_review_scene(
    app: tauri::AppHandle,
    reads: State<'_, FrameReads>,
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
        lock.get(job).and_then(|x| {
            let proof = reads.proof(x, p, r, s, job);
            if proof.is_none() {
                x.check(p, r, s, job)?;
            }
            let points = x.frames.get(&req.body.scene_id)?.clone();
            let movie = x.files.iter().find(|(n, _)| n == "course.mp4")?.1.clone();
            let cues = studio_media::sample_stream::timeline(
                &x.probes.srt_content,
                &x.plan.scene_ids,
                &x.frames,
                u64::MAX,
            )
            .ok()?
            .into_iter()
            .filter(|c| c.scene_id == req.body.scene_id)
            .collect::<Vec<_>>();
            Some((points, movie, cues, proof))
        })
    };
    let Some((points, movie, cues, proof)) = selected else {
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
    if !receipts.0.lock().ok().is_some_and(|g| {
        g.get(job).is_some_and(|v| match &proof {
            Some(pinned) => pinned.matches(p, r, s, job, v),
            None => v.check(p, r, s, job).is_some(),
        })
    }) {
        return Ok(delivery::stale());
    }
    Ok(match frames {
        Ok(frames) => IpcResponse::success(
            SceneFrameResult {
                scene_id: req.body.scene_id,
                frames,
                cues,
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

#[cfg(all(test, windows))]
mod s09_windows {
    use super::*;
    #[tokio::test]
    #[ignore = "explicit 155-scene Windows file-lease benchmark; fixture files are not a movie"]
    async fn s12_frame_lease_reads_one_bundle_not_310_and_invalidates_changes() {
        assert_eq!(std::env::var("STUDIO_S12_FRAME_LEASE").unwrap(), "1");
        assert_eq!(std::env::var("STUDIO_S12_PROBE").unwrap(), "1");
        let dir = tempfile::tempdir().unwrap();
        let dirpath = dir.path().canonicalize().unwrap();
        let ids = (0..155).map(|i| format!("u{i}")).collect::<Vec<_>>();
        let srt = "1\n00:00:00,000 --> 00:00:01,000\nTEST_ONLY\n\n".to_string();
        let mut files = vec![];
        for n in ["course.mp4", "course.srt", "chapter-1.mp4", "chapter-1.srt"] {
            let f = dirpath.join(n);
            if n.ends_with(".srt") {
                std::fs::write(&f, &srt).unwrap();
            } else {
                std::fs::write(&f, vec![42u8; 16384]).unwrap();
            }
            files.push((n.to_string(), f));
        }
        let plan = studio_export::MediaPlan {
            project_id: "test".into(),
            revision: 1,
            draft_seq: 1,
            job_id: "job".into(),
            course_plan_sha256: "a".repeat(64),
            chapter_ids: vec![1],
            scene_ids: ids.clone(),
        };
        let digest = studio_export::media_bundle_sha256(&plan, &files).unwrap();
        let probes = QcCheckInput {
            expected_plan_sha256: plan.course_plan_sha256.clone(),
            actual_plan_sha256: plan.course_plan_sha256.clone(),
            video_decodable: true,
            black_frame_at_ms: None,
            expected_unit_ids: ids.clone(),
            present_wav_unit_ids: ids.clone(),
            srt_content: srt,
        };
        let machine = studio_export::MachineReview {
            receipt_id: "qc".into(),
            checked_scene_ids: ids.clone(),
            media_bundle_sha256: digest,
            passed: true,
            unresolved_blockers: 0,
        };
        let mut cand = delivery::Render {
            plan,
            machine,
            files,
            probes,
            primary: None,
            opened: false,
            frames: Default::default(),
        };
        let size: u64 = cand
            .files
            .iter()
            .map(|(_, p)| std::fs::metadata(p).unwrap().len())
            .sum();
        let before = studio_export::measured_transfer_bytes();
        let mut slow = vec![];
        for _ in &ids {
            let t = std::time::Instant::now();
            assert!(cand.check("test", 1, 1, "job").is_some());
            assert!(cand.check("test", 1, 1, "job").is_some());
            slow.push(t.elapsed().as_micros());
        }
        let legacy_bytes = studio_export::measured_transfer_bytes() - before;
        assert_eq!(legacy_bytes, size * 310);
        let reads = FrameReads::default();
        let start = studio_export::measured_transfer_bytes();
        let mut fast = vec![];
        for _ in &ids {
            let t = std::time::Instant::now();
            let held = reads.proof(&cand, "test", 1, 1, "job").unwrap();
            assert!(held.matches("test", 1, 1, "job", &cand));
            fast.push(t.elapsed().as_micros());
        }
        let bytes = studio_export::measured_transfer_bytes() - start;
        assert_eq!(bytes, size);
        let held = reads.0.lock().unwrap().as_ref().unwrap().clone();
        assert!(!held.matches("test", 1, 2, "job", &cand));
        cand.machine.receipt_id.push('x');
        assert!(!held.matches("test", 1, 1, "job", &cand));
        for (_, p) in &cand.files {
            assert!(std::fs::write(p, b"x").is_err());
        }
        drop(held);
        reads.0.lock().unwrap().take();
        std::fs::write(&cand.files[0].1, b"changed").unwrap();
        assert!(cand.check("test", 1, 1, "job").is_none());
        assert!(reads.proof(&cand, "test", 1, 1, "job").is_none());
        slow.sort();
        fast.sort();
        eprintln!("S12_FRAME groups=155 real_files=true decode=false bytes_old={legacy_bytes} bytes_new={bytes} old_p50_us={} old_p95_us={} new_p50_us={} new_p95_us={}",slow[77],slow[147],fast[77],fast[147]);
    }

    #[test]
    fn opened_candidate_cannot_be_replaced_modified_or_deleted_while_review_is_pinned() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("course.mp4");
        std::fs::write(&f, b"TEST_ONLY").unwrap();
        let pins = review_pins(&[("course.mp4".into(), f.clone())]).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&f).is_err());
        assert!(std::fs::rename(&f, d.path().join("other")).is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"TEST_ONLY");
        drop(pins);
        std::fs::write(&f, b"released").unwrap();
    }
}

/// Final public name is acquired atomically; never pass REPLACE_EXISTING/COPY_ALLOWED.
#[cfg(windows)]
pub(crate) fn publish_no_replace(
    src: &std::path::Path,
    dest: &std::path::Path,
) -> std::io::Result<()> {
    use std::{io, os::windows::ffi::OsStrExt};
    fn wide(path: &std::path::Path) -> io::Result<Vec<u16>> {
        let mut v: Vec<u16> = path.as_os_str().encode_wide().collect();
        if v.contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "目录名无效"));
        }
        v.push(0);
        Ok(v)
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(src: *const u16, dest: *const u16, flags: u32) -> i32;
    }
    let from = wide(src)?;
    let to = wide(dest)?;
    // Both NUL-terminated vectors outlive the call. No replace and no cross-volume fallback.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
pub(crate) fn publish_no_replace(_: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "当前平台未验证无覆盖交付",
    ))
}

#[cfg(all(test, windows))]
#[test]
fn occupied_even_empty_final_name_never_replaces_or_damages_the_staged_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("TEST_ONLY-stage");
    let target = temp.path().join("chosen");
    std::fs::create_dir(&src).unwrap();
    std::fs::write(src.join("data"), b"TEST_ONLY").unwrap();
    assert!(!target.exists()); // preflight, then another writer obtains this name
    std::fs::create_dir(&target).unwrap();
    assert!(publish_no_replace(&src, &target).is_err());
    assert!(target.read_dir().unwrap().next().is_none());
    assert_eq!(std::fs::read(src.join("data")).unwrap(), b"TEST_ONLY");
    let fresh = temp.path().join("chosen-2");
    publish_no_replace(&src, &fresh).unwrap();
    assert!(!src.exists() && target.is_dir());
    assert_eq!(std::fs::read(fresh.join("data")).unwrap(), b"TEST_ONLY");
}

#[cfg(test)]
mod publication_recovery_tests {
    use super::*;
    #[tokio::test]
    async fn fix11_reopen_verified_files_registers_once_without_rewriting_or_restoring_approval() {
        // Local history-only component fixture. No review signature, voice grant, or playable candidate.
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let db = root.join("data");
        let store = StudioStore::open(&db).await.unwrap().store;
        let draft:studio_domain::DraftCourse=serde_json::from_value(serde_json::json!({"schema_version":1,"title":"虚构核对","audience":"测试","source_sha256":"a".repeat(64),"page_count":1,"chapters":[{"id":1,"title":"章"}],"core_items":[{"id":"k","page":1,"text":"点"}],"units":[{"id":"u","page":1,"chapter":1,"kind":"lecture","narration":"句","core_ids":["k"]}]})).unwrap();
        let id = store
            .create_project("虚构", &draft.source_sha256, &draft)
            .await
            .unwrap()
            .id;
        let target = root.join("sample_v2");
        let stage = root.join("stage");
        std::fs::create_dir(&stage).unwrap();
        let bytes = b"TEST_ONLY inventory fixture";
        let names = ["course.mp4", "course.srt", "review.json"];
        let index = DeliveryIndex {
            bundle_name: "sample_v2".into(),
            reviewer: "TEST_ONLY".into(),
            exported_at: "2026-12-27T10:00:00Z".into(),
            media_bundle_sha256: "a".repeat(64),
            files: names
                .iter()
                .map(|name| studio_export::ExportedFileEntry {
                    relative_path: (*name).into(),
                    bytes: bytes.len() as u64,
                    sha256: studio_engine::registry::sha256_hex(bytes),
                })
                .collect(),
        };
        for name in names {
            std::fs::write(stage.join(name), bytes).unwrap();
        }
        std::fs::write(
            stage.join("delivery-index.json"),
            serde_json::to_vec_pretty(&index).unwrap(),
        )
        .unwrap();
        store
            .prepare_publication(&id, 1, 1, &publication_proof(&target, &index).unwrap())
            .await
            .unwrap();
        assert!(register_existing(&store, &id, 1, 1, &target).await.is_err()); // interruption before final rename
        std::fs::rename(&stage, &target).unwrap();
        let modified = target
            .join("course.mp4")
            .metadata()
            .unwrap()
            .modified()
            .unwrap();
        // A real SQLite failure AFTER publication; do not retry writing the media.
        sqlx::query("CREATE TABLE delivered_bundles(bad_column INTEGER)")
            .execute(store.pool())
            .await
            .unwrap();
        assert!(register_existing(&store, &id, 1, 1, &target).await.is_err());
        sqlx::query("DROP TABLE delivered_bundles")
            .execute(store.pool())
            .await
            .unwrap();
        drop(store);
        let reopened = StudioStore::open(&db).await.unwrap().store;
        let other = root.join("other");
        std::fs::create_dir(&other).unwrap();
        let copy = other.join("sample_v2");
        std::fs::create_dir(&copy).unwrap();
        for name in names.into_iter().chain(["delivery-index.json"]) {
            std::fs::copy(target.join(name), copy.join(name)).unwrap();
        }
        assert!(register_existing(&reopened, &id, 1, 1, &copy)
            .await
            .is_err());
        assert!(register_existing(&reopened, &id, 1, 2, &target)
            .await
            .is_err());
        std::fs::write(target.join("course.srt"), b"changed").unwrap();
        assert!(register_existing(&reopened, &id, 1, 1, &target)
            .await
            .is_err());
        std::fs::remove_file(target.join("course.srt")).unwrap();
        assert!(register_existing(&reopened, &id, 1, 1, &target)
            .await
            .is_err());
        std::fs::write(target.join("course.srt"), bytes).unwrap();
        for _ in 0..2 {
            register_existing(&reopened, &id, 1, 1, &target)
                .await
                .unwrap();
        }
        let rows = reopened.project_delivery_records(&id, 1, 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].media_bundle_sha256, index.media_bundle_sha256);
        assert_eq!(rows[0].delivery_name, "sample_v2");
        assert_eq!(
            target
                .join("course.mp4")
                .metadata()
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
        assert_eq!(std::fs::read(target.join("course.mp4")).unwrap(), bytes);
    }
}
