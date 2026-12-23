use super::Prepared;
const TABLE:&str="CREATE TABLE IF NOT EXISTS model_call_receipts_v1 (
 request_id TEXT PRIMARY KEY, project TEXT NOT NULL, revision INTEGER NOT NULL, seq INTEGER NOT NULL,
 scope_sha TEXT NOT NULL, model TEXT NOT NULL, provider TEXT NOT NULL, prompt_version TEXT NOT NULL,
 intent_sha TEXT NOT NULL, price_json TEXT NOT NULL, prompt_tokens INTEGER, completion_tokens INTEGER, elapsed_ms INTEGER, held INTEGER NOT NULL CHECK(held >= 0), actual INTEGER, state TEXT NOT NULL, created_at TEXT DEFAULT CURRENT_TIMESTAMP)";
pub async fn budget(
    pool: &sqlx::SqlitePool,
    read_only: bool,
    p: &Prepared,
    reserve: Option<&str>,
) -> Result<(u64, u32), &'static str> {
    if read_only {
        return Err("当前项目库只读，未发送。");
    }
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "无法取得项目锁。")?;
    sqlx::query(TABLE)
        .execute(&mut *tx)
        .await
        .map_err(|_| "用量账本不可写。")?;
    let d = &p.input;
    let current:i64=sqlx::query_scalar("SELECT count(*) FROM projects p JOIN revisions r ON r.project_id=p.id AND r.rev=p.active_rev WHERE p.id=? AND p.archived_at IS NULL AND p.active_rev=? AND r.draft_seq=? AND p.source_sha=? AND r.state='draft'")
       .bind(&d.project).bind(i64::from(d.revision)).bind(i64::from(d.seq)).bind(&d.scope.source_sha256)
       .fetch_one(&mut *tx).await.map_err(|_|"无法核对当前项目。")?;
    if current != 1 {
        return Err("项目、版本或讲稿已变化，请保存后重新确认。");
    }
    let (spent,calls):(i64,i64)=sqlx::query_as("SELECT coalesce(sum(coalesce(actual,held)),0),count(*) FROM model_call_receipts_v1 WHERE project=?")
       .bind(&d.project).fetch_one(&mut *tx).await.map_err(|_|"用量账本读取失败。")?;
    if spent < 0
        || (spent as u64)
            .checked_add(p.worst)
            .is_none_or(|v| v > d.scope.budget_usd_cents)
        || calls >= i64::from(d.scope.max_calls)
    {
        return Err("本课程剩余金额或次数不足，未发送。");
    }
    if let Some(id) = reserve {
        sqlx::query("INSERT INTO model_call_receipts_v1 (request_id,project,revision,seq,scope_sha,model,provider,prompt_version,intent_sha,price_json,held,state) VALUES (?,?,?,?,?,?,?,?,?,?,?,'reserved')")
        .bind(id).bind(&d.project).bind(i64::from(d.revision)).bind(i64::from(d.seq)).bind(&d.confirmed_scope_sha)
        .bind(&d.scope.model).bind(&d.scope.provider).bind(super::PROMPT_VERSION).bind(super::digest(&(super::PROMPT_VERSION,&p.input.confirmed_scope_sha,&p.input.price,&p.input.project,p.input.revision,p.input.seq)).ok_or("请求摘要生成失败。")?).bind(serde_json::to_string(&p.input.price).map_err(|_|"费率记录失败。")?).bind(i64::try_from(p.worst).map_err(|_|"费率超出范围。")?)
        .execute(&mut *tx).await.map_err(|_|"无法预留调用预算，未发送。")?;
    }
    tx.commit().await.map_err(|_| "无法写入预算。")?;
    Ok((spent as u64, calls as u32))
}
