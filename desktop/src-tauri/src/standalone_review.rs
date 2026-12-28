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
    voice::{
        synthesize_standalone_diagnosed, PreparedAudio, StandaloneDiagnostic, VoiceMode,
        VoiceOutput, VoiceRequest,
    },
};
use tauri::{Manager, State};
const STALE: &str = "配音暂存已变更，请按当前草稿重新生成；没有导出文件。";
#[derive(Default)]
pub(crate) struct Reviews(Arc<Mutex<Slot>>);
#[derive(Default)]
struct Slot {
    generation: u64,
    active: Option<Entry>,
    diagnostic: Option<FailureDiagnostic>,
    diagnostic_token: Option<String>,
    discarded_diagnostics: std::collections::VecDeque<String>,
}
struct FailureDiagnostic {
    seq: u32,
    grant: String,
    speaker_id: String,
    speaker_rev: u32,
    source_key: String,
    audio: StandaloneDiagnostic,
}
struct Entry {
    token: String,
    seq: u32,
    grant: String,
    sources: std::collections::BTreeMap<String, String>,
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
    ListenDiagnostic {
        token: String,
    },
    DiscardDiagnostic {
        token: String,
    },
}
#[derive(Serialize)]
pub(crate) struct Details {
    token: String,
    segments: Vec<studio_engine::voice::DraftSegment>,
    heard: Vec<String>,
}
fn matches_diagnostic_source(
    d: &FailureDiagnostic,
    plan: &[studio_engine::voice::ReadingUnit],
) -> bool {
    plan.iter().any(|x| {
        x.source_key == d.source_key
            && x.unit.id == d.audio.unit_id
            && x.unit.narration == d.audio.original
            && x.unit.tts_input == d.audio.reading
            && x.reading_error.is_none()
    })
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
    if x.diagnostic_token
        .as_ref()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_err())
    {
        return Ok(reject("INVALID_REQUEST", STALE));
    }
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
    let plan = match studio_engine::voice::inspect_standalone_plan(
        &draft.script,
        &draft.glossary,
        Some(&draft.readings),
    ) {
        Ok(v) => v,
        Err(e) => return Ok(reject("INVALID_SCRIPT", &e)),
    };
    if let Some(err) = plan.iter().find_map(|r| r.reading_error.as_deref()) {
        return Ok(reject("READING_REVIEW_REQUIRED", err));
    }
    let sources: std::collections::BTreeMap<_, _> = plan
        .into_iter()
        .map(|r| (r.unit.id, r.source_key))
        .collect();
    if draft
        .readings
        .keys()
        .any(|k| !sources.values().any(|s| s == k))
    {
        return Ok(reject(
            "READING_REVIEW_REQUIRED",
            "有待重新核对的人工替读，请查看实际分段。",
        ));
    }
    let (ticket, previous) = {
        let mut v = reviews.0.lock().map_err(|_| STALE)?;
        if x.diagnostic_token
            .as_ref()
            .is_some_and(|t| v.discarded_diagnostics.contains(t))
        {
            return Ok(reject("STALE_DRAFT", STALE));
        }
        v.generation = v.generation.checked_add(1).ok_or(STALE)?;
        v.diagnostic = None;
        v.diagnostic_token = x.diagnostic_token.clone();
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
                    .filter_map(|s| e.sources.get(&s.id).cloned().map(|k| (k, s)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        (v.generation, previous)
    };
    let resources = app.path().resource_dir().map_err(|_| STALE)?;
    let _space = super::volume_budget::Lease::take(&state.data_dir, 256 * 1024 * 1024)?;
    let mut diagnostic = None;
    let audio = match synthesize_standalone_diagnosed(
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
        &mut diagnostic,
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
            let mut has_diagnostic = false;
            if let Some(audio) = diagnostic {
                let mut v = reviews.0.lock().map_err(|_| STALE)?;
                if ticket == v.generation
                    && x.diagnostic_token.is_some()
                    && v.diagnostic_token == x.diagnostic_token
                {
                    if let Some(source_key) = sources.get(&audio.unit_id) {
                        let mut cancel = audio.cancellation.clone();
                        let expires = audio.expires_ms;
                        v.diagnostic = Some(FailureDiagnostic {
                            seq,
                            grant: grant.clone(),
                            speaker_id: x.speaker_id.clone(),
                            speaker_rev: x.speaker_rev,
                            source_key: source_key.clone(),
                            audio,
                        });
                        has_diagnostic = true;
                        let slot = reviews.0.clone();
                        tauri::async_runtime::spawn(async move {
                            let remain = expires
                                .saturating_sub(
                                    studio_engine::speaker::unix_now().saturating_mul(1000),
                                )
                                .min(600000);
                            if !*cancel.borrow() {
                                tokio::select! {_=cancel.changed()=>{},_=tokio::time::sleep(std::time::Duration::from_millis(remain))=>{}}
                            }
                            if let Ok(mut v) = slot.lock() {
                                if v.generation == ticket {
                                    v.diagnostic = None;
                                    v.diagnostic_token = None;
                                }
                            }
                        });
                    }
                }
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
                        error.code = if has_diagnostic {
                            "STANDALONE_READING_MISMATCH_DIAGNOSTIC"
                        } else {
                            "STANDALONE_READING_MISMATCH"
                        }
                        .into();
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
    v.diagnostic = None;
    v.diagnostic_token = None;
    // Previous approvals bind the exact utterance, sent reading and guarded PCM (never an ordinal alone).
    let heard: BTreeSet<String> = audio
        .segments
        .iter()
        .filter(|s| {
            previous
                .iter()
                .any(|(k, p)| same_segment(k, p, sources.get(&s.id).map(String::as_str), s))
        })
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
        sources,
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
    if let Action::DiscardDiagnostic { token } = &req.body {
        if uuid::Uuid::parse_str(token).is_err() {
            return Ok(reject("INVALID_REQUEST", STALE));
        }
        if !slot.discarded_diagnostics.contains(token) {
            if slot.discarded_diagnostics.len() >= 128 {
                slot.discarded_diagnostics.pop_front();
            }
            slot.discarded_diagnostics.push_back(token.clone());
        }
        if slot.diagnostic_token.as_ref() == Some(token) {
            slot.diagnostic = None;
            slot.diagnostic_token = None;
            slot.generation = slot.generation.checked_add(1).ok_or(STALE)?;
        }
        return Ok(IpcResponse::success(Value::Bool(true), None, None));
    }
    if let Action::ListenDiagnostic { token } = &req.body {
        if slot.diagnostic_token.as_ref() != Some(token) {
            return Ok(reject("DIAGNOSTIC_MISSING", STALE));
        }
        let Some(d) = slot.diagnostic.as_ref() else {
            return Ok(reject("DIAGNOSTIC_MISSING", STALE));
        };
        if seq != d.seq
            || *d.audio.cancellation.borrow()
            || d.audio.expires_ms <= studio_engine::speaker::unix_now().saturating_mul(1000)
            || !registry
                .verify_use(&d.speaker_id, d.speaker_rev, LocalUse::Delivery)
                .is_ok_and(|p| p.grant_id == d.grant)
        {
            slot.diagnostic = None;
            slot.diagnostic_token = None;
            return Ok(reject("DIAGNOSTIC_EXPIRED", STALE));
        }
        let plan = studio_engine::voice::inspect_standalone_plan(
            &draft.script,
            &draft.glossary,
            Some(&draft.readings),
        )
        .map_err(|_| STALE)?;
        if !matches_diagnostic_source(d, &plan) {
            return Ok(reject("DIAGNOSTIC_STALE", STALE));
        }
        let audio = &d.audio;
        return Ok(IpcResponse::success(
            json!({"id":audio.unit_id,"source_key":d.source_key,"original":audio.original,"reading":audio.reading,"recognized":audio.recognized,"sha":audio.wav_sha,"expires_ms":audio.expires_ms,"url":format!("data:audio/wav;base64,{}",super::encode_base64_std(&audio.wav))}),
            None,
            Some(seq),
        ));
    }
    let Some(e) = slot.active.as_mut() else {
        return Ok(reject("STAGE_MISSING", STALE));
    };
    let token = match &req.body {
        Action::Listen { token, .. }
        | Action::Heard { token, .. }
        | Action::Publish { token }
        | Action::Discard { token } => token,
        Action::ListenDiagnostic { .. } | Action::DiscardDiagnostic { .. } => unreachable!(),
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
        Action::Discard { .. }
        | Action::ListenDiagnostic { .. }
        | Action::DiscardDiagnostic { .. } => unreachable!(),
    };
    Ok(IpcResponse::success(data, None, Some(seq)))
}

#[tauri::command]
pub(crate) async fn media_plan_audio(
    req: IpcRequest<PlanInput>,
) -> Result<IpcResponse<Vec<studio_engine::voice::ReadingUnit>>, String> {
    if !scope(&req) {
        return Ok(reject("INVALID_REQUEST", STALE));
    }
    match studio_engine::voice::inspect_standalone_plan(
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
    source: &str,
    a: &studio_engine::voice::DraftSegment,
    target: Option<&str>,
    b: &studio_engine::voice::DraftSegment,
) -> bool {
    Some(source) == target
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
    fn diagnostic_cannot_follow_moved_or_changed_reading() {
        let original = "丙段保存结果。";
        let rows = studio_engine::voice::inspect_standalone_plan(original, "", None).unwrap();
        let (_cancel, rx) = tokio::sync::watch::channel(false);
        let d = FailureDiagnostic {
            seq: 2,
            grant: "fixture".into(),
            speaker_id: "fixture".into(),
            speaker_rev: 1,
            source_key: rows[0].source_key.clone(),
            audio: StandaloneDiagnostic {
                unit_id: rows[0].unit.id.clone(),
                original: original.into(),
                reading: original.into(),
                recognized: "頂斷保存結果".into(),
                wav_sha: "fixture".into(),
                wav: vec![],
                expires_ms: 0,
                cancellation: rx,
            },
        };
        assert!(matches_diagnostic_source(&d, &rows));
        for text in [
            "甲段。\n丙段保存结果。",
            "丙段修改结果。",
            "丙段保存结果。\n丙段保存结果。",
        ] {
            assert!(!matches_diagnostic_source(
                &d,
                &studio_engine::voice::inspect_standalone_plan(text, "", None).unwrap()
            ));
        }
        let map = [(d.source_key.clone(), "丙段，保存结果。".into())].into();
        assert!(!matches_diagnostic_source(
            &d,
            &studio_engine::voice::inspect_standalone_plan(original, "", Some(&map)).unwrap()
        ));
    }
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
        assert!(same_segment("source", &a, Some("source"), &b));
        b.pcm_sha256 = "b".repeat(64);
        assert!(!same_segment("source", &a, Some("source"), &b));
        b = a.clone();
        b.reading.push('甲');
        assert!(!same_segment("source", &a, Some("source"), &b));
        b = a.clone();
        b.id = "u0001".into();
        assert!(!same_segment("source", &a, Some("different"), &b));
        assert!(!same_segment("source", &a, None, &b));
        assert!(same_segment("source", &a, Some("source"), &b));
    }
    #[tokio::test]
    async fn saved_draft_reads_the_same_plan_after_reopen() {
        use studio_engine::voice::{inspect_standalone_plan, standalone_plan};
        use studio_store::{voice_draft::VoiceDraft, StudioStore};
        let tmp = tempfile::tempdir().unwrap();
        let mut store = StudioStore::open(tmp.path()).await.unwrap().store;
        let first = format!("MCP{}操作完成。\n本次检查已结束。", "甲".repeat(112));
        let middle = "甲段。\n中段。\n尾段。";
        let mut seq = 0;
        for (initial, after, gloss, edits, expected) in [
            (
                first.as_str(),
                first.as_str(),
                "MCP => M-C-P",
                vec![(1, "本次检察已结束。")],
                vec![
                    (1, "成。", "成。"),
                    (2, "本次检查已结束。", "本次检察已结束。"),
                ],
            ),
            (
                middle,
                "甲段。\n乙段。\n尾段。",
                "",
                vec![(0, "首读。"), (2, "末读。")],
                vec![
                    (0, "甲段。", "首读。"),
                    (1, "乙段。", "乙段。"),
                    (2, "尾段。", "末读。"),
                ],
            ),
        ] {
            let units = inspect_standalone_plan(initial, "", None).unwrap();
            let mut draft = VoiceDraft {
                script: initial.to_string(),
                glossary: String::new(),
                readings: edits
                    .into_iter()
                    .map(|(i, v)| (units[i].source_key.clone(), v.to_string()))
                    .collect(),
            };
            seq = store.save_voice_draft(&draft, seq).await.unwrap();
            draft.script = after.to_string();
            draft.glossary = gloss.to_string();
            seq = store.save_voice_draft(&draft, seq).await.unwrap();
            store.pool().close().await;
            drop(store);
            store = StudioStore::open(tmp.path()).await.unwrap().store;
            let (saved, version) = store.load_voice_draft().await.unwrap();
            assert_eq!(version, seq);
            assert_eq!(saved, draft);
            let preview =
                inspect_standalone_plan(&saved.script, &saved.glossary, Some(&saved.readings))
                    .unwrap();
            let input =
                standalone_plan(&saved.script, &saved.glossary, Some(&saved.readings)).unwrap();
            for (i, raw, tts) in expected {
                println!(
                    "saved seq={} {} {} => {}",
                    seq, input[i].id, input[i].narration, input[i].tts_input
                );
                assert_eq!((&*input[i].narration, &*input[i].tts_input), (raw, tts));
                assert_eq!(preview[i].unit.tts_input, input[i].tts_input);
            }
        }
        store.pool().close().await;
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
