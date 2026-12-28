//! Tauri 2 backend exposing strictly named, versioned IPC commands wired to
//! all 8 core Studio crates (domain, store, jobs, engine, models, director, media, export).

mod delivery;
mod legacy_commands;
mod model_flow;
mod native_checkpoint;
mod project;
mod render_inputs;
mod render_worker;
mod review_delivery;
mod sample_preview;
mod speech_review;
mod standalone_review;
mod voice_draft;
mod volume_budget;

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
use studio_export::{CollisionPolicy, DeliveryIndex, ExportRequest, PrimaryReviewAttestation};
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
    pub grant: studio_engine::speaker::VoiceGrant,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeakerRevokeBody {
    pub speaker_id: String,
    pub speaker_rev: u32,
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
    pub files_verified: bool,
    pub job_id: String,
    pub qc_receipt_id: String,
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
    #[serde(default)]
    pub source_text: Option<String>,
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
    #[serde(default)]
    pub previous_token: Option<String>,
    #[serde(default)]
    pub diagnostic_token: Option<String>,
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

    let owned = state.inner().clone();
    let snapshot = tokio::task::spawn_blocking(move || probe_snapshot(&owned, &req.body))
        .await
        .map_err(|_| "Runtime probe interrupted")?;
    Ok(IpcResponse::success(snapshot, None, None))
}

fn probe_snapshot(state: &AppState, options: &ProbeRequestBody) -> RuntimeProbeResult {
    let verified = !options.simulate_missing_runtime
        && studio_engine::voice::runtime_root(&state.app_root).is_ok();
    let py_exists = verified;
    let ffmpeg_exists = verified;
    let manifest_exists = verified;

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
async fn diagnostics_export(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<()>,
) -> Result<IpcResponse<Option<String>>, String> {
    if req.v != IPC_PROTOCOL_VERSION
        || req.project_id.is_some()
        || req.base_revision.is_some()
        || req.draft_seq.is_some()
    {
        return Err("诊断导出请求无效。".into());
    }
    let owned = state.inner().clone();
    let snapshot = tokio::task::spawn_blocking(move || {
        probe_snapshot(
            &owned,
            &ProbeRequestBody {
                simulate_missing_office: false,
                simulate_missing_runtime: false,
            },
        )
    })
    .await
    .map_err(|_| "Runtime probe interrupted")?;
    let file = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
        let Some(dir) = review_delivery::select_directory("选择脱敏诊断包保存目录")?
        else {
            return Ok(None);
        };
        let states = snapshot
            .capabilities
            .iter()
            .map(|c| (c.id.as_str(), c.status.as_str()))
            .collect::<Vec<_>>();
        studio_export::diagnostics::write_snapshot(&dir, snapshot.read_only_store, &states)
            .map(Some)
            .map_err(|_| "诊断包未保存，请选择有写入权限的目录。".to_string())
    })
    .await
    .map_err(|_| "无法完成本地诊断导出。")??;
    Ok(IpcResponse::success(file, None, None))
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
    confirm_only: Option<bool>,
) -> Result<IpcResponse<u32>, String> {
    if confirm_only == Some(true) {
        return Ok(project::confirm_workspace(&state.store, req).await);
    }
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
    advance_context: Option<bool>,
    editable_workspace: Option<project::Workspace>,
) -> Result<IpcResponse<u32>, String> {
    save_checked_in_store(
        &state.store,
        req,
        advance_context == Some(true),
        editable_workspace,
    )
    .await
}

#[cfg(test)]
async fn save_in_store(
    store: &StudioStore,
    req: IpcRequest<DraftSaveBody>,
) -> Result<IpcResponse<u32>, String> {
    save_checked_in_store(store, req, false, None).await
}

async fn save_checked_in_store(
    store: &StudioStore,
    req: IpcRequest<DraftSaveBody>,
    context_changed: bool,
    editable_workspace: Option<project::Workspace>,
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
    let edit = match editable_workspace
        .map(|w| project::prepare_edit(store, project_id, base_rev, seq, &req.body.draft, w))
        .transpose()
    {
        Ok(edit) => edit,
        Err(e) => {
            return Ok(IpcResponse::failure(
                "WORKSPACE_SAVE_FAILED",
                e,
                false,
                None,
            ))
        }
    };
    match store
        .save_draft_edit(
            project_id,
            base_rev,
            seq,
            &req.body.draft,
            context_changed,
            edit,
        )
        .await
    {
        Ok(new_seq) => Ok(IpcResponse::success(new_seq, Some(base_rev), Some(new_seq))),
        Err(e) => Ok(project::error(e)),
    }
}

