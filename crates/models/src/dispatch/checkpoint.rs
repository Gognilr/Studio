//! Successful results stay in this user's local SQLite database. History is never an outbound prompt.
use super::{digest, Prepared};
use sqlx::{Sqlite, SqlitePool, Transaction};
const TABLE:&str="CREATE TABLE IF NOT EXISTS model_windows_v1 (
 request_id TEXT PRIMARY KEY, cache_key TEXT NOT NULL, project TEXT NOT NULL, revision INTEGER NOT NULL,
 state TEXT NOT NULL, validated_content TEXT, created_at TEXT DEFAULT CURRENT_TIMESTAMP)";
const I: &str =
    "CREATE INDEX IF NOT EXISTS idx_model_window ON model_windows_v1(project,revision,cache_key)";
pub struct Prior {
    pub id: String,
    pub content: Option<String>,
    pub state: String,
    pub attempts: i64,
    pub actual: Option<i64>,
    pub held: i64,
}
pub fn key(p: &Prepared) -> Result<String, &'static str> {
    // Prices and ceilings don't change existing content. Changing models, selected data/permission,
    // neighboring draft or previously locked text never silently reuses a different suggestion.
    let s = &p.input.scope;
    digest(&(
        p.version(),
        "teaching-window-v2",
        &p.input.project,
        p.input.revision,
        &s.source_sha256,
        &s.provider,
        &s.base_url,
        &s.model,
        &s.task,
        &s.context_sha256,
        &s.pages,
        &p.input.local_context_sha,
    ))
    .ok_or("无法计算页窗指纹。")
}
pub async fn schema(tx: &mut Transaction<'_, Sqlite>) -> Result<(), &'static str> {
    for stmt in [TABLE, I] {
        sqlx::query(stmt)
            .execute(&mut **tx)
            .await
            .map_err(|_| "无法打开本机检查点。")?;
    }
    Ok(())
}
pub async fn current(tx: &mut Transaction<'_, Sqlite>, p: &Prepared) -> Result<(), &'static str> {
    let d = &p.input;
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM projects p JOIN revisions r ON r.project_id=p.id AND r.rev=p.active_rev WHERE p.id=? AND p.archived_at IS NULL AND p.active_rev=? AND r.draft_seq=? AND p.source_sha=? AND r.state='draft'")
      .bind(&d.project).bind(d.revision as i64).bind(d.seq as i64).bind(&d.scope.source_sha256)
      .fetch_one(&mut **tx).await.map_err(|_|"无法核对当前项目。")?;
    if n != 1 {
        return Err("项目、版本或讲稿已变化，请保存后重新确认。");
    }
    Ok(())
}
pub async fn previous(
    tx: &mut Transaction<'_, Sqlite>,
    p: &Prepared,
) -> Result<Option<Prior>, &'static str> {
    let k = key(p)?;
    let project = &p.input.project;
    let rev = p.input.revision as i64;
    let row=sqlx::query_as::<_,(String,Option<String>,String,i64,Option<i64>,i64)>("SELECT w.request_id,w.validated_content,w.state, (SELECT count(*) FROM model_windows_v1 a WHERE a.project=w.project AND a.revision=w.revision AND a.cache_key=w.cache_key),r.actual,r.held FROM model_windows_v1 w JOIN model_call_receipts_v1 r ON r.request_id=w.request_id WHERE w.project=? AND w.revision=? AND w.cache_key=? ORDER BY w.rowid DESC LIMIT 1")
      .bind(project).bind(rev).bind(k).fetch_optional(&mut **tx).await.map_err(|_|"无法读取页窗记录。")?;
    Ok(
        row.map(|(id, content, state, attempts, actual, held)| Prior {
            id,
            content,
            state,
            attempts,
            actual,
            held,
        }),
    )
}
pub async fn begin(
    tx: &mut Transaction<'_, Sqlite>,
    p: &Prepared,
    id: &str,
) -> Result<(), &'static str> {
    sqlx::query("INSERT INTO model_windows_v1(request_id,cache_key,project,revision,state)VALUES(?,?,?,?,'reserved')")
    .bind(id).bind(key(p)?).bind(&p.input.project).bind(p.input.revision as i64).execute(&mut **tx).await.map_err(|_|"不能预留本次页窗。")?;
    Ok(())
}
pub async fn finish(
    pool: &SqlitePool,
    id: &str,
    content: Option<&str>,
    state: &str,
    actual: Option<i64>,
    tokens: (Option<i64>, Option<i64>),
    elapsed: i64,
) -> Result<(), &'static str> {
    let (prompt, completion) = tokens;
    let mut tx = pool.begin().await.map_err(|_| "无法写入本机回执。")?;
    let changed = sqlx::query("UPDATE model_call_receipts_v1 SET actual=?,state=?,prompt_tokens=?,completion_tokens=?,elapsed_ms=? WHERE request_id=? AND state='reserved'").bind(actual).bind(state).bind(prompt).bind(completion).bind(elapsed).bind(id).execute(&mut *tx).await.map_err(|_|"无法更新费用回执。")?;
    // The first terminal receipt wins. A replay never changes costs or validated content.
    if changed.rows_affected() != 1 {
        return Err("本次调用未预留或已登记，不重复写回。");
    }
    sqlx::query("UPDATE model_windows_v1 SET validated_content=?,state=? WHERE request_id=?")
        .bind(content)
        .bind(state)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "无法保存页窗记录。")?;
    tx.commit()
        .await
        .map_err(|_| "无法提交本机回执；不会自动重试。")
}
