//! Tauri 2 backend exposing strictly named, versioned IPC commands wired to
//! all 8 core Studio crates (domain, store, jobs, engine, models, director, media, export).

mod project;

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use studio_director::{
    freeze_reviewed_course, import_markdown_script, ContentReviewEvidence, FrozenCourseBinding,
    ManualImportResult,
};
use studio_domain::{validate_draft, DraftCourse};
use studio_engine::{
    parse_pptx_bytes, snapshot_pptx, DeckSnapshot, LegacySpeakerInput, ParsedDeckResult,
    SpeakerRegistry, VerifiedSpeakerProfile,
};
use studio_export::{
    deliver_bundle, CollisionPolicy, DeliveryIndex, ExportRequest, PrimaryReviewAttestation,
};
use studio_jobs::{
    FileRefRegistry, IpcRequest, IpcResponse, JobEvent, JobManager, JobSnapshot,
    IPC_PROTOCOL_VERSION,
};
use studio_media::{
    run_machine_qc, select_representative_units, verify_standalone_audio, AudioExportInput,
    AudioExportReceipt, QcCheckInput, QcReport, SampleManifest,
};
use studio_models::{CredentialRecord, CredentialVault, OutboundScopeRequest, ScopeGrant};
use studio_store::legacy::{inspect_legacy_project, LegacyProjectInspection};
use studio_store::{ProjectSummary, StudioStore};
use tauri::{Emitter, Manager, State};

