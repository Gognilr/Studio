//! Private, process-local, DPAPI-sealed candidate; never a course receipt or preview.
use super::{AppState, IpcRequest, IpcResponse, StandaloneAudioExportBody, IPC_PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Instant,
};
use studio_engine::{
    speaker::LocalUse,
    voice::{synthesize_standalone, PreparedAudio, VoiceMode, VoiceOutput, VoiceRequest},
};
use tauri::{Manager, State};
const STALE: &str = "配音暂存已变更，请按当前草稿重新生成；没有导出文件。";
#[derive(Default)]
pub(crate) struct Reviews(Mutex<Slot>);
#[derive(Default)]
struct Slot {
    generation: u64,
    active: Option<Entry>,
}
struct Entry {
    token: String,
    seq: u32,
    grant: String,
    audio: PreparedAudio,
    heard: BTreeSet<String>,
    lease: Option<Lease>,
}
struct Lease {
    id: String,
    nonce: String,
    start: Instant,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Listen {
        token: String,
        id: String,
    },
    Heard {
        token: String,
        id: String,
        nonce: String,
    },
    Publish {
        token: String,
    },
    Discard {
        token: String,
    },
}
#[derive(Serialize)]
pub(crate) struct Details {
    token: String,
    segments: Vec<studio_engine::voice::DraftSegment>,
    heard: Vec<String>,
}
fn scope<T>(req: &IpcRequest<T>) -> bool {
    req.v == IPC_PROTOCOL_VERSION
        && !req.request_id.trim().is_empty()
        && req.project_id.is_none()
        && req.base_revision.is_none()
        && req.draft_seq.is_none()
}
fn reject<T>(code: &str, msg: &str) -> IpcResponse<T> {
    IpcResponse::failure(code, msg.to_owned(), true, None)
}
#[tauri::command]
pub(crate) async fn media_stage_audio(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    reviews: State<'_, Reviews>,
    req: IpcRequest<StandaloneAudioExportBody>,
) -> Result<IpcResponse<Details>, String> {
    if !scope(&req) || state.store.is_read_only() {
        return Ok(reject("INVALID_REQUEST", STALE));
    }
    let x = req.body;
    let (draft, seq) = state.store.load_voice_draft().await.map_err(|_| STALE)?;
    if seq == 0 || draft.script != x.full_script || draft.glossary != x.glossary {
        return Ok(reject("STALE_DRAFT", STALE));
    }
    let grant = state
        .speakers
        .lock()
        .map_err(|_| STALE)?
        .verify_use(&x.speaker_id, x.speaker_rev, LocalUse::Delivery)
        .map_err(|_| STALE)?
        .grant_id
        .clone();
    let (ticket, previous) = {
        let mut v = reviews.0.lock().map_err(|_| STALE)?;
        v.generation = v.generation.checked_add(1).ok_or(STALE)?;
        let previous = v
            .active
            .take()
            .filter(|e| {
                x.previous_token.as_deref() == Some(&e.token)
                    && e.grant == grant
                    && e.audio.receipt.speaker_id == x.speaker_id
                    && e.audio.receipt.speaker_rev == x.speaker_rev
            })
            .map(|e| {
                e.audio
                    .segments
                    .into_iter()
                    .filter(|s| e.heard.contains(&s.id))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        (v.generation, previous)
    };
    let resources = app.path().resource_dir().map_err(|_| STALE)?;
    let _space = super::volume_budget::Lease::take(&state.data_dir, 256 * 1024 * 1024)?;
    let audio = match synthesize_standalone(
        &resources,
        &state.data_dir,
        &state.speakers,
        VoiceRequest {
            speaker_id: &x.speaker_id,
            speaker_rev: x.speaker_rev,
            script: &draft.script,
            glossary: &draft.glossary,
            speed: 1.,
            mode: VoiceMode::Standalone,
        },
        &draft.readings,
    )
    .await
    {
        Ok(VoiceOutput::Standalone(a)) => a,
        Err(e) => {
            // Only the exact deterministic segment guard result for this saved plan is locatable.
            // Ownership is rechecked: a stale revision or revoked grant is never a repair target.
            if state.store.load_voice_draft().await.map_err(|_| STALE)?.1 != seq {
                return Ok(reject("STALE_DRAFT", STALE));
            }
            let authorized = state
                .speakers
                .lock()
                .map_err(|_| STALE)?
                .verify_use(&x.speaker_id, x.speaker_rev, LocalUse::Delivery)
                .is_ok_and(|p| p.grant_id == grant);
            if !authorized {
                return Ok(reject("VOICE_AUTH_CHANGED", STALE));
            }
            let mut failure = reject("STANDALONE_STAGE_BLOCKED", &e);
            if let Ok(plan) = studio_engine::voice::standalone_plan(
                &draft.script,
                &draft.glossary,
                Some(&draft.readings),
            ) {
                if let Some(unit) = plan.iter().find(|u| {
                    e == format!(
                        "第 {} 段转写与读音不一致，需核对讲稿或词表后重新生成，未导出。",
                        u.id
                    )
                }) {
                    if let IpcResponse::Err { error, .. } = &mut failure {
                        error.code = "STANDALONE_READING_MISMATCH".into();
                        error.unit_id = Some(unit.id.clone());
                    }
                }
            }
            return Ok(failure);
        }
        _ => return Ok(reject("WRONG_MEDIA", STALE)),
    };
    if state.store.load_voice_draft().await.map_err(|_| STALE)?.1 != seq {
        return Ok(reject("STALE_DRAFT", STALE));
    }
    let registry = state.speakers.lock().map_err(|_| STALE)?;
    let p = registry
        .verify_use(&x.speaker_id, x.speaker_rev, LocalUse::Delivery)
        .map_err(|_| STALE)?;
    let mut v = reviews.0.lock().map_err(|_| STALE)?;
    if ticket != v.generation || grant != p.grant_id {
        return Ok(reject("STALE_DRAFT", STALE));
    }
    // Previous approvals bind the exact utterance, sent reading and guarded PCM (never an ordinal alone).
    let heard: BTreeSet<String> = audio
        .segments
        .iter()
        .filter(|s| previous.iter().any(|p| same_segment(p, s)))
        .map(|s| s.id.clone())
        .collect();
    let token = uuid::Uuid::new_v4().to_string();
    let result = Details {
        token: token.clone(),
        segments: audio.segments.clone(),
        heard: heard.iter().cloned().collect(),
    };
    v.active = Some(Entry {
        token,
        seq,
        grant,
        audio,
        heard,
        lease: None,
    });
    Ok(IpcResponse::success(result, None, Some(seq)))
}
#[tauri::command]
pub(crate) async fn media_review_staged_audio(
    state: State<'_, Arc<AppState>>,
    reviews: State<'_, Reviews>,
    req: IpcRequest<Action>,
) -> Result<IpcResponse<Value>, String> {
    if !scope(&req) || state.store.is_read_only() {
        return Ok(reject("INVALID_REQUEST", STALE));
    }
    let (draft, seq) = state.store.load_voice_draft().await.map_err(|_| STALE)?;
    let registry = state.speakers.lock().map_err(|_| STALE)?;
    let mut slot = reviews.0.lock().map_err(|_| STALE)?;
    let Some(e) = slot.active.as_mut() else {
        return Ok(reject("STAGE_MISSING", STALE));
    };
    let token = match &req.body {
        Action::Listen { token, .. }
        | Action::Heard { token, .. }
        | Action::Publish { token }
        | Action::Discard { token } => token,
    };
    if token != &e.token {
        return Ok(reject("STAGE_MISMATCH", STALE));
    }
    if matches!(&req.body, Action::Discard { .. }) {
        slot.active = None;
        return Ok(IpcResponse::success(Value::Bool(true), None, None));
    }
    if seq != e.seq
        || !registry
            .verify_use(
                &e.audio.receipt.speaker_id,
                e.audio.receipt.speaker_rev,
                LocalUse::Delivery,
            )
            .is_ok_and(|p| p.grant_id == e.grant)
    {
        slot.active = None;
        return Ok(reject("STAGE_EXPIRED", STALE));
    }
    let data = match req.body {
        Action::Listen { id, .. } => {
            e.lease = None;
            let bytes = e.audio.segment_wav(&id)?;
            let nonce = uuid::Uuid::new_v4().to_string();
            let url = format!("data:audio/wav;base64,{}", super::encode_base64_std(&bytes));
            e.lease = Some(Lease {
                id,
                nonce: nonce.clone(),
                start: Instant::now(),
            });
            json!({"url":url,"nonce":nonce})
        }
        Action::Heard { id, nonce, .. } => {
            let Some(l) = e.lease.take() else {
                return Ok(reject("NOT_LISTENED", "请先从头播放本句，再确认。"));
            };
            let span = e.audio.segments.iter().find(|s| s.id == id).ok_or(STALE)?;
            if l.id != id
                || l.nonce != nonce
                || l.start.elapsed().as_millis() + 50
                    < u128::from((span.end_frame - span.start_frame) / 48)
            {
                return Ok(reject("NOT_LISTENED", "本句播放尚不完整，请重新核听。"));
            }
            e.heard.insert(id);
            Value::Bool(true)
        }
        Action::Publish { .. } => {
            if e.heard.len() != e.audio.segments.len()
                || e.audio.segments.iter().any(|s| !e.heard.contains(&s.id))
            {
                return Ok(reject(
                    "MISSING_REVIEW",
                    "有语段尚未核听确认；没有正式导出文件。",
                ));
            }
            let bytes = e
                .audio
                .receipt
                .receipt
                .duration_ms
                .checked_mul(160)
                .and_then(|n| n.checked_add(8 * 1024 * 1024))
                .ok_or(STALE)?;
            let _space = super::volume_budget::Lease::take(&state.data_dir, bytes)?;
            let receipt = e.audio.publish(&state.data_dir, &draft.script)?;
            slot.active = None;
            json!(receipt)
        }
        Action::Discard { .. } => unreachable!(),
    };
    Ok(IpcResponse::success(data, None, Some(seq)))
}

#[tauri::command]
pub(crate) async fn media_plan_audio(
    req: IpcRequest<PlanInput>,
) -> Result<IpcResponse<Vec<studio_media::speech::OfflineUnit>>, String> {
    if !scope(&req) {
        return Ok(reject("INVALID_REQUEST", STALE));
    }
    match studio_engine::voice::standalone_plan(
        &req.body.script,
        &req.body.glossary,
        Some(&req.body.readings),
    ) {
        Ok(units) => Ok(IpcResponse::success(units, None, None)),
        Err(e) => Ok(reject("INVALID_SCRIPT", &e)),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanInput {
    script: String,
    glossary: String,
    #[serde(default)]
    readings: std::collections::BTreeMap<String, String>,
}

fn same_segment(
    a: &studio_engine::voice::DraftSegment,
    b: &studio_engine::voice::DraftSegment,
) -> bool {
    a.id == b.id
        && a.original == b.original
        && a.reading == b.reading
        && a.pcm_sha256 == b.pcm_sha256
        && a.end_frame - a.start_frame == b.end_frame - b.start_frame
}
#[cfg(test)]
mod s08_gate_tests {
    use super::*;
    use studio_engine::voice::DraftSegment;
    #[test]
    fn exact_pcm_and_reading_gate() {
        let a = DraftSegment {
            id: "u0002".into(),
            original: "虚构原句".into(),
            reading: "虚构读法".into(),
            start_frame: 0,
            end_frame: 48,
            pcm_sha256: "a".repeat(64),
        };
        let mut b = a.clone();
        b.start_frame += 10;
        b.end_frame += 10;
        assert!(same_segment(&a, &b));
        b.pcm_sha256 = "b".repeat(64);
        assert!(!same_segment(&a, &b));
        b = a.clone();
        b.reading.push('甲');
        assert!(!same_segment(&a, &b));
        b = a.clone();
        b.id = "u0001".into();
        assert!(!same_segment(&a, &b));
    }
    #[test]
    fn client_cannot_supply_heard_or_path() {
        for text in [
            r#"{"action":"publish","token":"t","heard":["u0001"]}"#,
            r#"{"action":"listen","token":"t","id":"u0001","path":"external"}"#,
        ] {
            assert!(serde_json::from_str::<Action>(text).is_err());
        }
    }
}
