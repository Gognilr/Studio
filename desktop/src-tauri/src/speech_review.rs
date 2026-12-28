//! Current-version-only playback and explicit user decision for the actual
//! failed formal WAV. No file path, machine flag, speaker or approval ID is
//! trusted from the renderer.
use super::*;
use studio_engine::voice::voice_review::{self, ReviewItem, ReviewPlayback};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListBody {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayBody {
    unit_id: String,
    review_id: String,
    segment_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideBody {
    unit_id: String,
    review_id: String,
    segment_id: String,
    ticket: String,
    accepted: bool,
    confirmed: bool,
    played_ms: Vec<[u64; 2]>,
    wav_sha: String,
}
#[derive(Serialize)]
pub struct PlaybackResponse {
    item: ReviewItem,
    ticket: String,
    audio_data_url: String,
}

async fn current(
    state: &AppState,
    resources: &std::path::Path,
    id: &str,
    rev: u32,
    seq: u32,
) -> Result<render_inputs::Inputs, String> {
    if state.store.is_read_only() {
        return Err("当前项目只读，不能复核疑音".into());
    }
    let r = resources.to_owned();
    tokio::task::spawn_blocking(move || studio_engine::voice::production_media_tools(&r))
        .await
        .map_err(|_| "本机语音组件核验失败")??;
    render_inputs::inputs(state, id, rev, seq, false, None).await
}
pub(crate) async fn list(
    state: &AppState,
    resources: &std::path::Path,
    id: &str,
    rev: u32,
    seq: u32,
) -> Result<Vec<ReviewItem>, String> {
    let i = current(state, resources, id, rev, seq).await?;
    let mut result = Vec::new();
    for u in &i.draft.units {
        let (b, p) = render_inputs::speech_binding(
            state,
            id,
            rev,
            seq,
            &i.draft.source_sha256,
            &i.snapshot_sha,
            &i.plan_sha,
            u,
            &i.speaker_id,
            i.speaker_rev,
        )?;
        result.extend(voice_review::list(&state.data_dir, &b, &p)?);
    }
    render_inputs::validate_source(state, id, rev, seq, &i.plan_sha).await?;
    Ok(result)
}
#[allow(clippy::too_many_arguments)] // Explicit native identity and revision binding.
pub(crate) async fn play(
    state: &AppState,
    resources: &std::path::Path,
    id: &str,
    rev: u32,
    seq: u32,
    unit_id: &str,
    review_id: &str,
    segment: &str,
) -> Result<ReviewPlayback, String> {
    let i = current(state, resources, id, rev, seq).await?;
    let u = i
        .draft
        .units
        .iter()
        .find(|u| u.id == unit_id)
        .ok_or("疑音语段已经变化")?;
    let (b, p) = render_inputs::speech_binding(
        state,
        id,
        rev,
        seq,
        &i.draft.source_sha256,
        &i.snapshot_sha,
        &i.plan_sha,
        u,
        &i.speaker_id,
        i.speaker_rev,
    )?;
    let result = voice_review::playback(&state.data_dir, &b, &p, segment)?;
    if result.item.review_id != review_id {
        return Err("疑音身份已变化".into());
    }
    render_inputs::validate_source(state, id, rev, seq, &i.plan_sha).await?;
    let guard = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let live = guard
        .verify_active_for_job(&i.speaker_id, i.speaker_rev)
        .map_err(|_| "讲师授权已撤回")?;
    if serde_json::to_vec(live).ok() != serde_json::to_vec(&p).ok() {
        return Err("讲师授权已变化".into());
    }
    Ok(result)
}
#[allow(clippy::too_many_arguments)] // Explicit native identity and revision binding.
pub(crate) async fn decide(
    state: &AppState,
    resources: &std::path::Path,
    id: &str,
    rev: u32,
    seq: u32,
    body: &DecideBody,
) -> Result<(), String> {
    let i = current(state, resources, id, rev, seq).await?;
    let u = i
        .draft
        .units
        .iter()
        .find(|u| u.id == body.unit_id)
        .ok_or("疑音语段已经变化")?;
    let (b, p) = render_inputs::speech_binding(
        state,
        id,
        rev,
        seq,
        &i.draft.source_sha256,
        &i.snapshot_sha,
        &i.plan_sha,
        u,
        &i.speaker_id,
        i.speaker_rev,
    )?;
    let item = voice_review::list(&state.data_dir, &b, &p)?
        .into_iter()
        .find(|x| x.review_id == body.review_id && x.segment_id == body.segment_id)
        .ok_or("疑音身份或判定已变化")?;
    if item.decision != "pending"
        && !(item.decision == "diagnostic"
            && !body.accepted
            && !body.confirmed
            && body.ticket.is_empty()
            && body.played_ms.is_empty())
    {
        return Err("疑音身份或判定已变化".into());
    }
    render_inputs::validate_source(state, id, rev, seq, &i.plan_sha).await?;
    // Hold the live speaker lock while creating the user-bound decision.
    let guard = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let live = guard
        .verify_active_for_job(&i.speaker_id, i.speaker_rev)
        .map_err(|_| "讲师授权已撤回")?;
    if serde_json::to_vec(live).ok() != serde_json::to_vec(&p).ok() {
        return Err("讲师授权已变化".into());
    }
    if item.decision == "diagnostic" {
        return voice_review::discard_diagnostic(
            &b,
            &p,
            &body.segment_id,
            &body.review_id,
            &body.wav_sha,
        );
    }
    voice_review::decide(
        &state.data_dir,
        &b,
        &p,
        &body.segment_id,
        &body.ticket,
        body.accepted,
        body.confirmed,
        &body.wav_sha,
        &body.played_ms,
    )
}
fn failed<T>(e: String) -> IpcResponse<T> {
    IpcResponse::failure("SPEECH_REVIEW_UNAVAILABLE", e, false, None)
}
#[tauri::command]
pub async fn media_speech_review_list(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ListBody>,
) -> Result<IpcResponse<Vec<ReviewItem>>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    Ok(
        match list(
            &state,
            &app.path().resource_dir().map_err(|e| e.to_string())?,
            id,
            r,
            s,
        )
        .await
        {
            Ok(v) => IpcResponse::success(v, Some(r), Some(s)),
            Err(e) => failed(e),
        },
    )
}
#[tauri::command]
pub async fn media_speech_review_play(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<PlayBody>,
) -> Result<IpcResponse<PlaybackResponse>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    Ok(
        match play(
            &state,
            &app.path().resource_dir().map_err(|e| e.to_string())?,
            id,
            r,
            s,
            &req.body.unit_id,
            &req.body.review_id,
            &req.body.segment_id,
        )
        .await
        {
            Ok(v) => IpcResponse::success(
                PlaybackResponse {
                    item: v.item,
                    ticket: v.ticket,
                    audio_data_url: format!("data:audio/wav;base64,{}", encode_base64_std(&v.wav)),
                },
                Some(r),
                Some(s),
            ),
            Err(e) => failed(e),
        },
    )
}
#[tauri::command]
pub async fn media_speech_review_decide(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<DecideBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    Ok(
        match decide(
            &state,
            &app.path().resource_dir().map_err(|e| e.to_string())?,
            id,
            r,
            s,
            &req.body,
        )
        .await
        {
            Ok(()) => IpcResponse::success(true, Some(r), Some(s)),
            Err(e) => failed(e),
        },
    )
}
