//! The only paid dispatch IPC. SQLite commits a worst-case hold BEFORE any HTTP bytes.
use super::{AppState, Arc, Mutex, State};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use studio_jobs::{IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION};
use studio_models::{
    dispatch::{checkpoint, http, ledger::inspect, review, Prepare, Prepared, Suggestion},
    os_key,
};
use tokio::sync::oneshot;
type Api<T> = Result<IpcResponse<T>, String>;
fn no<T>(s: &str) -> Api<T> {
    Ok(IpcResponse::failure("MODEL_NOT_COMPLETED", s, false, None))
}
#[derive(Default)]
pub struct Runtime {
    entries: Mutex<Entries>,
}
#[derive(Default)]
struct Entries {
    pending: HashMap<String, (Instant, Prepared)>,
    running: HashMap<String, (String, Option<oneshot::Sender<()>>)>,
}
struct Guard<'a>(&'a Runtime, String);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if let Ok(mut e) = self.0.entries.lock() {
            e.running.remove(&self.1);
        }
    }
}
#[derive(Serialize)]
pub struct Quote {
    ticket: String,
    worst_cents: u64,
    already_cents: u64,
    calls_used: u32,
    valid_seconds: u32,
    cached: Option<Answer>,
    prior_status: Option<String>,
}
#[derive(Serialize)]
pub struct Answer {
    pub pages: Vec<Suggestion>,
    pub review: Option<Vec<review::Issue>>,
    pub teaching: Option<studio_models::dispatch::teaching::RichProposal>,
    pub actual_cents: Option<u64>,
    pub held_cents: u64,
    pub request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    ticket: String,
    #[serde(default)]
    retry_unknown: bool,
}

#[tauri::command]
pub async fn model_prepare_send(
    state: State<'_, Arc<AppState>>,
    runtime: State<'_, Runtime>,
    req: IpcRequest<Prepare>,
) -> Api<Quote> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let p = match req.body.build() {
        Ok(p) => p,
        Err(e) => return no(e),
    };
    stage(&state, &runtime, p).await
}

#[tauri::command]
pub async fn model_prepare_probe(
    state: State<'_, Arc<AppState>>,
    runtime: State<'_, Runtime>,
    req: IpcRequest<studio_models::dispatch::probe::Probe>,
) -> Api<Quote> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let p = match req.body.prepare(&req.request_id) {
        Ok(p) => p,
        Err(e) => return no(e),
    };
    stage(&state, &runtime, p).await
}

// No cloud service has a verified grant in this personal/offline candidate.
const GRANTED_ENDPOINTS: &[(&str, &str, &str)] = &[];
fn admitted(p: &Prepared) -> bool {
    GRANTED_ENDPOINTS.iter().any(|&(provider, base, model)| {
        provider == p.input.scope.provider
            && base == p.input.scope.base_url
            && model == p.input.scope.model
    })
}
fn current_ticket(age: Duration) -> bool {
    age < Duration::from_secs(300)
}

