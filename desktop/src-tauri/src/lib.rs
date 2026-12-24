//! Tauri 2 backend exposing strictly named, versioned IPC commands wired to
//! all 8 core Studio crates (domain, store, jobs, engine, models, director, media, export).

mod delivery;
mod legacy_commands;
mod native_checkpoint;
mod project;
mod render_inputs;
mod render_worker;
mod review_delivery;
mod model_flow;
mod sample_preview;
mod voice_draft;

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
    run_machine_qc, select_representative_units, QcCheckInput, QcReport, SampleManifest,
};
use studio_models::{CredentialRecord, CredentialVault, OutboundScopeRequest, ScopeGrant};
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
    pub job_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDeliverBody {
    pub job_id: String,
    pub bundle_name: String,
    pub output_dir_token: String,
    pub collision_policy: CollisionPolicy,
    pub confirmed_index_sha256: Option<String>,
    pub qc_receipt_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportDeliverResult {
    pub history_recorded: bool,
    pub target_dir: String,
    pub index: DeliveryIndex,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SynthesizePreviewBody {
    pub speaker_id: String,
    pub speaker_rev: u32,
    pub unit_id: String,
    pub page: u32,
    pub text: String,
    #[serde(default = "default_preview_speed")]
    pub speed: f64,
}

fn default_preview_speed() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize)]
pub struct SynthesizePreviewResult {
    pub alignment_status: &'static str,
    pub unit_id: String,
    pub page: u32,
    pub audio_data_url: String,
    pub duration_ms: u64,
    pub engine: String,
    pub speaker_id: String,
    pub speaker_rev: u32,
    pub needs_review: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandaloneAudioExportBody {
    pub speaker_id: String,
    pub speaker_rev: u32,
    pub full_script: String,
    #[serde(default)]
    pub glossary: String,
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

    Ok(IpcResponse::success(probe_snapshot(&state, &req.body), None, None))
}

fn probe_snapshot(state: &AppState, options: &ProbeRequestBody) -> RuntimeProbeResult {
    let engine_root = state.app_root.join("engines/TrainingVoiceOffline");
    let py_exists = !options.simulate_missing_runtime
        && engine_root.join("runtime/python/python.exe").is_file();
    let ffmpeg_exists = !options.simulate_missing_runtime
        && engine_root.join("runtime/ffmpeg/bin/ffmpeg.exe").is_file();
    let manifest_exists = state
        .app_root
        .join("resources/runtime-manifest/windows-cpu.json")
        .is_file();

    let office_status = if options.simulate_missing_office {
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

    RuntimeProbeResult {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            read_only_store: state.store.is_read_only(),
            capabilities,
        }
}

#[tauri::command]
async fn diagnostics_export(state: State<'_, Arc<AppState>>, req: IpcRequest<()>) -> Result<IpcResponse<Option<String>>, String> {
    if req.v != IPC_PROTOCOL_VERSION || req.project_id.is_some() || req.base_revision.is_some() || req.draft_seq.is_some() {
        return Err("诊断导出请求无效。".into());
    }
    let snapshot = probe_snapshot(&state, &ProbeRequestBody { simulate_missing_office:false, simulate_missing_runtime:false });
    let file = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
        let Some(dir) = review_delivery::select_directory("选择脱敏诊断包保存目录")? else { return Ok(None) };
        let states = snapshot.capabilities.iter().map(|c|(c.id.as_str(),c.status.as_str())).collect::<Vec<_>>();
        studio_export::diagnostics::write_snapshot(&dir, snapshot.read_only_store, &states)
            .map(Some).map_err(|_|"诊断包未保存，请选择有写入权限的目录。".to_string())
    }).await.map_err(|_|"无法完成本地诊断导出。")??;
    Ok(IpcResponse::success(file,None,None))
}