#[derive(serde::Serialize)]
struct StartedProduction {
    start_request_id: String,
    #[serde(flatten)]
    job: JobSnapshot,
}

#[tauri::command]
async fn job_start(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<JobStartBody>,
) -> Result<IpcResponse<StartedProduction>, String> {
    let start_request_id = req.request_id.clone();
    Ok(
        match render_worker::start(&app, state.inner().clone(), req).await {
            IpcResponse::Ok {
                data,
                revision,
                draft_seq,
                ..
            } => IpcResponse::success(
                StartedProduction {
                    start_request_id,
                    job: data,
                },
                revision,
                draft_seq,
            ),
            IpcResponse::Err { ok, error } => IpcResponse::Err { ok, error },
        },
    )
}

#[tauri::command]
async fn job_events(
    state: State<'_, Arc<AppState>>,
    worker: State<'_, render_worker::WorkerState>,
    req: IpcRequest<JobEventsBody>,
) -> Result<IpcResponse<Vec<JobEvent>>, String> {
    if delivery::scope(&req)
        .is_some_and(|(id, r, s)| worker.pending_terminal(&req.body.job_id, id, r, s))
    {
        return Ok(IpcResponse::failure(
            "TERMINAL_WRITE_PENDING",
            "原任务等待保存终态。请检查资料库磁盘或写权限后重新核取。",
            true,
            None,
        ));
    }
    Ok(delivery::events(&state.jobs, req).await)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LaunchLookup {
    start_request_id: String,
}
#[derive(serde::Serialize)]
struct LaunchResult {
    start_request_id: String,
    disposition: &'static str,
    job: Option<JobSnapshot>,
    owner_draft_seq: Option<u32>,
}

#[tauri::command]
async fn job_reconcile_start(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<LaunchLookup>,
) -> Result<IpcResponse<LaunchResult>, String> {
    Ok(reconcile_start_receipt(&state.jobs, req).await)
}

async fn reconcile_start_receipt(
    jobs: &JobManager,
    req: IpcRequest<LaunchLookup>,
) -> IpcResponse<LaunchResult> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return delivery::stale();
    };
    let token = &req.body.start_request_id;
    if !project::valid_id(token) {
        return delivery::stale();
    }
    match jobs.reconcile_production_start(token, id, r, s).await {
        Ok((own, pair)) => {
            let disposition = if own {
                "owned"
            } else if pair.is_some() {
                "other"
            } else {
                "absent"
            };
            let (job, owner_draft_seq) = pair.map(|(a, b)| (Some(a), Some(b))).unwrap_or_default();
            IpcResponse::success(
                LaunchResult {
                    start_request_id: token.clone(),
                    disposition,
                    job,
                    owner_draft_seq,
                },
                Some(r),
                Some(s),
            )
        }
        Err(_) => IpcResponse::failure(
            "START_LOOKUP_UNAVAILABLE",
            "未核实原启动请求，未再次开工。",
            true,
            None,
        ),
    }
}

#[cfg(test)]
#[tokio::test]
async fn r205_native_lookup_scope_and_json_match_the_desktop_protocol() {
    let dir = tempfile::tempdir().unwrap();
    let store = StudioStore::open(dir.path()).await.unwrap().store;
    let d:DraftCourse=serde_json::from_value(serde_json::json!({"schema_version":1,"title":"虚构",
       "audience":"测试","source_sha256":"a".repeat(64),"page_count":1,"chapters":[{"id":1,"title":"章"}],
       "core_items":[{"id":"c","page":1,"text":"项"}],"units":[{"id":"u","page":1,"chapter":1,"kind":"lecture","narration":"测试。","core_ids":["c"]}]})).unwrap();
    let p = store
        .create_project(&d.title, &d.source_sha256, &d)
        .await
        .unwrap();
    let jobs = JobManager::new(store);
    let token = "fixture-launch";
    let (actual, permit) = jobs
        .queue_owned_production(token, &p.id, 1, 1)
        .await
        .unwrap();
    assert!(permit.is_some()); // Lose the acknowledgement after SQLite committed.
    let probe = |start: &str, seq| IpcRequest {
        v: 1,
        request_id: "separate-lookup".into(),
        project_id: Some(p.id.clone()),
        base_revision: Some(1),
        draft_seq: Some(seq),
        body: LaunchLookup {
            start_request_id: start.into(),
        },
    };
    let reply =
        serde_json::to_value(reconcile_start_receipt(&jobs, probe(token, 1)).await).unwrap();
    assert_eq!(reply["data"]["disposition"], "owned");
    assert_eq!(reply["data"]["start_request_id"], token);
    assert_eq!(reply["revision"], 1);
    assert_eq!(reply["draft_seq"], 1);
    assert_eq!(reply["data"]["owner_draft_seq"], 1);
    assert_eq!(reply["data"]["job"]["job_id"], actual.job_id);
    assert_eq!(reply["data"]["job"]["last_seq"], 1);
    let start = serde_json::to_value(StartedProduction {
        start_request_id: token.into(),
        job: actual,
    })
    .unwrap();
    assert_eq!(start["start_request_id"], token);
    assert_eq!(start["job_id"], reply["data"]["job"]["job_id"]);
    let wrong =
        serde_json::to_value(reconcile_start_receipt(&jobs, probe(token, 2)).await).unwrap();
    assert_eq!(wrong["ok"], false);
    let other =
        serde_json::to_value(reconcile_start_receipt(&jobs, probe("another-request", 1)).await)
            .unwrap();
    assert_eq!(other["data"]["disposition"], "other");
    assert_eq!(other["data"]["owner_draft_seq"], 1);
    eprintln!("native serialized recovery job={} event={} permits=1, wrong scope refused, foreign claim not owned",start["job_id"],reply["data"]["job"]["last_seq"]);
}

