//! A folder may only be read after the user selects it in the native picker.
//! The webview receives a short-lived purpose-specific capability, not a filesystem path.
use super::*;
use studio_jobs::FileTokenPurpose;
use studio_store::{
    legacy::LegacyProjectInspection,
    migration::{CopySummary, OpenCopy},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Serialize)]
pub(crate) struct Picked {
    dir_path: String,
    display_name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Import {
    dir_path: String,
    expected_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ById {
    project_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fork {
    project_id: String,
    expected_sha256: String,
}
fn valid<T>(r: &IpcRequest<T>) -> bool {
    r.v == IPC_PROTOCOL_VERSION
        && project::valid_id(&r.request_id)
        && r.project_id.is_none()
        && r.base_revision.is_none()
        && r.draft_seq.is_none()
}
fn fail<T>(s: impl Into<String>) -> IpcResponse<T> {
    IpcResponse::failure("LEGACY_UNAVAILABLE", s, true, None)
}
fn reply<T>(r: Result<T, String>) -> IpcResponse<T> {
    match r {
        Ok(v) => IpcResponse::success(v, None, None),
        Err(e) => fail(e),
    }
}
fn selected(s: &AppState, tok: &str) -> Result<PathBuf, String> {
    s.tokens
        .resolve(tok, FileTokenPurpose::LegacyReadOnlyDir, None)
        .map_err(|_| "旧课目录授权无效或已到期，请重新选择。".into())
}
#[tauri::command]
pub(crate) async fn legacy_pick_folder(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Empty>,
) -> Result<IpcResponse<Picked>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    let path = tokio::task::spawn_blocking(|| review_delivery::pick_directory(true))
        .await
        .map_err(|_| "目录选择中断")??;
    let Some(path) = path else {
        return Ok(IpcResponse::failure(
            "CANCELLED",
            "未选择旧课目录。",
            true,
            None,
        ));
    };
    if path
        .ancestors()
        .any(|a| std::fs::symlink_metadata(a).map_or(true, |m| m.file_type().is_symlink()))
    {
        return Ok(fail("请选择本机实体目录，不能使用链接目录。"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(),Some(Component::Prefix(v)) if matches!(v.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
            || path.ancestors().any(|a| {
                std::fs::symlink_metadata(a).map_or(true, |m| m.file_attributes() & 0x400 != 0)
            })
        {
            return Ok(fail("请选择本地实体目录，不支持网络卷或重解析点。"));
        }
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    if name.is_empty() {
        return Ok(fail("不能选择磁盘根目录"));
    }
    let token = state
        .tokens
        .register(&path, None, FileTokenPurpose::LegacyReadOnlyDir, None, 900)
        .map_err(|_| "目录不适合只读导入")?;
    Ok(IpcResponse::success(
        Picked {
            dir_path: token,
            display_name: name,
        },
        None,
        None,
    ))
}
#[tauri::command]
pub(crate) async fn legacy_inspect_project(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<LegacyInspectBody>,
) -> Result<IpcResponse<LegacyProjectInspection>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    let dir = match selected(&state, &req.body.dir_path) {
        Ok(v) => v,
        Err(e) => return Ok(fail(e)),
    };
    let checked =
        tokio::task::spawn_blocking(move || studio_store::legacy::scan_legacy_project(&dir))
            .await
            .map_err(|_| "读取旧课中断")?;
    Ok(reply(checked.map(|s| s.inspection)))
}
#[tauri::command]
pub(crate) async fn legacy_import_project(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Import>,
) -> Result<IpcResponse<CopySummary>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    let dir = match selected(&state, &req.body.dir_path) {
        Ok(v) => v,
        Err(e) => return Ok(fail(e)),
    };
    Ok(reply(
        state
            .store
            .import_legacy_copy(&dir, &req.body.expected_sha256)
            .await,
    ))
}
#[tauri::command]
pub(crate) async fn legacy_list_copies(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Empty>,
) -> Result<IpcResponse<Vec<CopySummary>>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    Ok(reply(state.store.list_legacy_copies().await))
}
#[tauri::command]
pub(crate) async fn legacy_open_copy(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ById>,
) -> Result<IpcResponse<OpenCopy>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    Ok(reply(
        state.store.open_legacy_copy(&req.body.project_id).await,
    ))
}
#[tauri::command]
pub(crate) async fn legacy_fork_copy(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Fork>,
) -> Result<IpcResponse<ProjectSummary>, String> {
    if !valid(&req) {
        return Ok(fail("请求版本无效"));
    }
    Ok(reply(
        state
            .store
            .fork_legacy_copy(&req.body.project_id, &req.body.expected_sha256)
            .await,
    ))
}