#[tauri::command]
async fn project_list(
    state: State<'_, Arc<AppState>>,
    include_archived: Option<bool>,
) -> Result<IpcResponse<Vec<ProjectSummary>>, String> {
    match state
        .store
        .list_projects(include_archived.unwrap_or(false))
        .await
    {
        Ok(list) => Ok(IpcResponse::success(list, None, None)),
        Err(e) => Ok(IpcResponse::failure(
            "STORE_ERROR",
            e.to_string(),
            true,
            Some("重试加载项目列表"),
        )),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveBody {
    archived: bool,
    expected_update: String,
}

#[tauri::command]
async fn project_set_archived(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ArchiveBody>,
) -> Result<IpcResponse<String>, String> {
    let Some(id) = req.project_id.as_deref().filter(|id| {
        req.v == IPC_PROTOCOL_VERSION
            && project::valid_id(id)
            && !req.body.expected_update.is_empty()
    }) else {
        return Ok(IpcResponse::failure(
            "INVALID_PROJECT",
            "项目或列表版本无效",
            false,
            None,
        ));
    };
    Ok(
        match state
            .store
            .set_project_archived(id, Some(&req.body.expected_update), req.body.archived)
            .await
        {
            Ok(at) => IpcResponse::success(at, None, None),
            Err(e) => project::error(e),
        },
    )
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
    Ok(render_worker::start(&app, state.inner().clone(), req).await)
}

#[tauri::command]
async fn job_events(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<JobEventsBody>,
) -> Result<IpcResponse<Vec<JobEvent>>, String> {
    Ok(delivery::events(&state.jobs, req).await)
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
            if let Err(err) = project::images::record_native_images(&snapshot_dir, &parsed) {
                return IpcResponse::failure("DECK_IMAGE_INDEX_FAILED", err, true, None);
            }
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

#[derive(Debug, Clone, Deserialize)]
struct PresetVoiceManifest {
    presets: Vec<PresetVoiceEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct PresetVoiceEntry {
    id: String,
    display_name: String,
    #[serde(default)]
    role: String,
    file: String,
    reference_text: String,
}

fn locate_presets_dir(app_root: &std::path::Path, resource_dir: Option<&std::path::Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(res) = resource_dir {
        candidates.push(res.join("voices").join("presets"));
        candidates.push(res.join("resources").join("voices").join("presets"));
    }
    candidates.push(app_root.join("resources").join("voices").join("presets"));
    if let Some(p) = app_root.parent() {
        candidates.push(p.join("resources").join("voices").join("presets"));
        if let Some(pp) = p.parent() {
            candidates.push(pp.join("resources").join("voices").join("presets"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(6) {
            candidates.push(ancestor.join("resources").join("voices").join("presets"));
        }
    }
    candidates.into_iter().find(|d| d.join("presets.json").is_file())
}

fn load_preset_speakers(
    reg: &mut SpeakerRegistry,
    app_root: &std::path::Path,
    resource_dir: Option<&std::path::Path>,
) {
    let Some(dir) = locate_presets_dir(app_root, resource_dir) else {
        return;
    };
    let Ok(raw) = std::fs::read_to_string(dir.join("presets.json")) else {
        return;
    };
    let Ok(manifest) = serde_json::from_str::<PresetVoiceManifest>(&raw) else {
        return;
    };
    for entry in manifest.presets {
        if entry.file.contains(['/', '\\']) || entry.file.contains("..") {
            continue;
        }
        let Ok(bytes) = std::fs::read(dir.join(&entry.file)) else {
            continue;
        };
        let label = if entry.role.trim().is_empty() {
            "内置预置音色".to_string()
        } else {
            entry.role.clone()
        };
        let _ = reg.import_with_attestation(
            LegacySpeakerInput {
                id: entry.id,
                display_name: entry.display_name,
                external_authorized_flag: false,
                reference_text: entry.reference_text,
                reference_audio_bytes: bytes,
            },
            true,
            &label,
        );
    }
}

#[tauri::command]
async fn speaker_list(
    state: State<'_, Arc<AppState>>,
) -> Result<IpcResponse<Vec<VerifiedSpeakerProfile>>, String> {
    let reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    Ok(IpcResponse::success(reg.list_active(), None, None))
}

#[tauri::command]
async fn speaker_import(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SpeakerImportBody>,
) -> Result<IpcResponse<VerifiedSpeakerProfile>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "讲师请求版本不匹配。".to_string(),
            false,
            None,
        ));
    }
    let mut reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    match reg.import_with_attestation(
        req.body.input,
        req.body.operator_confirmed,
        &req.body.operator_name,
    ) {
        Ok(profile) => {
            // A prior read-only grant must not survive a replacement import. No
            // recording, transcript or authority to synthesize is persisted.
            if let Err(err) = native_checkpoint::clear(
                &state.data_dir,
                native_checkpoint::Kind::PlaybackGrant,
                &profile.id,
            ) {
                let _ = reg.revoke(&profile.id);
                return Ok(IpcResponse::failure(
                    "PLAYBACK_GRANT_FAILED",
                    err,
                    true,
                    None,
                ));
            }
            native_checkpoint::remember_speaker(&state, &profile);
            Ok(IpcResponse::success(profile, None, None))
        }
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
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "讲师请求版本不匹配。".to_string(),
            false,
            None,
        ));
    }
    let mut reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    let old = native_checkpoint::read::<native_checkpoint::PlaybackGrant>(
        &state.data_dir,
        native_checkpoint::Kind::PlaybackGrant,
        &req.body.speaker_id,
    );
    // Delete the protected playback-only record before acknowledging revoke,
    // including after a process restart when no live TTS grant exists.
    native_checkpoint::clear(
        &state.data_dir,
        native_checkpoint::Kind::PlaybackGrant,
        &req.body.speaker_id,
    )?;
    if let (Err(studio_engine::SpeakerAuthorizationError::NotFound(_)), Some(old)) =
        (reg.verify_active_for_job(&req.body.speaker_id, 1), old)
    {
        return Ok(IpcResponse::success(
            old.revision.saturating_add(1),
            None,
            None,
        ));
    }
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
    if req.v != IPC_PROTOCOL_VERSION || state.store.is_read_only() {
        return Ok(IpcResponse::failure(
            "CREDENTIAL_STORE_FAILED",
            "只读或请求版本不符。",
            false,
            None,
        ));
    }
    let saved = studio_models::os_key::target(&req.body.profile_id, &req.body.base_url)
        .and_then(|target| studio_models::os_key::save(&target, req.body.raw_secret.trim()));
    if let Err(e) = saved {
        return Ok(IpcResponse::failure(
            "CREDENTIAL_STORE_FAILED",
            e,
            false,
            None,
        ));
    }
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
async fn media_run_qc(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<QcReport>, String> {
    if !review_delivery::matches_inputs(&state, &receipts, &req, &req.body.job_id).await {
        return Ok(delivery::unavailable());
    }
    Ok(delivery::recheck(&state.jobs, &receipts, req).await)
}

#[tauri::command]
async fn export_deliver_bundle(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<ExportDeliverBody>,
) -> Result<IpcResponse<ExportDeliverResult>, String> {
    if !review_delivery::matches_inputs(&state, &receipts, &req, &req.body.job_id).await {
        return Ok(delivery::unavailable());
    }
    let id = req.project_id.clone().unwrap_or_default();
    let mut result = delivery::export(&state.jobs, &receipts, &state.tokens, req).await;
    if let IpcResponse::Ok {
        data,
        revision: Some(rev),
        draft_seq: Some(seq),
        ..
    } = &mut result
    {
        let i = &data.index;
        use studio_store::delivery_history::DeliveryRecord;
        data.history_recorded = state
            .store
            .record_native_delivery(
                &id,
                &i.media_bundle_sha256,
                DeliveryRecord {
                    delivered_at: i.exported_at.clone(),
                    version: *rev,
                    seq: *seq,
                    files: i.files.iter().map(|f| f.relative_path.clone()).collect(),
                    delivery_name: std::path::Path::new(&data.target_dir)
                        .file_name()
                        .and_then(|x| x.to_str())
                        .unwrap_or(&i.bundle_name)
                        .to_owned(),
                },
            )
            .await
            .is_ok();
    }
    Ok(result)
}

#[tauri::command]
async fn media_synthesize_preview(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SynthesizePreviewBody>,
) -> Result<IpcResponse<SynthesizePreviewResult>, String> {
    use studio_engine::voice::{synthesize, VoiceMode, VoiceOutput, VoiceRequest};
    let input = req.body;
    if req.v != IPC_PROTOCOL_VERSION || input.unit_id.trim().is_empty() || input.page == 0 {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "试听请求无效。".to_string(),
            false,
            None,
        ));
    }
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| "无法定位应用资源目录。".to_string())?;
    match synthesize(
        &resources,
        &state.data_dir,
        &state.speakers,
        VoiceRequest {
            speaker_id: &input.speaker_id,
            speaker_rev: input.speaker_rev,
            script: &input.text,
            glossary: "",
            speed: input.speed,
            mode: VoiceMode::Preview,
        },
    )
    .await
    {
        Ok(VoiceOutput::Preview {
            wav,
            duration_ms,
            needs_review,
        }) => Ok(IpcResponse::success(
            SynthesizePreviewResult {
                alignment_status: "audition_only",
                unit_id: input.unit_id,
                page: input.page,
                audio_data_url: format!("data:audio/wav;base64,{}", encode_base64_std(&wav)),
                duration_ms,
                engine: "本机 GPT-SoVITS".to_string(),
                speaker_id: input.speaker_id,
                speaker_rev: input.speaker_rev,
                needs_review,
            },
            None,
            None,
        )),
        Ok(_) => Err("收到错误的音频输出类型。".into()),
        Err(msg) => Ok(IpcResponse::failure(
            "PREVIEW_SYNTH_FAILED",
            msg,
            true,
            Some("请检查离线组件和已授权的讲师录音。"),
        )),
    }
}