async fn stage(state: &AppState, runtime: &Runtime, p: Prepared) -> Api<Quote> {
    let (spent, calls, prior) = match inspect(
        state.store.pool(),
        state.store.is_read_only(),
        &p,
        None,
        false,
    )
    .await
    {
        Ok(x) => x,
        Err(e) => return no(e),
    };
    if let Some(r) = prior.as_ref() {
        if let Some(content) = r.content.as_ref() {
            let a = match validated(&p, content, r.actual, r.held as u64, r.id.clone()) {
                Ok(a) => a,
                Err(_) => return no("缓存数据已损坏，本次未发送。"),
            };
            return Ok(IpcResponse::success(
                Quote {
                    ticket: String::new(),
                    worst_cents: 0,
                    already_cents: spent,
                    calls_used: calls,
                    valid_seconds: 0,
                    cached: Some(a),
                    prior_status: None,
                },
                None,
                None,
            ));
        }
        if r.state != "response_invalid"
            || r.actual.is_none()
            || r.attempts > i64::from(p.input.scope.max_retries)
        {
            return no("该页窗已有外发记录，请核对回执；不出票、不重发。");
        }
    }
    if !admitted(&p) {
        return no("本机候选未准用此服务；未出票、未发送、未扣费。");
    }
    let id = uuid::Uuid::new_v4().to_string();
    let q = Quote {
        ticket: id.clone(),
        worst_cents: p.worst,
        already_cents: spent,
        calls_used: calls,
        valid_seconds: 300,
        cached: None,
        prior_status: prior.map(|_| "settled_invalid".to_string()),
    };
    let mut entries = runtime
        .entries
        .lock()
        .map_err(|_| "无法准备请求。".to_string())?;
    entries
        .pending
        .retain(|_, (t, _)| current_ticket(t.elapsed()));
    let bytes = entries
        .pending
        .values()
        .map(|(_, v)| {
            v.input
                .selected
                .iter()
                .filter_map(|pg| pg.image.as_ref())
                .map(String::len)
                .sum::<usize>()
        })
        .sum::<usize>()
        + p.input
            .selected
            .iter()
            .filter_map(|pg| pg.image.as_ref())
            .map(String::len)
            .sum::<usize>();
    if entries.pending.len() >= 128 || bytes > 20_000_000 {
        return no("本次页窗或图片过多，请分批预览。");
    }
    entries.pending.insert(id, (Instant::now(), p));
    Ok(IpcResponse::success(q, None, None))
}
#[tauri::command]
pub fn model_drop_ticket(runtime: State<'_, Runtime>, req: IpcRequest<Token>) -> Api<bool> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let mut entries = runtime
        .entries
        .lock()
        .map_err(|_| "无法撤回请求。".to_string())?;
    entries.pending.remove(&req.body.ticket);
    if let Some(cancel) = entries
        .running
        .get_mut(&req.body.ticket)
        .and_then(|(_, sender)| sender.take())
    {
        let _ = cancel.send(());
    }
    Ok(IpcResponse::success(true, None, None))
}
#[tauri::command]
pub async fn model_dispatch(
    state: State<'_, Arc<AppState>>,
    runtime: State<'_, Runtime>,
    req: IpcRequest<Token>,
) -> Api<Answer> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let id = req.body.ticket;
    let (p, mut cancelled) = {
        let mut entries = runtime
            .entries
            .lock()
            .map_err(|_| "无法读取授权。".to_string())?;
        let Some((when, p)) = entries.pending.remove(&id) else {
            return no("授权已用或已撤回。");
        };
        if !current_ticket(when.elapsed()) {
            return no("授权已过期，请重新预览。");
        }
        if !admitted(&p) {
            return no("当前候选未准用此服务，授权已作废，未发送。");
        }
        let key = checkpoint::key(&p).map_err(String::from)?;
        if entries.running.values().any(|(k, _)| *k == key) {
            return no("同一页窗仍在运行，不会重复发送。");
        }
        let (tx, rx) = oneshot::channel();
        entries.running.insert(id.clone(), (key, Some(tx)));
        (p, rx)
    };
    let _guard = Guard(&runtime, id.clone());
    let target = match os_key::target(&p.input.scope.provider, &p.input.scope.base_url) {
        Ok(t) => t,
        Err(e) => return no(e),
    };
    let secret = match os_key::read(&target) {
        Ok(k) => k,
        Err(e) => return no(e),
    };
    match inspect(
        state.store.pool(),
        state.store.is_read_only(),
        &p,
        Some(&id),
        req.body.retry_unknown,
    )
    .await
    {
        Ok((_, _, Some(_))) => return no("当前页窗已完成，请重新预览并读取本地结果。"),
        Err(e) => return no(e),
        _ => {}
    }
    let started = Instant::now();
    // Dropping the send future stops uploading/reading. Bytes already sent and vendor billing cannot be undone.
    let reply = http::until_cancel(&mut cancelled, http::send(&p, &secret)).await;
    let elapsed_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let reported = reply.as_ref().ok().and_then(|r| r.usage.as_ref());
    let prompt_tokens = reported.and_then(|u| i64::try_from(u.prompt_tokens).ok());
    let completion_tokens = reported.and_then(|u| i64::try_from(u.completion_tokens).ok());
    let actual = reply
        .as_ref()
        .ok()
        .and_then(|r| r.usage.as_ref())
        .and_then(|u| {
            p.input
                .price
                .cost(u.prompt_tokens, u.completion_tokens, p.images)
        })
        .and_then(|v| i64::try_from(v).ok());
    let received = reply.is_ok();
    let result = reply.and_then(|r| r.content).and_then(|content| {
        let answer = validated(&p, &content, actual, p.worst, id.clone())?;
        Ok((
            answer,
            if p.input.scope.task == studio_models::dispatch::probe::TASK {
                "STUDIO_OK".to_owned()
            } else {
                content
            },
        ))
    });
    let status = match &result {
        Ok(_) if actual.is_none() => "usage_unknown",
        Ok(_) => "completed",
        Err(e) if e.contains("中止") => "cancelled_unknown",
        Err(_) if received => "response_invalid",
        Err(e)
            if matches!(
                *e,
                "服务限流，未自动重试。"
                    | "服务拒绝凭据，请检查 Key。"
                    | "未找到服务或模型。"
                    | "服务要求重定向，已停止。"
                    | "服务请求失败，未自动重试。"
            ) =>
        {
            "service_rejected"
        }
        Err(_) => "error",
    };
    if let Err(e) = checkpoint::finish(
        state.store.pool(),
        &id,
        result.as_ref().ok().map(|(_, s)| s.as_str()),
        status,
        actual,
        (prompt_tokens, completion_tokens),
        elapsed_ms,
    )
    .await
    {
        return no(e);
    }
    match result {
        Ok((a, _)) => Ok(IpcResponse::success(a, None, None)),
        Err(e) => no(e),
    }
}
fn validated(
    p: &Prepared,
    content: &str,
    actual: Option<i64>,
    held: u64,
    id: String,
) -> Result<Answer, &'static str> {
    let (pages, review, teaching) = if p.input.scope.task == studio_models::dispatch::probe::TASK {
        studio_models::dispatch::probe::verify(content)?;
        (vec![], None, None)
    } else if p.input.scope.task.starts_with("course_review:") {
        (vec![], Some(review::verify(&p.input, content)?), None)
    } else if p.input.scope.task == "teaching_plan" {
        let teach = studio_models::dispatch::teaching::verify(p, content)?;
        // The full review component owns explicit per-unit/pair acceptance. Do not offer the
        // aggregate narration as a shortcut around quote, quiz or markup review.
        (vec![], None, Some(teach.proposal))
    } else {
        (p.suggestions(content)?, None, None)
    };
    Ok(Answer {
        pages,
        review,
        teaching,
        actual_cents: actual.map(|c| c as u64),
        held_cents: held,
        request_id: id,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    profile: String,
    base_url: String,
}
#[tauri::command]
pub fn model_saved_key(req: IpcRequest<Profile>) -> Api<bool> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let t = match os_key::target(&req.body.profile, &req.body.base_url) {
        Ok(t) => t,
        Err(e) => return no(e),
    };
    // Never send, reveal the secret, or put the service's auth state in the UI.
    Ok(IpcResponse::success(os_key::read(&t).is_ok(), None, None))
}
#[tauri::command]
pub fn model_clear_key(runtime: State<'_, Runtime>, req: IpcRequest<Profile>) -> Api<bool> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let target = match os_key::target(&req.body.profile, &req.body.base_url) {
        Ok(v) => v,
        Err(e) => return no(e),
    };
    let mut entries = runtime
        .entries
        .lock()
        .map_err(|_| "凭据尚未清除。".to_owned())?;
    if let Err(e) = os_key::remove(&target) {
        return no(e);
    }
    entries.pending.retain(|_, (_, p)| {
        os_key::target(&p.input.scope.provider, &p.input.scope.base_url)
            .ok()
            .as_ref()
            != Some(&target)
    });
    Ok(IpcResponse::success(true, None, None))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    project: String,
}
#[derive(sqlx::FromRow, Serialize)]
pub struct LogRow {
    request_id: String,
    created_at: String,
    model: String,
    provider: String,
    held: i64,
    actual: Option<i64>,
    state: String,
    scope_sha: String,
}
#[tauri::command]
pub async fn model_receipts(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Project>,
) -> Api<Vec<LogRow>> {
    if req.v != IPC_PROTOCOL_VERSION || !super::project::valid_id(&req.body.project) {
        return no("项目请求无效。");
    }
    let db = state.store.pool();
    match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='model_call_receipts_v1'",
    )
    .fetch_one(db)
    .await
    {
        Ok(0) => return Ok(IpcResponse::success(vec![], None, None)),
        Err(_) => return no("无法读取本机回执。"),
        _ => (),
    }
    match sqlx::query_as::<_,LogRow>("SELECT request_id,created_at,model,provider,held,actual,state,scope_sha FROM model_call_receipts_v1 WHERE project=? ORDER BY rowid DESC").bind(&req.body.project).fetch_all(db).await{
        Ok(rows)=>Ok(IpcResponse::success(rows,None,None)),Err(_)=>no("无法读取本机回执。")
    }
}

#[cfg(test)]
mod s11_acceptance {
    use super::*;
    #[test]
    fn frozen_offline_candidate_denies_all_and_ticket_expiry_is_independent_of_http_timeout() {
        assert!(GRANTED_ENDPOINTS.is_empty());
        assert!(current_ticket(Duration::from_secs(299)));
        assert!(!current_ticket(Duration::from_secs(300)));
        assert!(!current_ticket(Duration::from_secs(301)));
    }
}