#[tauri::command]
async fn job_owned_status(
    state: State<'_, Arc<AppState>>,
    worker: State<'_, render_worker::WorkerState>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<JobSnapshot>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if worker.pending_terminal(&req.body.job_id, id, r, s) {
        return Ok(IpcResponse::failure(
            "TERMINAL_WRITE_PENDING",
            "原任务正在补存终态。",
            true,
            None,
        ));
    }
    Ok(
        match state
            .jobs
            .owned_production_status(&req.body.job_id, id, r, s)
            .await
        {
            Ok(j) => IpcResponse::success(j, Some(r), Some(s)),
            Err(_) => delivery::stale(),
        },
    )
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
    let diagnosis = |code: &str| {
        let _ = std::fs::write(snapshot_dir.join("office.status"), code);
    };
    let ids = parsed
        .slides
        .iter()
        .map(|s| s.slide_id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let pending = snapshot_dir.join("slides.pending");
    let Some(system_root) = std::env::var_os("SystemRoot") else {
        diagnosis("helper_unavailable");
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
        diagnosis("helper_unavailable");
        return;
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        match helper.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    // Only a complete identity check publishes these images.
                    diagnosis(
                        if std::fs::rename(pending, snapshot_dir.join("slides")).is_ok() {
                            "ready"
                        } else {
                            "output_failed"
                        },
                    );
                } else {
                    diagnosis(match status.code() {
                        Some(31) => "com_unavailable",
                        Some(32) => "open_failed",
                        Some(33) => "identity_failed",
                        Some(34) => "export_failed",
                        _ => "helper_failed",
                    });
                }
                return;
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            _ => {
                // Never terminate a shared PowerPoint process.
                diagnosis(if std::time::Instant::now() >= deadline {
                    "timeout"
                } else {
                    "wait_failed"
                });
                let _ = helper.kill();
                let _ = helper.wait();
                return;
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn render_office(dir: &std::path::Path, _: &ParsedDeckResult) {
    let _ = std::fs::write(dir.join("office.status"), "com_unavailable");
}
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
async fn deck_export_page_pack(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::page_pack::Query>,
) -> Result<IpcResponse<String>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "DECK_PROTOCOL",
            "请求版本不匹配",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    Ok(
        match tokio::task::spawn_blocking(move || project::page_pack::export(&root, req.body))
            .await
            .map_err(|_| "读取页图包失败".to_string())?
        {
            Ok(v) => IpcResponse::success(v, None, None),
            Err(e) => IpcResponse::failure("DECK_PACK_FAILED", e, true, None),
        },
    )
}
#[tauri::command]
async fn deck_import_page_pack(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::page_pack::Incoming>,
) -> Result<IpcResponse<Vec<project::page_pack::Accepted>>, String> {
    if req.v != IPC_PROTOCOL_VERSION || state.store.is_read_only() {
        return Ok(IpcResponse::failure(
            "DECK_PROTOCOL",
            "项目库只读或协议版本不匹配",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    Ok(
        match tokio::task::spawn_blocking(move || project::page_pack::import(&root, req.body))
            .await
            .map_err(|_| "导入页图包失败".to_string())?
        {
            Ok(v) => IpcResponse::success(v, None, None),
            Err(e) => IpcResponse::failure("DECK_PACK_FAILED", e, true, None),
        },
    )
}
#[tauri::command]
async fn deck_office_status(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::images::PageQuery>,
) -> Result<IpcResponse<String>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "DECK_PROTOCOL",
            "请求版本不匹配",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    Ok(
        match tokio::task::spawn_blocking(move || project::images::diagnostics(&root, req.body))
            .await
            .map_err(|_| "诊断读取失败".to_string())?
        {
            Ok(v) => IpcResponse::success(v, None, None),
            Err(e) => IpcResponse::failure("DECK_OFFICE_FAILED", e, true, None),
        },
    )
}
#[tauri::command]
async fn deck_original_image(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<project::images::PageQuery>,
) -> Result<IpcResponse<Option<String>>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "DECK_PROTOCOL",
            "请求版本不匹配",
            false,
            None,
        ));
    }
    let root = state.data_dir.clone();
    Ok(
        match tokio::task::spawn_blocking(move || project::images::original(&root, req.body))
            .await
            .map_err(|_| "读取原页失败".to_string())?
        {
            Ok(image) => IpcResponse::success(image, None, None),
            Err(message) => IpcResponse::failure("DECK_ORIGINAL_FAILED", message, true, None),
        },
    )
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