pub struct AppState {
    pub store: StudioStore,
    pub jobs: JobManager,
    pub tokens: FileRefRegistry,
    pub speakers: Mutex<SpeakerRegistry>,
    pub credentials: Mutex<CredentialVault>,
    pub app_root: PathBuf,
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityItem {
    pub id: String,
    pub label: String,
    pub level: String,
    pub status: String,
    pub detail: String,
    pub repair_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeProbeResult {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub read_only_store: bool,
    pub capabilities: Vec<CapabilityItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeRequestBody {
    #[serde(default)]
    pub simulate_missing_office: bool,
    #[serde(default)]
    pub simulate_missing_runtime: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCreateBody {
    pub title: String,
    pub source_sha256: String,
    pub draft: DraftCourse,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftSaveBody {
    pub draft: DraftCourse,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobStartBody {
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobEventsBody {
    pub job_id: String,
    pub after_seq: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckSnapshotBody {
    pub source_path: String,
    pub project_slug: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckImportBytesBody {
    pub file_name: String,
    pub bytes_base64: String,
    pub project_slug: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerImportBody {
    pub input: LegacySpeakerInput,
    pub operator_confirmed: bool,
    pub operator_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerRevokeBody {
    pub speaker_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelKeyStoreBody {
    pub profile_id: String,
    pub base_url: String,
    pub raw_secret: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkdownImportBody {
    pub title: String,
    pub audience: String,
    pub source_sha256: String,
    pub deck_page_count: u32,
    pub markdown: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreezeCourseBody {
    pub course: DraftCourse,
    pub reviewer: String,
    pub reviewed_pages: Vec<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleSelectBody {
    pub course: DraftCourse,
    #[serde(default)]
    pub extra_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineQcBody {
    pub expected_plan_sha256: String,
    pub actual_plan_sha256: String,
    pub video_decodable: bool,
    pub black_frame_at_ms: Option<u64>,
    pub expected_unit_ids: Vec<String>,
    pub present_wav_unit_ids: Vec<String>,
    pub srt_content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDeliverBody {
    pub bundle_name: String,
    pub source_files: Vec<(String, String)>,
    pub output_parent_dir: String,
    pub collision_policy: CollisionPolicy,
    pub current_media_bundle_sha256: String,
    pub primary_review: PrimaryReviewAttestation,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportDeliverResult {
    pub target_dir: String,
    pub index: DeliveryIndex,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SynthesizePreviewBody {
    pub unit_id: String,
    pub page: u32,
    pub text: String,
    #[serde(default = "default_preview_speed")]
    pub speed: f32,
}

fn default_preview_speed() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize)]
pub struct SynthesizePreviewResult {
    pub unit_id: String,
    pub page: u32,
    pub audio_data_url: String,
    pub duration_ms: u64,
    pub engine: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandaloneAudioExportBody {
    pub receipt_guard_passed: bool,
    pub audio_bytes: Vec<u8>,
    pub duration_ms: u64,
    pub peak_amplitude: f32,
    pub full_script: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyInspectBody {
    pub dir_path: String,
}

#[tauri::command]
async fn runtime_probe(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ProbeRequestBody>,
) -> Result<IpcResponse<RuntimeProbeResult>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "UNSUPPORTED_PROTOCOL",
            "IPC protocol version mismatch",
            false,
            None,
        ));
    }

    let engine_root = state.app_root.join("engines/TrainingVoiceOffline");
    let py_exists = !req.body.simulate_missing_runtime
        && engine_root.join("runtime/python/python.exe").is_file();
    let ffmpeg_exists = !req.body.simulate_missing_runtime
        && engine_root.join("runtime/ffmpeg/bin/ffmpeg.exe").is_file();
    let manifest_exists = state
        .app_root
        .join("resources/runtime-manifest/windows-cpu.json")
        .is_file();

    let office_status = if req.body.simulate_missing_office {
        (
            "degraded",
            "已通过隔离配置模拟缺少 Office PowerPoint，可继续文本解析或手动导入 PNG。",
        )
    } else if cfg!(target_os = "windows") {
        (
            "not_probed",
            "请运行 scripts/doctor.ps1 只读检测本机 Office COM 注册表。",
        )
    } else {
        (
            "degraded",
            "非 Windows 环境不支持 Office COM 自动导页，可使用逐页 PNG 导入。",
        )
    };

    let capabilities = vec![
        CapabilityItem {
            id: "desktop_shell".to_string(),
            label: "桌面外壳与本机存储".to_string(),
            level: "required".to_string(),
            status: if state.store.is_read_only() { "degraded" } else { "ok" }.to_string(),
            detail: if state.store.is_read_only() {
                "检测到更高版本数据库，当前以只读模式打开。".to_string()
            } else {
                "SQLite WAL 与原子保存已就绪。".to_string()
            },
            repair_hint: "请升级客户端后再写入高版本数据库。".to_string(),
        },
        CapabilityItem {
            id: "bundled_python".to_string(),
            label: "私有离线 Python 与声音模型".to_string(),
            level: "degradable".to_string(),
            status: if py_exists { "ok" } else { "missing" }.to_string(),
            detail: if py_exists {
                "检测到 engines/TrainingVoiceOffline/runtime/python/python.exe。".to_string()
            } else {
                "未检测到离线语音运行时，仍可导入文本与编辑讲稿，暂不可本地合成声音。".to_string()
            },
            repair_hint: "将离线 CPU 运行时放入 engines/TrainingVoiceOffline/runtime/ 并运行 verify_runtime.py。".to_string(),
        },
        CapabilityItem {
            id: "ffmpeg".to_string(),
            label: "FFmpeg / ffprobe 媒体封装".to_string(),
            level: "degradable".to_string(),
            status: if ffmpeg_exists { "ok" } else { "missing" }.to_string(),
            detail: if ffmpeg_exists {
                "检测到内置 FFmpeg。".to_string()
            } else {
                "未检测到内置 FFmpeg，暂不可渲染样片或整课视频。".to_string()
            },
            repair_hint: "补齐 engines/TrainingVoiceOffline/runtime/ffmpeg/bin/。".to_string(),
        },
        CapabilityItem {
            id: "office_com".to_string(),
            label: "PowerPoint 高保真自动导页".to_string(),
            level: "degradable".to_string(),
            status: office_status.0.to_string(),
            detail: office_status.1.to_string(),
            repair_hint: "安装桌面版 PowerPoint，或在导入阶段手动选择逐页 1920x1080 PNG。".to_string(),
        },
        CapabilityItem {
            id: "runtime_manifest".to_string(),
            label: "运行时与技能清单".to_string(),
            level: "required".to_string(),
            status: if manifest_exists { "ok" } else { "missing" }.to_string(),
            detail: if manifest_exists {
                "resources/runtime-manifest 清单可用。".to_string()
            } else {
                "缺少 runtime-manifest 清单文件。".to_string()
            },
            repair_hint: "从仓库根核对 resources/runtime-manifest/。".to_string(),
        },
    ];

    Ok(IpcResponse::success(
        RuntimeProbeResult {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            read_only_store: state.store.is_read_only(),
            capabilities,
        },
        None,
        None,
    ))
}

#[tauri::command]
async fn project_list(
    state: State<'_, Arc<AppState>>,
) -> Result<IpcResponse<Vec<ProjectSummary>>, String> {
    match state.store.list_projects(false).await {
        Ok(list) => Ok(IpcResponse::success(list, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "STORE_ERROR",
            e.to_string(),
            true,
            Some("重试加载项目列表"),
        )),
    }
}

#[tauri::command]
async fn project_open(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::OpenBody>,
) -> Result<IpcResponse<project::Opened>, String> {
    Ok(project::open(&state.store, req).await)
}

#[tauri::command]
async fn project_save_workspace(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::Workspace>,
) -> Result<IpcResponse<u32>, String> {
    Ok(project::save_workspace(&state.store, req).await)
}

#[tauri::command]
async fn project_create(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ProjectCreateBody>,
) -> Result<IpcResponse<ProjectSummary>, String> {
    create_in_store(&state.store, req).await
}

async fn create_in_store(
    store: &StudioStore,
    req: IpcRequest<ProjectCreateBody>,
) -> Result<IpcResponse<ProjectSummary>, String> {
    if req.v != IPC_PROTOCOL_VERSION
        || req.body.title != req.body.draft.title
        || req.body.source_sha256 != req.body.draft.source_sha256
    {
        return Ok(IpcResponse::failure(
            "INVALID_PROJECT",
            "项目名称、来源或协议版本与草稿不一致",
            false,
            None,
        ));
    }
    if let Err(v) = validate_draft(&req.body.draft) {
        let msg = v
            .issues()
            .first()
            .map(|i| i.message.clone())
            .unwrap_or_else(|| "draft validation failed".to_string());
        return Ok(IpcResponse::failure(
            "VALIDATION_FAILED",
            msg,
            false,
            Some("修正草稿错误后重试"),
        ));
    }
    match store
        .create_project(&req.body.title, &req.body.source_sha256, &req.body.draft)
        .await
    {
        Ok(proj) => Ok(IpcResponse::success(proj, Some(1), Some(1))),
        Err(e) => Ok(project::error(e)),
    }
}

#[tauri::command]
async fn draft_save(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<DraftSaveBody>,
) -> Result<IpcResponse<u32>, String> {
    save_in_store(&state.store, req).await
}

async fn save_in_store(
    store: &StudioStore,
    req: IpcRequest<DraftSaveBody>,
) -> Result<IpcResponse<u32>, String> {
    let (Some(project_id), Some(base_rev), Some(seq)) = (
        req.project_id
            .as_deref()
            .filter(|id| project::valid_id(id) && req.v == IPC_PROTOCOL_VERSION),
        req.base_revision,
        req.draft_seq,
    ) else {
        return Ok(IpcResponse::failure(
            "MISSING_VERSION_LOCK",
            "project_id, base_revision, and draft_seq are required",
            false,
            None,
        ));
    };
    if let Err(v) = validate_draft(&req.body.draft) {
        let msg = v
            .issues()
            .first()
            .map(|i| i.message.clone())
            .unwrap_or_else(|| "draft validation failed".to_string());
        return Ok(IpcResponse::failure(
            "VALIDATION_FAILED",
            msg,
            false,
            Some("检查讲稿字段"),
        ));
    }
    match store
        .find_by_source_sha(&req.body.draft.source_sha256)
        .await
    {
        Ok(projects)
            if projects
                .iter()
                .any(|p| p.id == project_id && p.archived_at.is_none()) => {}
        Ok(_) => {
            return Ok(IpcResponse::failure(
                "INVALID_PROJECT",
                "草稿来源与目标项目不匹配，未写入",
                false,
                None,
            ))
        }
        Err(e) => return Ok(project::error(e)),
    }
    match store
        .save_draft(project_id, base_rev, seq, &req.body.draft)
        .await
    {
        Ok(new_seq) => Ok(IpcResponse::success(new_seq, Some(base_rev), Some(new_seq))),
        Err(e) => Ok(project::error(e)),
    }
}

#[tauri::command]
async fn job_start(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<JobStartBody>,
) -> Result<IpcResponse<JobSnapshot>, String> {
    let (Some(project_id), Some(rev)) = (req.project_id.as_deref(), req.base_revision) else {
        return Ok(IpcResponse::failure(
            "INVALID_ARGS",
            "project_id and base_revision are required",
            false,
            None,
        ));
    };
    match state
        .jobs
        .start_job(&req.request_id, project_id, rev, &req.body.kind)
        .await
    {
        Ok((snap, replayed)) => {
            if !replayed {
                if let Ok(ev) = state
                    .jobs
                    .record_event(
                        &snap.job_id,
                        "queued",
                        "queued",
                        None,
                        0,
                        None,
                        "job_queued",
                    )
                    .await
                {
                    let _ = app.emit("studio://job", &ev);
                }
            }
            Ok(IpcResponse::success(snap, Some(rev), None))
        }
        Err(e) => Ok(IpcResponse::failure(
            "JOB_START_FAILED",
            e.to_string(),
            false,
            None,
        )),
    }
}

#[tauri::command]
async fn job_events(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<JobEventsBody>,
) -> Result<IpcResponse<Vec<JobEvent>>, String> {
    match state
        .jobs
        .events_after(&req.body.job_id, req.body.after_seq)
        .await
    {
        Ok(events) => Ok(IpcResponse::success(events, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "JOB_EVENTS_FAILED",
            e.to_string(),
            true,
            None,
        )),
    }
}

#[tauri::command]
async fn deck_snapshot(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<DeckSnapshotBody>,
) -> Result<IpcResponse<DeckSnapshot>, String> {
    let safe_slug: String = req
        .body
        .project_slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let snap_dir = state
        .data_dir
        .join("snapshots")
        .join(if safe_slug.is_empty() {
            "deck"
        } else {
            &safe_slug
        });
    match snapshot_pptx(&req.body.source_path, &snap_dir) {
        Ok(snap) => Ok(IpcResponse::success(snap, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "DECK_SNAPSHOT_FAILED",
            e.to_string(),
            false,
            Some("仅支持未加密且不含宏的 .pptx 课件"),
        )),
    }
}

fn encode_base64_std(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn render_office(snapshot_dir: &std::path::Path, parsed: &ParsedDeckResult) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    // Embed the reviewed helper. Never discover executable scripts by walking
    // upwards from the current directory or from the presentation's location.
    let script = concat!(
        "& {\n",
        include_str!("../../../adapters/office/export_slides.ps1"),
        "\n} -InputPptx $env:STUDIO_PPTX -OutputDir $env:STUDIO_SLIDES ",
        "-ExpectedSlideIds $env:STUDIO_IDS -Width 1920 -Height 1080"
    );
    let ids = parsed
        .slides
        .iter()
        .map(|s| s.slide_id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let pending = snapshot_dir.join("slides.pending");
    let Some(system_root) = std::env::var_os("SystemRoot") else {
        return;
    };
    let powershell =
        PathBuf::from(system_root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let Ok(mut helper) = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("STUDIO_PPTX", &parsed.snapshot.snapshot_path)
        .env("STUDIO_SLIDES", &pending)
        .env("STUDIO_IDS", ids)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        match helper.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    // Only a complete identity check publishes these images.
                    let _ = std::fs::rename(pending, snapshot_dir.join("slides"));
                }
                return;
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            _ => {
                // Never terminate a shared PowerPoint process.
                let _ = helper.kill();
                let _ = helper.wait();
                return;
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn render_office(_: &std::path::Path, _: &ParsedDeckResult) {}
fn decode_base64_std(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 payload".to_string()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1u32 << bits) - 1;
        }
    }
    Ok(out)
}

#[tauri::command]
async fn deck_import_bytes(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<DeckImportBytesBody>,
) -> Result<IpcResponse<ParsedDeckResult>, String> {
    if state.store.is_read_only() {
        return Ok(IpcResponse::failure(
            "READ_ONLY_STORE",
            "项目库只读，未写入课件快照",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    tokio::task::spawn_blocking(move || import_deck(&root, req, render_office))
        .await
        .map_err(|e| e.to_string())
}

fn import_deck(
    root: &std::path::Path,
    req: IpcRequest<DeckImportBytesBody>,
    render: impl FnOnce(&std::path::Path, &ParsedDeckResult),
) -> IpcResponse<ParsedDeckResult> {
    if req.v != IPC_PROTOCOL_VERSION
        || req.body.bytes_base64.len() > (200usize * 1024 * 1024).div_ceil(3) * 4
    {
        return IpcResponse::failure("INVALID_DECK", "协议无效或课件超过 200 MiB", false, None);
    }
    let raw = match decode_base64_std(&req.body.bytes_base64) {
        Ok(bytes) => bytes,
        Err(msg) => return IpcResponse::failure("DECK_DECODE_FAILED", msg, false, None),
    };
    let slug = req.body.project_slug;
    let snapshot_dir = match project::images::allocate_deck(root, &slug) {
        Ok(dir) => dir,
        Err(msg) => return IpcResponse::failure("DECK_DIRECTORY_FAILED", msg, false, None),
    };
    match parse_pptx_bytes(&req.body.file_name, &raw, &snapshot_dir) {
        Ok(mut parsed) => {
            if let Err(err) = project::index_deck(root, &slug, &parsed) {
                return IpcResponse::failure("DECK_INDEX_FAILED", err, true, None);
            }
            render(&snapshot_dir, &parsed);
            project::images::attach(&snapshot_dir, &mut parsed, &Default::default());
            IpcResponse::success(parsed, None, None)
        }
        Err(e) => {
            // Only remove the empty, newly allocated directory. Never a previous import.
            let _ = std::fs::remove_dir(&snapshot_dir);
            IpcResponse::failure(
                "DECK_PARSE_FAILED",
                e.to_string(),
                false,
                Some("仅支持未加密、无宏的 .pptx 课件文件；如为旧版 .ppt 请先另存为 .pptx"),
            )
        }
    }
}

#[tauri::command]
async fn deck_stage_image(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::images::ImageInput>,
) -> Result<IpcResponse<project::images::ImageReceipt>, String> {
    if state.store.is_read_only() || req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "DECK_IMAGE_UNAVAILABLE",
            "项目库只读或协议版本不匹配",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    let result = tokio::task::spawn_blocking(move || project::images::stage(&root, req.body))
        .await
        .map_err(|e| e.to_string())?;
    Ok(match result {
        Ok(receipt) => IpcResponse::success(receipt, None, None),
        Err(msg) => IpcResponse::failure("DECK_IMAGE_FAILED", msg, true, None),
    })
}

#[tauri::command]
async fn speaker_import(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SpeakerImportBody>,
) -> Result<IpcResponse<VerifiedSpeakerProfile>, String> {
    let mut reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    match reg.import_with_attestation(
        req.body.input,
        req.body.operator_confirmed,
        &req.body.operator_name,
    ) {
        Ok(profile) => Ok(IpcResponse::success(profile, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "SPEAKER_AUTH_FAILED",
            e.to_string(),
            false,
            Some("请核对录音时长与操作者授权确认"),
        )),
    }
}

#[tauri::command]
async fn speaker_revoke(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SpeakerRevokeBody>,
) -> Result<IpcResponse<u32>, String> {
    let mut reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    match reg.revoke(&req.body.speaker_id) {
        Ok(new_rev) => Ok(IpcResponse::success(new_rev, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "SPEAKER_REVOKE_FAILED",
            e.to_string(),
            false,
            None,
        )),
    }
}

#[tauri::command]
async fn model_store_key(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ModelKeyStoreBody>,
) -> Result<IpcResponse<CredentialRecord>, String> {
    let mut vault = state
        .credentials
        .lock()
        .map_err(|_| "credential vault lock poisoned".to_string())?;
    match vault.store_key(
        &req.body.profile_id,
        &req.body.base_url,
        &req.body.raw_secret,
    ) {
        Ok(rec) => Ok(IpcResponse::success(rec, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "CREDENTIAL_STORE_FAILED",
            e.to_string(),
            false,
            Some("请提供有效的 HTTPS 域名与非空 API Key"),
        )),
    }
}

#[tauri::command]
async fn model_authorize_scope(
    req: IpcRequest<OutboundScopeRequest>,
) -> Result<IpcResponse<ScopeGrant>, String> {
    // Local confirmation only. Do not create a call, reserve usage, or touch the network.
    if req.v != IPC_PROTOCOL_VERSION || req.body.task != "course_draft" {
        return Ok(IpcResponse::failure(
            "SCOPE_AUTH_FAILED",
            "授权请求版本或任务不匹配",
            false,
            None,
        ));
    }
    match req.body.authorize() {
        Ok(grant) => Ok(IpcResponse::success(grant, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "SCOPE_AUTH_FAILED",
            e.to_string(),
            false,
            Some("请核对课件、页面范围、服务地址、模型和预算"),
        )),
    }
}

#[tauri::command]
async fn director_import_markdown(
    req: IpcRequest<MarkdownImportBody>,
) -> Result<IpcResponse<ManualImportResult>, String> {
    match import_markdown_script(
        &req.body.title,
        &req.body.audience,
        &req.body.source_sha256,
        req.body.deck_page_count,
        &req.body.markdown,
    ) {
        Ok(res) => Ok(IpcResponse::success(res, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "MARKDOWN_IMPORT_FAILED",
            e.to_string(),
            false,
            Some("请使用 # 第 N 页 标题标注每一页讲稿"),
        )),
    }
}

#[tauri::command]
async fn director_freeze_course(
    req: IpcRequest<FreezeCourseBody>,
) -> Result<IpcResponse<FrozenCourseBinding>, String> {
    let reviewed_pages: BTreeSet<u32> = req.body.reviewed_pages.into_iter().collect();
    match freeze_reviewed_course(
        &req.body.course,
        &ContentReviewEvidence {
            reviewer: req.body.reviewer,
            reviewed_pages,
        },
    ) {
        Ok(binding) => Ok(IpcResponse::success(binding, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "FREEZE_FAILED",
            e.to_string(),
            false,
            Some("请完成全部页面核对并修正校验错误"),
        )),
    }
}

#[tauri::command]
async fn media_select_sample(
    req: IpcRequest<SampleSelectBody>,
) -> Result<IpcResponse<SampleManifest>, String> {
    let manifest = select_representative_units(&req.body.course, &req.body.extra_ids);
    Ok(IpcResponse::success(manifest, None, None))
}

#[tauri::command]
async fn media_run_qc(req: IpcRequest<MachineQcBody>) -> Result<IpcResponse<QcReport>, String> {
    match run_machine_qc(&QcCheckInput {
        expected_plan_sha256: req.body.expected_plan_sha256,
        actual_plan_sha256: req.body.actual_plan_sha256,
        video_decodable: req.body.video_decodable,
        black_frame_at_ms: req.body.black_frame_at_ms,
        expected_unit_ids: req.body.expected_unit_ids,
        present_wav_unit_ids: req.body.present_wav_unit_ids,
        srt_content: req.body.srt_content,
    }) {
        Ok(report) => Ok(IpcResponse::success(report, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "QC_BLOCKED",
            e.to_string(),
            false,
            Some("修复阻塞项后重新运行机器终检"),
        )),
    }
}

#[tauri::command]
async fn export_deliver_bundle(
    req: IpcRequest<ExportDeliverBody>,
) -> Result<IpcResponse<ExportDeliverResult>, String> {
    let source_files = req
        .body
        .source_files
        .into_iter()
        .map(|(rel, p)| (rel, PathBuf::from(p)))
        .collect();
    match deliver_bundle(&ExportRequest {
        bundle_name: req.body.bundle_name,
        source_files,
        output_parent_dir: PathBuf::from(req.body.output_parent_dir),
        collision_policy: req.body.collision_policy,
        current_media_bundle_sha256: req.body.current_media_bundle_sha256,
        primary_review: req.body.primary_review,
    }) {
        Ok((target_dir, index)) => Ok(IpcResponse::success(
            ExportDeliverResult {
                target_dir: target_dir.to_string_lossy().to_string(),
                index,
            },
            None,
            None,
        )),
        Err(e) => Ok(IpcResponse::failure(
            "EXPORT_BLOCKED",
            e.to_string(),
            false,
            Some("请完成全部主审场景并确认文件清单"),
        )),
    }
}

#[allow(unused_variables)]
fn synthesize_preview_wav_bytes(
    data_dir: &std::path::Path,
    unit_id: &str,
    page: u32,
    text: &str,
    speed: f32,
) -> Result<(Vec<u8>, u64, String), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("当前页讲稿为空，无法合成试听语音".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let preview_dir = data_dir.join("previews");
        std::fs::create_dir_all(&preview_dir).map_err(|e| e.to_string())?;
        let safe_id: String = unit_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let txt_path = preview_dir.join(format!("p{page}_{safe_id}.txt"));
        let wav_path = preview_dir.join(format!("p{page}_{safe_id}.wav"));
        std::fs::write(&txt_path, trimmed.as_bytes()).map_err(|e| e.to_string())?;

        // Map playback speed (0.75..1.5) to Windows SAPI rate (-3..4)
        let sapi_rate = ((speed - 1.0) * 8.0).round().clamp(-4.0, 4.0) as i32;
        let ps_script = r#"
param([string]$TxtPath, [string]$WavPath, [int]$Rate)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voices = $synth.GetInstalledVoices() | Where-Object { $_.Enabled }
$zh = $voices | Where-Object { $_.VoiceInfo.Culture.Name -like 'zh*' } | Select-Object -First 1
if ($zh) {
  $synth.SelectVoice($zh.VoiceInfo.Name)
  Write-Output ("VOICE:" + $zh.VoiceInfo.Name)
} else {
  $first = $voices | Select-Object -First 1
  if ($first) {
    $synth.SelectVoice($first.VoiceInfo.Name)
    Write-Output ("VOICE:" + $first.VoiceInfo.Name)
  }
}
$synth.Volume = 100
$synth.Rate = $Rate
$text = [System.IO.File]::ReadAllText($TxtPath, [System.Text.Encoding]::UTF8)
$synth.SetOutputToWaveFile($WavPath)
$synth.Speak($text)
$synth.SetOutputToNull()
$synth.Dispose()
"#;
        let ps_path = preview_dir.join("synth_preview.ps1");
        std::fs::write(&ps_path, ps_script.as_bytes()).map_err(|e| e.to_string())?;

        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&ps_path)
            .arg("-TxtPath")
            .arg(&txt_path)
            .arg("-WavPath")
            .arg(&wav_path)
            .arg("-Rate")
            .arg(sapi_rate.to_string())
            .output()
            .map_err(|e| format!("无法启动 Windows 语音合成: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("语音合成失败: {}", stderr.trim()));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let voice_name = stdout
            .lines()
            .find_map(|l| l.trim().strip_prefix("VOICE:"))
            .unwrap_or("System.Speech")
            .to_string();

        let wav_bytes = std::fs::read(&wav_path).map_err(|e| e.to_string())?;
        if wav_bytes.len() < 44 {
            return Err("生成的 WAV 文件不完整".to_string());
        }
        let byte_rate =
            u32::from_le_bytes([wav_bytes[28], wav_bytes[29], wav_bytes[30], wav_bytes[31]]) as u64;
        let data_offset = wav_bytes
            .windows(4)
            .position(|w| w == b"data")
            .map(|pos| pos + 8)
            .unwrap_or(44)
            .min(wav_bytes.len());
        let pcm = &wav_bytes[data_offset..];
        let peak = pcm
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        if peak == 0 {
            return Err(format!(
                "语音引擎（{voice_name}）生成了静音音频，请检查 Windows 设置 → 时间和语言 → 语音 是否已安装中文语音包"
            ));
        }
        let data_len = pcm.len() as u64;
        let duration_ms = if byte_rate > 0 {
            (data_len * 1000) / byte_rate
        } else {
            (trimmed.chars().count() as u64)
                .saturating_mul(180)
                .max(1500)
        };
        Ok((
            wav_bytes,
            duration_ms.max(500),
            format!("windows_sapi ({voice_name})"),
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let est_ms = (trimmed.chars().count() as u64)
            .saturating_mul(180)
            .clamp(1500, 30_000);
        Ok((
            b"RIFF$\x00\x00\x00WAVEfmt ".to_vec(),
            est_ms,
            "stub_non_windows".to_string(),
        ))
    }
}

#[tauri::command]
async fn media_synthesize_preview(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SynthesizePreviewBody>,
) -> Result<IpcResponse<SynthesizePreviewResult>, String> {
    let data_dir = state.data_dir.clone();
    let unit_id = req.body.unit_id.clone();
    let page = req.body.page;
    let text = req.body.text.clone();
    let speed = req.body.speed;

    let res = tokio::task::spawn_blocking(move || {
        synthesize_preview_wav_bytes(&data_dir, &unit_id, page, &text, speed)
    })
    .await
    .map_err(|e| e.to_string())?;

    match res {
        Ok((wav_bytes, duration_ms, engine)) => {
            let b64 = encode_base64_std(&wav_bytes);
            Ok(IpcResponse::success(
                SynthesizePreviewResult {
                    unit_id: req.body.unit_id,
                    page,
                    audio_data_url: format!("data:audio/wav;base64,{b64}"),
                    duration_ms,
                    engine,
                },
                None,
                None,
            ))
        }
        Err(msg) => Ok(IpcResponse::failure(
            "PREVIEW_SYNTH_FAILED",
            msg,
            true,
            Some("请检查 Windows 系统中文语音包或稍后重试"),
        )),
    }
}

#[tauri::command]
async fn media_export_audio(
    req: IpcRequest<StandaloneAudioExportBody>,
) -> Result<IpcResponse<AudioExportReceipt>, String> {
    match verify_standalone_audio(&AudioExportInput {
        receipt_guard_passed: req.body.receipt_guard_passed,
        audio_bytes: req.body.audio_bytes,
        duration_ms: req.body.duration_ms,
        peak_amplitude: req.body.peak_amplitude,
        full_script: req.body.full_script,
    }) {
        Ok(receipt) => Ok(IpcResponse::success(receipt, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "STANDALONE_AUDIO_BLOCKED",
            e.to_string(),
            false,
            Some("请先完成讲师自检与回执校验，并确保讲稿与音频非静音"),
        )),
    }
}

#[tauri::command]
async fn legacy_inspect_project(
    req: IpcRequest<LegacyInspectBody>,
) -> Result<IpcResponse<LegacyProjectInspection>, String> {
    let res = inspect_legacy_project(std::path::Path::new(&req.body.dir_path));
    Ok(IpcResponse::success(res, None, None))
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("zhike-studio"));
            let app_root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let opened = tauri::async_runtime::block_on(StudioStore::open(&data_dir))
                .expect("failed to open studio local SQLite store");
            let store = opened.store;
            let jobs = JobManager::new(store.clone());
            app.manage(Arc::new(AppState {
                store,
                jobs,
                tokens: FileRefRegistry::new(),
                speakers: Mutex::new(SpeakerRegistry::default()),
                credentials: Mutex::new(CredentialVault::default()),
                app_root,
                data_dir,
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            runtime_probe,
            project_list,
            project_open,
            project_save_workspace,
            project_create,
            draft_save,
            job_start,
            job_events,
            deck_snapshot,
            deck_import_bytes,
            deck_stage_image,
            speaker_import,
            speaker_revoke,
            model_store_key,
            model_authorize_scope,
            director_import_markdown,
            director_freeze_course,
            media_select_sample,
            media_run_qc,
            export_deliver_bundle,
            media_synthesize_preview,
            media_export_audio,
            legacy_inspect_project
        ])
        .run(tauri::generate_context!())
        .expect("error while running 智课工坊 desktop application");
}
