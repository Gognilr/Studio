//! One local voice-only scratchpad per Studio data root. Never a PPT revision.
use crate::StudioStore;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use thiserror::Error;

const INIT: &str = "CREATE TABLE IF NOT EXISTS standalone_voice_draft (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    seq INTEGER NOT NULL CHECK(seq BETWEEN 1 AND 4294967295),
    script TEXT NOT NULL,
    glossary TEXT NOT NULL
)";
const INSERT: &str = "INSERT INTO standalone_voice_draft(id, seq, script, glossary)
    VALUES (1, 1, ?1, ?2) ON CONFLICT(id) DO NOTHING";
const UPDATE: &str = "UPDATE standalone_voice_draft SET script = ?1, glossary = ?2, seq = seq + 1
    WHERE id = 1 AND seq = ?3";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceDraft {
    pub script: String,
    pub glossary: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub readings: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Error)]
pub enum VoiceDraftError {
    #[error("独立配音替读数据无效，未覆盖原稿。")]
    InvalidReadings,
    #[error("仅配音草稿已在其他窗口更改，请先复制当前文字，再重新打开。")]
    Conflict,
    #[error("本机数据库只读，无法保存仅配音草稿。请先复制当前文字。")]
    ReadOnly,
    #[error("无法读写仅配音草稿，请检查磁盘空间和数据目录权限后重试。")]
    Storage(#[from] sqlx::Error),
}

impl StudioStore {
    pub async fn load_voice_draft(&self) -> Result<(VoiceDraft, u32), VoiceDraftError> {
        // Older libraries have no scratchpad. Never create one just by reading.
        let exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table'
             AND name = 'standalone_voice_draft')",
        )
        .fetch_one(self.pool())
        .await?;
        if exists == 0 {
            return Ok((VoiceDraft::default(), 0));
        }
        let row =
            sqlx::query("SELECT seq, script, glossary FROM standalone_voice_draft WHERE id = 1")
                .fetch_optional(self.pool())
                .await?;
        let Some(row) = row else {
            return Ok((VoiceDraft::default(), 0));
        };
        let seq: i64 = row.try_get("seq")?;
        let has:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='standalone_voice_readings')").fetch_one(self.pool()).await?;
        let readings = if has == 0 {
            Default::default()
        } else {
            let raw: Option<String> = sqlx::query_scalar(
                "SELECT body FROM standalone_voice_readings WHERE id=1 AND seq=?",
            )
            .bind(seq)
            .fetch_optional(self.pool())
            .await?;
            raw.map(|v| serde_json::from_str(&v).map_err(|_| VoiceDraftError::InvalidReadings))
                .transpose()?
                .unwrap_or_default()
        };
        Ok((
            VoiceDraft {
                readings,
                script: row.try_get("script")?,
                glossary: row.try_get("glossary")?,
            },
            row.try_get("seq")?,
        ))
    }

    pub async fn save_voice_draft(
        &self,
        draft: &VoiceDraft,
        expected_seq: u32,
    ) -> Result<u32, VoiceDraftError> {
        if self.is_read_only() {
            return Err(VoiceDraftError::ReadOnly);
        }
        let next = expected_seq
            .checked_add(1)
            .ok_or(VoiceDraftError::Conflict)?;
        let mut tx = self.pool().begin().await?;
        let changed = if expected_seq == 0 {
            sqlx::query(INIT).execute(&mut *tx).await?;
            sqlx::query(INSERT)
                .bind(&draft.script)
                .bind(&draft.glossary)
                .execute(&mut *tx)
                .await?
        } else {
            sqlx::query(UPDATE)
                .bind(&draft.script)
                .bind(&draft.glossary)
                .bind(expected_seq)
                .execute(&mut *tx)
                .await?
        };
        if changed.rows_affected() != 1 {
            return Err(VoiceDraftError::Conflict);
        }
        // Source spans can exceed 120 characters when the glossary shortens a term.
        if draft.readings.len() > 500
            || draft.readings.keys().map(String::len).sum::<usize>() > 4 * 1024 * 1024
            || draft.readings.iter().any(|(k, v)| {
                k.is_empty()
                    || (k.len() > 36
                        && !((k.starts_with("r1:") || k.starts_with("hold:r1:"))
                            && k.len() <= 120_256))
                    || v.trim().is_empty()
                    || v.chars().count() > 120
                    || v.contains(char::is_control)
            })
        {
            return Err(VoiceDraftError::InvalidReadings);
        }
        sqlx::query("CREATE TABLE IF NOT EXISTS standalone_voice_readings(id INTEGER PRIMARY KEY CHECK(id=1),seq INTEGER NOT NULL,body TEXT NOT NULL)").execute(&mut *tx).await?;
        let body =
            serde_json::to_string(&draft.readings).map_err(|_| VoiceDraftError::InvalidReadings)?;
        sqlx::query("INSERT INTO standalone_voice_readings(id,seq,body) VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET seq=excluded.seq, body=excluded.body").bind(next).bind(body).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn close(store: StudioStore) {
        // Drain late SQLx connections before reopening/deleting Windows fixtures.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                store.pool().close().await;
                if store.pool().size() == 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("voice draft fixture remained open");
    }

    #[tokio::test]
    async fn voice_only_text_survives_restart_and_rejects_stale_and_failed_writes() {
        let dir = tempfile::tempdir().unwrap();
        let store = StudioStore::open(dir.path()).await.unwrap().store;
        let draft = VoiceDraft {
            script: "第一段。\n\n第二段。 ".repeat(200),
            glossary: "PPT => P-P-T".into(),
            readings: [("u0002".into(), "第二句替读".into())].into(),
        };
        let empty = VoiceDraft::default();
        assert_eq!(store.load_voice_draft().await.unwrap(), (empty.clone(), 0));
        assert_eq!(store.save_voice_draft(&draft, 0).await.unwrap(), 1);
        assert!(matches!(
            store.save_voice_draft(&empty, 0).await,
            Err(VoiceDraftError::Conflict)
        ));
        assert!(store.list_projects(false).await.unwrap().is_empty());
        close(store).await;

        let reopened = StudioStore::open(dir.path()).await.unwrap().store;
        assert_eq!(
            reopened.load_voice_draft().await.unwrap(),
            (draft.clone(), 1)
        );
        sqlx::query(
            "CREATE TRIGGER fail_voice BEFORE UPDATE ON standalone_voice_draft
             BEGIN SELECT RAISE(ABORT, 'forced write failure'); END",
        )
        .execute(reopened.pool())
        .await
        .unwrap();
        assert!(reopened.save_voice_draft(&empty, 1).await.is_err());
        assert_eq!(
            reopened.load_voice_draft().await.unwrap(),
            (draft.clone(), 1)
        );
        sqlx::query("DROP TRIGGER fail_voice")
            .execute(reopened.pool())
            .await
            .unwrap();
        assert_eq!(reopened.save_voice_draft(&empty, 1).await.unwrap(), 2);
        assert!(matches!(
            reopened.save_voice_draft(&draft, 1).await,
            Err(VoiceDraftError::Conflict)
        ));
        assert_eq!(reopened.load_voice_draft().await.unwrap(), (empty, 2));
        sqlx::query("UPDATE schema_meta SET schema_version = ?1 WHERE id = 1")
            .bind(crate::CURRENT_SCHEMA_VERSION + 1)
            .execute(reopened.pool())
            .await
            .unwrap();
        close(reopened).await;
        let readonly = StudioStore::open(dir.path()).await.unwrap().store;
        assert!(matches!(
            readonly.save_voice_draft(&draft, 2).await,
            Err(VoiceDraftError::ReadOnly)
        ));
        assert_eq!(
            readonly.load_voice_draft().await.unwrap(),
            (VoiceDraft::default(), 2)
        );
        close(readonly).await;
        dir.close().unwrap();
    }
}
