//! Literal, read-only project copies. Only normalized whitelisted source text is
//! stored, in the library DB. Source paths, external profiles and old approvals are not copied.
use crate::{
    legacy::{scan_legacy_project, LegacySnapshot, LegacyUnit},
    ProjectSummary, StudioStore,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::path::Path;
use studio_domain::{sha256_hex, validate_draft};
use uuid::Uuid;
const INIT:&str="CREATE TABLE IF NOT EXISTS legacy_course_copies(id TEXT PRIMARY KEY, source_hash TEXT NOT NULL UNIQUE, snapshot_json BLOB NOT NULL, normalized_hash TEXT NOT NULL, summary TEXT NOT NULL, created_at TEXT NOT NULL)";
const MAX: usize = 32 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CopySummary {
    pub project_id: String,
    pub title: String,
    pub format: String,
    pub status: String,
    pub unit_count: usize,
    pub page_count: u32,
    pub source_sha256: String,
    pub pptx_sha256: Option<String>,
    pub can_fork: bool,
    pub receipt_state: String,
    pub explanation: String,
}
#[derive(Serialize, Deserialize)]
pub struct OpenCopy {
    #[serde(flatten)]
    pub summary: CopySummary,
    pub units: Vec<LegacyUnit>,
    pub warnings: Vec<String>,
}
fn bad() -> String {
    "历史副本未找到、内容已变化或格式不受支持；未载入也未签收。".into()
}
fn sql(_: sqlx::Error) -> String {
    "无法完成本机历史资料库操作，请检查磁盘及写入权限。".into()
}
fn summary(v: &LegacySnapshot, id: String) -> Result<CopySummary, String> {
    let i = &v.inspection;
    let hash = i
        .source_sha256
        .clone()
        .filter(|s| s.len() == 64 && s.bytes().all(|x| x.is_ascii_hexdigit()))
        .ok_or_else(bad)?;
    if i.unit_count < v.units.len()
        || (i.can_fork && i.unit_count != v.units.len())
        || i.review_bound
    {
        return Err(bad());
    }
    Ok(CopySummary {
        project_id: id,
        title: i.title.clone(),
        format: i.format.clone(),
        status: "imported_read_only_copy".into(),
        unit_count: i.unit_count,
        page_count: i.page_count,
        source_sha256: hash,
        pptx_sha256: i.pptx_sha256.clone(),
        can_fork: i.can_fork
            && v.draft
                .as_ref()
                .is_some_and(|d| d.page_count <= 4096 && validate_draft(d).is_ok()),
        receipt_state: i.receipt_state.clone(),
        explanation: if i.can_fork {
            "已保存独立只读讲稿副本。若要修改，请派生新工程并重新绑定来源、讲师和审核。"
        } else {
            "仅已保存可识别的白名单资料，不是完整旧工程；不继承旧审核或媒体，不能直接制作。"
        }
        .into(),
    })
}
impl StudioStore {
    pub async fn import_legacy_copy(
        &self,
        source: &Path,
        expected: &str,
    ) -> Result<CopySummary, String> {
        if self.is_read_only() {
            return Err("项目库只读，未写入旧课副本".into());
        }
        if source
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
            || !source.is_absolute()
        {
            return Err("请选择明确的本地绝对课程目录".into());
        }
        let src = source.canonicalize().map_err(|_| bad())?;
        let dest = self.data_root().canonicalize().map_err(|_| bad())?;
        if src.starts_with(&dest) || dest.starts_with(&src) {
            return Err("旧课目录与工作资料库不能重叠，原件未改动".into());
        }
        // scan receives the original folder spelling and performs its own symlink/reparse rejection.
        let path = source.to_owned();
        let snapshot = tokio::task::spawn_blocking(move || scan_legacy_project(&path))
            .await
            .map_err(|_| bad())??;
        if snapshot.inspection.source_sha256.as_deref() != Some(expected) {
            return Err("检查后原课程已变化，请重新只读检查；未写入".into());
        }
        let proposed = summary(&snapshot, Uuid::new_v4().to_string())?;
        let bytes = serde_json::to_vec(&snapshot).map_err(|_| bad())?;
        if bytes.len() > MAX {
            return Err("旧课规范化资料超出本机导入上限".into());
        }
        let digest = sha256_hex(&bytes);
        let mut tx = self
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(sql)?;
        sqlx::query(INIT).execute(&mut *tx).await.map_err(sql)?;
        let old = sqlx::query_scalar::<_, String>(
            "SELECT id FROM legacy_course_copies WHERE source_hash=?",
        )
        .bind(expected)
        .fetch_optional(&mut *tx)
        .await
        .map_err(sql)?;
        if let Some(id) = old {
            tx.commit().await.map_err(sql)?;
            return self.open_legacy_copy(&id).await.map(|v| v.summary);
        }
        sqlx::query("INSERT INTO legacy_course_copies(id,source_hash,snapshot_json,normalized_hash,summary,created_at) VALUES(?,?,?,?,?,?)")
    .bind(&proposed.project_id).bind(expected).bind(bytes).bind(digest).bind(serde_json::to_string(&proposed).map_err(|_|bad())?).bind(chrono::Utc::now().to_rfc3339()).execute(&mut *tx).await.map_err(sql)?;
        tx.commit().await.map_err(sql)?;
        Ok(proposed)
    }
    pub async fn list_legacy_copies(&self) -> Result<Vec<CopySummary>, String> {
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='legacy_course_copies')").fetch_one(self.pool()).await.map_err(sql)?;
        if !exists {
            return Ok(vec![]);
        }
        let rows = sqlx::query(
            "SELECT id, source_hash, summary FROM legacy_course_copies ORDER BY created_at DESC,id",
        )
        .fetch_all(self.pool())
        .await
        .map_err(sql)?;
        rows.into_iter()
            .map(|row| {
                let id: String = row.try_get(0).map_err(sql)?;
                let hash: String = row.try_get(1).map_err(sql)?;
                let raw: String = row.try_get(2).map_err(sql)?;
                let v: CopySummary = serde_json::from_str(&raw).map_err(|_| bad())?;
                if v.project_id != id || v.source_sha256 != hash {
                    return Err(bad());
                }
                Ok(v)
            })
            .collect()
    }
    async fn read_copy(&self, id: &str) -> Result<(LegacySnapshot, CopySummary), String> {
        if Uuid::parse_str(id).is_err() {
            return Err(bad());
        }
        let row=sqlx::query("SELECT source_hash,snapshot_json,normalized_hash FROM legacy_course_copies WHERE id=? AND length(snapshot_json)<=?").bind(id).bind(MAX as i64).fetch_optional(self.pool()).await.map_err(sql)?.ok_or_else(bad)?;
        let bytes: Vec<u8> = row.try_get(1).map_err(sql)?;
        if sha256_hex(&bytes) != row.try_get::<String, _>(2).map_err(sql)? {
            return Err(bad());
        }
        let snap: LegacySnapshot = serde_json::from_slice(&bytes).map_err(|_| bad())?;
        let sum = summary(&snap, id.into())?;
        if row.try_get::<String, _>(0).map_err(sql)? != sum.source_sha256 {
            return Err(bad());
        }
        Ok((snap, sum))
    }
    pub async fn open_legacy_copy(&self, id: &str) -> Result<OpenCopy, String> {
        let (v, sum) = self.read_copy(id).await?;
        Ok(OpenCopy {
            summary: sum,
            units: v.units,
            warnings: v.warnings,
        })
    }
    pub async fn fork_legacy_copy(
        &self,
        id: &str,
        expected: &str,
    ) -> Result<ProjectSummary, String> {
        if self.is_read_only() {
            return Err("项目库只读，未派生".into());
        }
        let (snap, sum) = self.read_copy(id).await?;
        if !sum.can_fork || sum.source_sha256 != expected {
            return Err("副本未核实、不支持无损转换或指纹不符，不能创建编辑工程".into());
        }
        let draft = snap.draft.ok_or_else(bad)?;
        if draft.page_count > 4096
            || sum.pptx_sha256.as_deref() != Some(&draft.source_sha256)
            || validate_draft(&draft).is_err()
        {
            return Err(bad());
        }
        // New UUID & version; original directory and immutable SQL row stay untouched.
        self.create_project(&draft.title, &draft.source_sha256, &draft)
            .await
            .map_err(|_| "创建新的本机编辑工程失败；已存只读副本未改变".to_string())
    }
}