#[tauri::command]
async fn media_export_audio(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<StandaloneAudioExportBody>,
) -> Result<IpcResponse<studio_engine::voice::PublishedAudio>, String> {
    use studio_engine::voice::{synthesize, VoiceMode, VoiceOutput, VoiceRequest};
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "配音请求版本不匹配。".to_string(),
            false,
            None,
        ));
    }
    let input = req.body;
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| "无法定位应用资源目录。".to_string())?;
    match synthesize(
        &resources,
        &state.data_dir,
        &state.speakers,
        VoiceRequest {
            speaker_id: &input.speaker_id,
            speaker_rev: input.speaker_rev,
            script: &input.full_script,
            glossary: &input.glossary,
            speed: 1.0,
            mode: VoiceMode::Standalone,
        },
    )
    .await
    {
        Ok(VoiceOutput::Standalone(receipt)) => Ok(IpcResponse::success(receipt, None, None)),
        Ok(_) => Err("收到错误的音频输出类型。".into()),
        Err(msg) => Ok(IpcResponse::failure(
            "STANDALONE_AUDIO_BLOCKED",
            msg,
            true,
            Some("请检查本机离线模型、授权录音和讲稿。"),
        )),
    }
}

#[cfg(test)]
#[test]
fn audio_ipc_rejects_renderer_supplied_receipts_and_paths() {
    let valid = serde_json::json!({"speaker_id":"test","speaker_rev":1,"full_script":"完整讲稿"});
    assert!(serde_json::from_value::<StandaloneAudioExportBody>(valid.clone()).is_ok());
    for (k, v) in [
        ("receipt_guard_passed", serde_json::json!(true)),
        (
            "audio_bytes",
            serde_json::json!([82, 73, 70, 70, 36, 0, 0, 0]),
        ),
        ("peak_amplitude", serde_json::json!(0.65)),
        ("duration_ms", serde_json::json!(1000)),
        ("output_path", serde_json::json!("fake")),
    ] {
        let mut body = valid.clone();
        body[k] = v;
        assert!(serde_json::from_value::<StandaloneAudioExportBody>(body).is_err());
    }
    assert!(
        serde_json::from_value::<SynthesizePreviewBody>(serde_json::json!({
            "unit_id":"u1","page":1,"text":"no speaker",
        }))
        .is_err()
    );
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
            app.manage(render_worker::WorkerState::initialize(
                &data_dir,
                &jobs,
                store.is_read_only(),
            ));
            app.manage(sample_preview::Samples::default());
            app.manage(delivery::NativeReceipts::default());
            app.manage(model_flow::Runtime::default());
            let resource_dir = app.path().resource_dir().ok();
            let mut speaker_reg = SpeakerRegistry::default();
            load_preset_speakers(&mut speaker_reg, &app_root, resource_dir.as_deref());
            app.manage(Arc::new(AppState {
                store,
                jobs,
                tokens: FileRefRegistry::new(),
                speakers: Mutex::new(speaker_reg),
                credentials: Mutex::new(CredentialVault::default()),
                app_root,
                data_dir,
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            voice_draft::voice_draft_load,
            voice_draft::voice_draft_save,
            runtime_probe,
            diagnostics_export,
            project_list,
            project_set_archived,
            project_open,
            project_save_workspace,
            project_create,
            draft_save,
            job_start,
            job_events,
            render_worker::job_control,
            sample_preview::media_make_sample,
            sample_preview::media_open_sample,
            sample_preview::media_sample_stream_info,
            sample_preview::media_sample_read_chunk,
            native_checkpoint::project_resume_media,
            review_delivery::media_review_info,
            review_delivery::media_review_scene,
            review_delivery::media_open_candidate,
            review_delivery::media_primary_review,
            review_delivery::export_pick_dir,
            deck_snapshot,
            deck_import_bytes,
            deck_stage_image,
            speaker_list,
            speaker_import,
            speaker_revoke,
            model_store_key,
            model_authorize_scope,
            model_flow::model_saved_key,
            model_flow::model_receipts,
            model_flow::model_prepare_send,
            model_flow::model_prepare_probe,
            model_flow::model_drop_ticket,
            model_flow::model_dispatch,
            director_import_markdown,
            director_freeze_course,
            media_select_sample,
            media_run_qc,
            export_deliver_bundle,
            media_synthesize_preview,
            media_export_audio,
            legacy_commands::legacy_pick_folder,
            legacy_commands::legacy_inspect_project,
            legacy_commands::legacy_import_project,
            legacy_commands::legacy_open_copy,
            legacy_commands::legacy_list_copies,
            legacy_commands::legacy_fork_copy,
            project::migration::project_rebind_source,
            project::migration::project_delivery_history,
            project::migration::project_fork_revision
        ])
        .run(tauri::generate_context!())
        .expect("error while running 智课工坊 desktop application");
}
