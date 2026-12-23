//! The only paid dispatch IPC. SQLite commits a worst-case hold BEFORE any HTTP bytes.
use super::{AppState, Arc, Mutex, State};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use studio_jobs::{IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION};
use studio_models::{
    dispatch::{http, ledger::budget, Prepare, Prepared, Suggestion},
    os_key,
};
type Api<T> = Result<IpcResponse<T>, String>;
fn no<T>(s: &str) -> Api<T> {
    Ok(IpcResponse::failure("MODEL_NOT_COMPLETED", s, false, None))
}
#[derive(Default)]
pub struct Runtime {
    pending: Mutex<Option<(String, Instant, Prepared)>>,
}
#[derive(Serialize)]
pub struct Quote {
    ticket: String,
    worst_cents: u64,
    already_cents: u64,
    calls_used: u32,
    valid_seconds: u32,
}
#[derive(Serialize)]
pub struct Answer {
    pub pages: Vec<Suggestion>,
    pub actual_cents: Option<u64>,
    pub held_cents: u64,
    pub request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    ticket: String,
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
    let (spent, calls) =
        match budget(state.store.pool(), state.store.is_read_only(), &p, None).await {
            Ok(x) => x,
            Err(e) => return no(e),
        };
    let id = uuid::Uuid::new_v4().to_string();
    let q = Quote {
        ticket: id.clone(),
        worst_cents: p.worst,
        already_cents: spent,
        calls_used: calls,
        valid_seconds: 300,
    };
    let mut lock = runtime
        .pending
        .lock()
        .map_err(|_| "无法准备请求。".to_string())?;
    *lock = Some((id, Instant::now(), p));
    Ok(IpcResponse::success(q, None, None))
}
#[tauri::command]
pub fn model_drop_ticket(runtime: State<'_, Runtime>, req: IpcRequest<Token>) -> Api<bool> {
    if req.v != IPC_PROTOCOL_VERSION {
        return no("请求版本不匹配。");
    }
    let mut lock = runtime
        .pending
        .lock()
        .map_err(|_| "无法撤回请求。".to_string())?;
    if lock
        .as_ref()
        .is_some_and(|(id, _, _)| id == &req.body.ticket)
    {
        lock.take();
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
    let p = {
        let mut lock = runtime
            .pending
            .lock()
            .map_err(|_| "无法读取授权。".to_string())?;
        if lock.as_ref().is_none_or(|(key, _, _)| key != &id) {
            return no("授权已用或已撤回。");
        }
        let (_, when, p) = lock.take().unwrap();
        if when.elapsed() > Duration::from_secs(300) {
            return no("授权已过期，请重新预览。");
        }
        p
    };
    let target = match os_key::target(&p.input.scope.provider, &p.input.scope.base_url) {
        Ok(t) => t,
        Err(e) => return no(e),
    };
    let secret = match os_key::read(&target) {
        Ok(k) => k,
        Err(e) => return no(e),
    };
    if let Err(e) = budget(
        state.store.pool(),
        state.store.is_read_only(),
        &p,
        Some(&id),
    )
    .await
    {
        return no(e);
    }
    // No automatic retries, no fallback to a different origin. Unknown usage retains its hold.
    let started = Instant::now();
    let reply = http::send(&p, &secret).await;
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
    let pages = reply
        .and_then(|r| r.content)
        .and_then(|s| p.suggestions(&s));
    let status = if pages.is_err() {
        "error"
    } else if actual.is_none() {
        "usage_unknown"
    } else {
        "completed"
    };
    if sqlx::query("UPDATE model_call_receipts_v1 SET actual=?,state=?,prompt_tokens=?,completion_tokens=?,elapsed_ms=? WHERE request_id=?")
        .bind(actual)
        .bind(status).bind(prompt_tokens).bind(completion_tokens).bind(elapsed_ms)
        .bind(&id)
        .execute(state.store.pool())
        .await
        .is_err()
    {
        return no("费用回执写入失败，已保留预留金额，不会重发。");
    }
    match pages {
        Ok(pages) => Ok(IpcResponse::success(
            Answer {
                pages,
                actual_cents: actual.map(|n| n as u64),
                held_cents: p.worst,
                request_id: id,
            },
            None,
            None,
        )),
        Err(e) => no(e),
    }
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
    match sqlx::query_as::<_,LogRow>("SELECT request_id,created_at,model,provider,held,actual,state,scope_sha FROM model_call_receipts_v1 WHERE project=? ORDER BY rowid DESC LIMIT 50").bind(&req.body.project).fetch_all(db).await{
        Ok(rows)=>Ok(IpcResponse::success(rows,None,None)),Err(_)=>no("无法读取本机回执。")
    }
}