// Built-in recordings have no approved channel grants. Never open the legacy
// catalog or its audio. An operator may separately import an authorized voice.
#[derive(Serialize)]
struct SpeakerSummary {
    id: String,
    display_name: String,
    speaker_rev: u32,
    revoked: bool,
    reference_duration_ms: u64,
    grant: studio_engine::speaker::VoiceGrant,
}
#[tauri::command]
async fn speaker_list(
    state: State<'_, Arc<AppState>>,
) -> Result<IpcResponse<Vec<SpeakerSummary>>, String> {
    let reg = state
        .speakers
        .lock()
        .map_err(|_| "speaker registry lock poisoned".to_string())?;
    let rows = reg
        .list_active()
        .into_iter()
        .map(|p| SpeakerSummary {
            id: p.id,
            display_name: p.display_name,
            speaker_rev: p.speaker_rev,
            revoked: p.revoked,
            reference_duration_ms: p.reference_duration_ms,
            grant: p.grant,
        })
        .collect();
    Ok(IpcResponse::success(rows, None, None))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaybackPermissionQuery {
    speaker_id: String,
    speaker_rev: u32,
}
#[tauri::command]
async fn speaker_playback_permission(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<PlaybackPermissionQuery>,
) -> Result<IpcResponse<bool>, String> {
    if req.v != IPC_PROTOCOL_VERSION {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "版本不匹配。",
            false,
            None,
        ));
    }
    let reg = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let previous = reg.verify_use(
        &req.body.speaker_id,
        req.body.speaker_rev,
        studio_engine::speaker::LocalUse::Audition,
    );
    let allowed = matches!(
        previous,
        Err(studio_engine::SpeakerAuthorizationError::NotFound(_))
    ) && native_checkpoint::remembered_voice(
        &state,
        &req.body.speaker_id,
        req.body.speaker_rev,
    )
    .is_some();
    Ok(IpcResponse::success(allowed, None, None))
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
    if state.store.is_read_only() {
        return Ok(IpcResponse::failure(
            "SPEAKER_AUTH_FAILED",
            "当前用户库只读，不能登记声音。",
            true,
            None,
        ));
    }
    let previous = native_checkpoint::read::<native_checkpoint::PlaybackGrant>(
        &state.data_dir,
        native_checkpoint::Kind::PlaybackGrant,
        &req.body.input.id,
    )
    .map_or(0, |old| old.revision);
    match reg.import_scoped(
        req.body.input,
        req.body.operator_confirmed,
        &req.body.operator_name,
        req.body.grant,
        previous,
        uuid::Uuid::new_v4().to_string(),
    ) {
        Ok(profile) => {
            if !native_checkpoint::remember_speaker(&state, &profile) {
                let _ = reg.revoke(&profile.id);
                return Ok(IpcResponse::failure(
                    "PLAYBACK_GRANT_FAILED",
                    "授权记录未保存，不能使用本次录音。",
                    true,
                    None,
                ));
            }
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
    if !project::valid_id(&req.body.speaker_id) {
        return Ok(IpcResponse::failure(
            "INVALID_REQUEST",
            "讲师标识无效。",
            false,
            None,
        ));
    }
    let old = native_checkpoint::read::<native_checkpoint::PlaybackGrant>(
        &state.data_dir,
        native_checkpoint::Kind::PlaybackGrant,
        &req.body.speaker_id,
    );
    let expected = req.body.speaker_rev;
    let matches_revision = reg
        .revision_state(&req.body.speaker_id)
        .or_else(|| old.as_ref().map(|r| (r.revision, r.revoked)))
        .is_some_and(|(actual, retired)| {
            actual == expected || (retired && actual == expected.saturating_add(1))
        });
    if expected == 0 || !matches_revision {
        return Ok(IpcResponse::failure(
            "VOICE_REVISION_CHANGED",
            "声音授权版本已变化，未撤回其他版本。请重新打开声音中心。",
            true,
            None,
        ));
    }
    // Stop in-flight generation and retire plaintext audition cache BEFORE any disk IO that can fail.
    let revision = match reg.revoke(&req.body.speaker_id) {
        Ok(r) => r,
        Err(_) => match old {
            Some(o) => o.revision.saturating_add(1),
            None => {
                return Ok(IpcResponse::failure(
                    "SPEAKER_REVOKE_FAILED",
                    "未找到本机声音授权。",
                    false,
                    None,
                ));
            }
        },
    };
    if !native_checkpoint::retire_speaker(&state, &req.body.speaker_id, revision) {
        let _ = native_checkpoint::clear(
            &state.data_dir,
            native_checkpoint::Kind::PlaybackGrant,
            &req.body.speaker_id,
        );
        return Ok(IpcResponse::failure(
            "SPEAKER_REVOKE_FAILED",
            "当前会话已停止使用；撤回记录未写入，请恢复用户目录可写后重试。",
            true,
            None,
        ));
    }
    Ok(IpcResponse::success(revision, None, None))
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
async fn production_prior_timings(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<serde_json::Value>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state
        .jobs
        .current_production_job(&req.body.job_id, id, r, s)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    let cold = state
        .jobs
        .prior_render_samples(id, &req.body.job_id, "unit_computed")
        .await
        .map_err(|_| "无法读取同项目历史耗时")?;
    let warm = state
        .jobs
        .prior_render_samples(id, &req.body.job_id, "unit_reused")
        .await
        .map_err(|_| "无法读取同项目历史耗时")?;
    Ok(IpcResponse::success(
        serde_json::json!({"unit_computed":cold,"unit_reused":warm}),
        Some(r),
        Some(s),
    ))
}
#[tauri::command]
async fn production_diagnostics_export(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<Option<String>>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state
        .jobs
        .current_production_job(&req.body.job_id, id, r, s)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    let events = state
        .jobs
        .events_after(&req.body.job_id, 0)
        .await
        .map_err(|_| "无法核取本机任务记录")?;
    let mut units = std::collections::BTreeMap::new();
    let rows = events
        .into_iter()
        .map(|e| {
            let next = units.len() as u32 + 1;
            let unit = e.unit_id.map(|id| *units.entry(id).or_insert(next));
            (e.seq, e.stage, e.status, unit, e.done, e.total, e.event)
        })
        .collect::<Vec<_>>();
    let result = tokio::task::spawn_blocking(move || -> Result<Option<String>, String> {
        let Some(dir) = review_delivery::select_directory("选择本次任务脱敏诊断包保存目录")?
        else {
            return Ok(None);
        };
        studio_export::diagnostics::write_job_snapshot(&dir, &rows)
            .map(Some)
            .map_err(|_| "未写入，请选择可写目录重试。".into())
    })
    .await
    .map_err(|_| "未保存诊断")?;
    Ok(match result {
        Ok(f) => IpcResponse::success(f, Some(r), Some(s)),
        Err(_) => IpcResponse::failure(
            "DIAGNOSTIC_NOT_WRITTEN",
            "未保存诊断，请选择可写目录重试。",
            true,
            None,
        ),
    })
}
#[tauri::command]
async fn production_retry_checkpoint(
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<bool>, String> {
    let job = &req.body.job_id;
    if state.store.is_read_only()
        || !review_delivery::matches_inputs(&state, &receipts, &req, job).await
    {
        return Ok(delivery::stale());
    }
    let Some((id, r, s)) = delivery::current(&state.jobs, &req, job).await else {
        return Ok(delivery::stale());
    };
    let Ok(items) = receipts.0.lock() else {
        return Ok(delivery::unavailable());
    };
    let Some(candidate) = items.get(job).filter(|v| v.check(id, r, s, job).is_some()) else {
        return Ok(delivery::unavailable());
    };
    Ok(
        if native_checkpoint::persist_render(&state.data_dir, candidate) {
            IpcResponse::success(true, Some(r), Some(s))
        } else {
            IpcResponse::failure(
                "CHECKPOINT_NOT_SAVED",
                "本次候选仍在当前进程；请检查磁盘空间和写权限后补存。",
                true,
                None,
            )
        },
    )
}
#[tauri::command]
async fn export_deliver_bundle(
    desk: State<'_, review_delivery::DeliveryDesk>,
    state: State<'_, Arc<AppState>>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<ExportDeliverBody>,
) -> Result<IpcResponse<ExportDeliverResult>, String> {
    if !review_delivery::matches_delivery(&state, &receipts, &req, &req.body.job_id).await {
        return Ok(delivery::unavailable());
    }
    let id = req.project_id.clone().unwrap_or_default();
    let job = req.body.job_id.clone();
    let permit = desk
        .permits
        .lock()
        .map_err(|_| "目录授权不可用")?
        .remove(&req.body.output_dir_token);
    let Some(permit) = permit.filter(|p| {
        Some(p.rev) == req.base_revision
            && Some(p.seq) == req.draft_seq
            && p.project == id
            && p.job == job
            && p.qc == req.body.qc_receipt_id
            && p.name == req.body.bundle_name
            && p.issued.elapsed().as_secs() < 600
            && req.body.collision_policy == CollisionPolicy::NewVersion
            && req.body.confirmed_index_sha256.is_none()
    }) else {
        return Ok(IpcResponse::failure(
            "EXPORT_PLAN_EXPIRED",
            "目录清单已失效，请重新选择。",
            true,
            None,
        ));
    };
    if !receipts.0.lock().ok().is_some_and(|m| {
        m.get(&job)
            .is_some_and(|r| r.machine.media_bundle_sha256 == permit.digest && r.primary.is_some())
    }) {
        return Ok(delivery::stale());
    }
    // Keep the actual sources pinned through staging and final publication. The library reads the render receipt during staging; the speaker lock and
    // final SQLite revision transaction are taken only after copying.
    let pins = {
        let m = receipts.0.lock().map_err(|_| "候选不可用")?;
        let Some(r) = m.get(&job) else {
            return Ok(delivery::stale());
        };
        review_delivery::review_pins(&r.files).map_err(|_| "交付源文件不能锁定")?
    };
    let token = req.body.output_dir_token.clone();
    let Some((voice, version)) = review_delivery::delivery_voice(&state, &req).await else {
        return Ok(delivery::unavailable());
    };
    let mut held = None;
    let mut result = delivery::export_guarded(
        &state.jobs,
        &receipts,
        &state.tokens,
        req.clone(),
        |a, b| {
            if b != permit.target || b.try_exists()? {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "预检后的目标已被占用，请重新选目录",
                ));
            }
            // First move only into another private same-volume tempdir (never the user's agreed final name).
            let parent = b
                .parent()
                .ok_or_else(|| std::io::Error::other("目录无效"))?;
            let tmp = tempfile::Builder::new()
                .prefix(".studio-finalizing-")
                .tempdir_in(parent)?;
            std::fs::rename(a, tmp.path().join("bundle"))?;
            held = Some(tmp);
            Ok(())
        },
    )
    .await;
    state.tokens.revoke(&token);
    if let IpcResponse::Ok {
        data,
        revision: Some(rev),
        draft_seq: Some(seq),
        ..
    } = &mut result
    {
        let Some(staged) = held else {
            return Ok(delivery::unavailable());
        };
        if !review_delivery::matches_delivery(&state, &receipts, &req, &job).await {
            return Ok(delivery::stale());
        }
        // Save only digests and scope, before the first externally visible rename.
        // If the process exits before publication, recovery finds no matching bytes.
        let proof = review_delivery::publication_proof(&permit.target, &data.index)?;
        if state
            .store
            .prepare_publication(&id, *rev, *seq, &proof)
            .await
            .is_err()
        {
            return Ok(IpcResponse::failure(
                "HISTORY_UNAVAILABLE",
                "无法保存交付恢复凭据；未写出。",
                true,
                None,
            ));
        }
        let published = state
            .store
            .publish_if_current(&id, *rev, *seq, || {
                // Called only while SQLite holds a *short* IMMEDIATE read/check boundary.
                // No async lock is awaited while Rust locks are held. No media copy here.
                let map = receipts
                    .0
                    .try_lock()
                    .map_err(|_| std::io::Error::other("复核状态忙"))?;
                let ok = map.get(&job).is_some_and(|r| {
                    r.plan.project_id == id
                        && r.plan.revision == *rev
                        && r.plan.draft_seq == *seq
                        && r.machine.receipt_id == permit.qc
                        && r.machine.media_bundle_sha256 == permit.digest
                        && r.primary.as_ref().is_some_and(|p| {
                            p.approved
                                && p.qc_receipt_id == permit.qc
                                && p.media_bundle_sha256 == permit.digest
                        })
                });
                if !ok {
                    return Err(std::io::Error::other("复核候选已变化"));
                }
                let registry = state
                    .speakers
                    .try_lock()
                    .map_err(|_| std::io::Error::other("声音授权忙"))?;
                registry
                    .verify_use(&voice, version, studio_engine::speaker::LocalUse::Delivery)
                    .map_err(|_| std::io::Error::other("声音交付授权失效"))?;
                if permit.issued.elapsed().as_secs() >= 600 || permit.target.try_exists()? {
                    return Err(std::io::Error::other("目录授权已失效或目标被占用"));
                }
                review_delivery::publish_no_replace(&staged.path().join("bundle"), &permit.target)
            })
            .await;
        drop(pins);
        if published.is_err() {
            return Ok(IpcResponse::failure(
                "EXPORT_PLAN_EXPIRED",
                "稿件、授权、复核或目录已改变，未写出；请重新预检。",
                true,
                None,
            ));
        }
        let observed = review_delivery::verify_existing(&permit.target).await;
        let Ok((actual, index)) = observed else {
            return Ok(IpcResponse::failure(
                "PUBLISHED_UNVERIFIED",
                "目标已写出，但文件复核没有通过。请保留目录并核对，不要重新导出。",
                false,
                None,
            ));
        };
        if actual != proof {
            return Ok(IpcResponse::failure(
                "PUBLISHED_UNVERIFIED",
                "写出内容与本次交付不符；不登记，不自动重写。",
                false,
                None,
            ));
        }
        data.files_verified = true;
        data.history_recorded =
            review_delivery::register_verified(&state.store, &id, *rev, *seq, &proof, index)
                .await
                .is_ok();
        if !data.history_recorded {
            desk.pending
                .lock()
                .map_err(|_| "历史补记队列不可用")?
                .insert((id, job, *rev, *seq), data.clone());
        }
    }
    Ok(result)
}
#[tauri::command]
async fn export_retry_history(
    state: State<'_, Arc<AppState>>,
    desk: State<'_, review_delivery::DeliveryDesk>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let key = (id.to_owned(), req.body.job_id.clone(), r, s);
    let result = desk
        .pending
        .lock()
        .map_err(|_| "历史队列不可用")?
        .get(&key)
        .cloned();
    let Some(data) = result else {
        return Ok(IpcResponse::failure(
            "NO_PENDING_HISTORY",
            "当前版本没有待补记交付。",
            false,
            None,
        ));
    };
    let ok = review_delivery::register_existing(
        &state.store,
        id,
        r,
        s,
        std::path::Path::new(&data.target_dir),
    )
    .await
    .is_ok();
    if ok {
        desk.pending
            .lock()
            .map_err(|_| "历史队列不可用")?
            .remove(&key);
    }
    Ok(IpcResponse::success(ok, Some(r), Some(s)))
}

#[tauri::command]
async fn media_synthesize_preview(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<SynthesizePreviewBody>,
) -> Result<IpcResponse<SynthesizePreviewResult>, String> {
    use studio_engine::voice::{synthesize_course_audition, VoiceMode, VoiceOutput, VoiceRequest};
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
    match synthesize_course_audition(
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
        input.source_text.as_deref().unwrap_or(&input.text),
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
    let _ = (app, state, req);
    Ok(IpcResponse::failure(
        "REVIEW_REQUIRED",
        "请先生成配音，逐段核听后再确认导出。",
        false,
        None,
    ))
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
            // Select logical dimensions from the monitor's actual work area (taskbar excluded).
            // A later move to a smaller or denser monitor must not strand the frame there.
            if let Some(window) = app.get_webview_window("main") {
                // A Win32 maximize emits move/resize before all style flags settle.
                // Changing the size on that notification can silently unmaximize it.
                // Work once per monitor/work-area change, only after the frame settles.
                let geometry = Arc::new(std::sync::Mutex::new((None, false, false)));
                let fit = move |w: &tauri::WebviewWindow| {
                    let Ok(Some(m)) = w.current_monitor() else {
                        return;
                    };
                    let a = m.work_area();
                    let key = (
                        a.position.x,
                        a.position.y,
                        a.size.width,
                        a.size.height,
                        m.scale_factor().to_bits(),
                    );
                    {
                        let Ok(mut state) = geometry.lock() else {
                            return;
                        };
                        if state.0 != Some(key) {
                            state.0 = Some(key);
                            state.1 = true;
                        }
                        if !state.1 || state.2 {
                            return;
                        }
                        state.2 = true;
                    }
                    let handle = w.clone();
                    let state = Arc::clone(&geometry);
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                        let window = handle.clone();
                        let _ = handle.run_on_main_thread(move || {
                            let normal = window.is_maximized().ok() == Some(false)
                                && window.is_minimized().ok() == Some(false)
                                && window.is_fullscreen().ok() == Some(false);
                            {
                                let Ok(mut st) = state.lock() else { return };
                                st.2 = false;
                                if !normal {
                                    return;
                                } // Keep pending until an OS restore.
                                st.1 = false;
                            }
                            let (Ok(Some(m)), Ok(outer), Ok(inner)) = (
                                window.current_monitor(),
                                window.outer_size(),
                                window.inner_size(),
                            ) else {
                                return;
                            };
                            let r = m.work_area();
                            let scale = m.scale_factor();
                            // set_size uses client size, not the outer frame reported by Win32.
                            let max_w = r
                                .size
                                .width
                                .saturating_sub(outer.width.saturating_sub(inner.width))
                                .max(1);
                            let max_h = r
                                .size
                                .height
                                .saturating_sub(outer.height.saturating_sub(inner.height))
                                .max(1);
                            let _ = window.set_min_size(Some(tauri::LogicalSize::new(
                                (f64::from(max_w) / scale).floor().clamp(1.0, 680.0),
                                (f64::from(max_h) / scale).floor().clamp(1.0, 440.0),
                            )));
                            if outer.width > r.size.width || outer.height > r.size.height {
                                let _ = window.set_size(tauri::PhysicalSize::new(
                                    inner.width.min(max_w),
                                    inner.height.min(max_h),
                                ));
                                let _ = window.set_position(r.position);
                            }
                        });
                    });
                };
                fit(&window);
                let moved = window.clone();
                window.on_window_event(move |event| {
                    if matches!(
                        event,
                        tauri::WindowEvent::ScaleFactorChanged { .. }
                            | tauri::WindowEvent::Moved(_)
                            | tauri::WindowEvent::Resized(_)
                    ) {
                        fit(&moved);
                    }
                });
            }
            let data_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("zhike-studio"));
            let app_root = app.path().resource_dir()?;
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
            app.manage(standalone_review::Reviews::default());
            app.manage(delivery::NativeReceipts::default());
            app.manage(review_delivery::FrameReads::default());
            app.manage(review_delivery::DeliveryDesk::default());
            app.manage(model_flow::Runtime::default());
            let speaker_reg = SpeakerRegistry::default();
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
            job_owned_status,
            job_reconcile_start,
            render_worker::job_control,
            sample_preview::media_make_sample,
            sample_preview::media_open_sample,
            sample_preview::media_sample_stream_info,
            sample_preview::media_sample_read_chunk,
            native_checkpoint::project_resume_media,
            review_delivery::media_review_info,
            review_delivery::media_review_scene,
            review_delivery::media_end_review_frames,
            review_delivery::media_open_candidate,
            review_delivery::media_primary_review,
            review_delivery::export_pick_dir,
            deck_snapshot,
            deck_import_bytes,
            deck_stage_image,
            deck_original_image,
            deck_office_status,
            deck_export_page_pack,
            deck_import_page_pack,
            speaker_list,
            speaker_playback_permission,
            speaker_import,
            speaker_revoke,
            model_store_key,
            model_authorize_scope,
            model_flow::model_saved_key,
            model_flow::model_clear_key,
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
            export_retry_history,
            review_delivery::export_recover_history,
            production_retry_checkpoint,
            production_diagnostics_export,
            production_prior_timings,
            render_worker::production_manage_cache,
            media_synthesize_preview,
            speech_review::media_speech_review_list,
            speech_review::media_speech_review_play,
            speech_review::media_speech_review_decide,
            media_export_audio,
            standalone_review::media_plan_audio,
            standalone_review::media_stage_audio,
            standalone_review::media_review_staged_audio,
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
