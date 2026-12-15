use super::{AppState, IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION};
use std::sync::Arc;
use studio_store::voice_draft::VoiceDraft;
use tauri::State;

fn standalone<T>(req: &IpcRequest<T>) -> bool {
    req.v == IPC_PROTOCOL_VERSION
        && !req.request_id.trim().is_empty()
        && req.project_id.is_none()
        && req.base_revision.is_none()
}

#[tauri::command]
pub(super) async fn voice_draft_load(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<()>,
) -> Result<IpcResponse<VoiceDraft>, String> {
    if !standalone(&req) || req.draft_seq.is_some() {
        return Err("仅配音草稿读取请求无效。".into());
    }
    Ok(match state.store.load_voice_draft().await {
        Ok((draft, seq)) => IpcResponse::success(draft, None, Some(seq)),
        Err(e) => IpcResponse::failure("VOICE_DRAFT_LOAD", e.to_string(), true, None),
    })
}

#[tauri::command]
pub(super) async fn voice_draft_save(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<VoiceDraft>,
) -> Result<IpcResponse<()>, String> {
    if !standalone(&req) {
        return Err("仅配音草稿保存请求无效。".into());
    }
    let expected = req.draft_seq.ok_or("缺少仅配音草稿版本。")?;
    Ok(
        match state.store.save_voice_draft(&req.body, expected).await {
            Ok(seq) => IpcResponse::success((), None, Some(seq)),
            Err(e) => IpcResponse::failure("VOICE_DRAFT_SAVE", e.to_string(), true, None),
        },
    )
}
