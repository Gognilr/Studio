//! Local publication receipts only; this ledger never proves that a file still
//! exists or that a different draft has been reviewed. No absolute private paths.
use super::StudioStore;
use serde::{Deserialize, Serialize};
use sqlx::Row;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliveryRecord {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media_bundle_sha256: String,
    pub delivered_at: String,
    pub version: u32,
    pub seq: u32,
    pub delivery_name: String,
    pub files: Vec<String>,
}
fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.trim() == s
        && !s.starts_with('.')
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}
fn validate(r: &DeliveryRecord) -> bool {
    chrono::DateTime::parse_from_rfc3339(&r.delivered_at).is_ok()
        && r.version > 0
        && r.seq > 0
        && name_ok(&r.delivery_name)
        && !r.files.is_empty()
        && r.files.len() <= 8192
        && r.files
            .iter()
            .all(|f| f.len() <= 512 && f.split('/').all(name_ok))
}
const CREATE:&str="CREATE TABLE IF NOT EXISTS delivered_bundles(id INTEGER PRIMARY KEY,project_id TEXT NOT NULL REFERENCES projects(id),rev INTEGER NOT NULL,seq INTEGER NOT NULL,bundle_hash TEXT NOT NULL,delivered_at TEXT NOT NULL,payload TEXT NOT NULL)";
fn bad() -> String {
    "交付历史不可用，已交付的文件不会因此被删除。".into()
}
impl StudioStore {
    /// This table is not a permission or a publication record. Registration further
    /// requires a full verification of the final native directory and its files.
    pub async fn prepare_publication(
        &self,
        id: &str,
        r: u32,
        s: u32,
        proof: &str,
    ) -> Result<(), String> {
        if self.is_read_only() {
            return Err(bad());
        }
        let mut tx = self
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| bad())?;
        sqlx::query("CREATE TABLE IF NOT EXISTS publication_proofs(project_id TEXT NOT NULL REFERENCES projects(id),rev INTEGER NOT NULL,seq INTEGER NOT NULL,proof TEXT NOT NULL,PRIMARY KEY(project_id,rev,seq,proof))").execute(&mut *tx).await.map_err(|_|bad())?;
        sqlx::query("INSERT OR IGNORE INTO publication_proofs VALUES(?,?,?,?)")
            .bind(id)
            .bind(r)
            .bind(s)
            .bind(proof)
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
        tx.commit().await.map_err(|_| bad())
    }
    pub async fn publication_prepared(
        &self,
        id: &str,
        r: u32,
        s: u32,
        proof: &str,
    ) -> Result<bool, String> {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM publication_proofs WHERE project_id=? AND rev=? AND seq=? AND proof=?)").bind(id).bind(r).bind(s).bind(proof).fetch_one(self.pool()).await.map_err(|_|bad())
    }

    /// At most a single final filesystem rename while the current revision cannot
    /// be changed. No media bytes are processed here. The transaction has no
    /// writes: failure to close SQLite must not turn an already-published file into a false failure.
    pub async fn publish_if_current(
        &self,
        id: &str,
        rev: u32,
        seq: u32,
        publish: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<(), String> {
        if self.is_read_only() {
            return Err(bad());
        }
        let mut tx = self
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| bad())?;
        let current:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM projects p JOIN revisions r ON p.id=r.project_id AND p.active_rev=r.rev WHERE p.id=? AND r.rev=? AND r.draft_seq=? AND p.archived_at IS NULL)")
            .bind(id).bind(rev).bind(seq).fetch_one(&mut *tx).await.map_err(|_|bad())?;
        if !current {
            return Err(bad());
        }
        let result = publish().map_err(|_| bad());
        drop(tx);
        result
    }

    /// Only called after the native exporter successfully commits and returns its concrete index.
    /// It is not exposed to IPC as a write command.
    pub async fn record_native_delivery(
        &self,
        id: &str,
        hash: &str,
        entry: DeliveryRecord,
    ) -> Result<(), String> {
        if self.is_read_only()
            || uuid::Uuid::parse_str(id).is_err()
            || hash.len() != 64
            || !hash.bytes().all(|c| c.is_ascii_hexdigit())
            || !validate(&entry)
        {
            return Err(bad());
        }
        let payload = serde_json::to_string(&entry).map_err(|_| bad())?;
        let mut tx = self
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| bad())?;
        sqlx::query(CREATE)
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
        // Serialized write transaction: retrying the exact same recorded physical publication
        // must not create another history row; same content in a different target is distinct.
        let found:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM delivered_bundles WHERE project_id=? AND rev=? AND seq=? AND bundle_hash=? AND delivered_at=? AND payload=?)")
            .bind(id).bind(entry.version).bind(entry.seq).bind(hash).bind(&entry.delivered_at).bind(&payload)
            .fetch_one(&mut *tx).await.map_err(|_|bad())?;
        if found {
            return tx.commit().await.map_err(|_| bad());
        }
        let res=sqlx::query("INSERT INTO delivered_bundles(project_id,rev,seq,bundle_hash,delivered_at,payload) SELECT project_id,?,?,?, ?,? FROM revisions WHERE project_id=? AND rev=? AND draft_seq>=?")
       .bind(entry.version).bind(entry.seq).bind(hash).bind(entry.delivered_at).bind(payload).bind(id).bind(entry.version).bind(entry.seq).execute(&mut *tx).await.map_err(|_|bad())?;
        if res.rows_affected() != 1 {
            return Err(bad());
        }
        tx.commit().await.map_err(|_| bad())
    }
    pub async fn project_delivery_records(
        &self,
        id: &str,
        rev: u32,
        seq: u32,
    ) -> Result<Vec<DeliveryRecord>, String> {
        let mut tx = self.pool().begin().await.map_err(|_| bad())?;
        let scope:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM projects p JOIN revisions r ON p.id=r.project_id AND p.active_rev=r.rev WHERE p.id=? AND r.rev=? AND r.draft_seq=? AND p.archived_at IS NULL)")
      .bind(id).bind(rev).bind(seq).fetch_one(&mut *tx).await.map_err(|_|bad())?;
        if !scope {
            return Err("当前工程或版本已切换，请重新打开。".into());
        }
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='delivered_bundles')").fetch_one(&mut *tx).await.map_err(|_|bad())?;
        if !exists {
            return Ok(vec![]);
        }
        let rows=sqlx::query("SELECT rev,seq,delivered_at,payload,bundle_hash FROM delivered_bundles WHERE project_id=? ORDER BY id DESC LIMIT 500").bind(id).fetch_all(&mut *tx).await.map_err(|_|bad())?;
        rows.into_iter()
            .map(|r| {
                let mut v: DeliveryRecord =
                    serde_json::from_str(r.try_get::<&str, _>(3).map_err(|_| bad())?)
                        .map_err(|_| bad())?;
                if !validate(&v)
                    || v.version != r.try_get::<u32, _>(0).map_err(|_| bad())?
                    || v.seq != r.try_get::<u32, _>(1).map_err(|_| bad())?
                    || v.delivered_at != r.try_get::<String, _>(2).map_err(|_| bad())?
                {
                    return Err(bad());
                }
                v.media_bundle_sha256 = r.try_get(4).map_err(|_| bad())?;
                Ok(v)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use studio_domain::DraftCourse;
    #[tokio::test]
    async fn scoped_completed_delivery_survives_new_version_without_granting_new_approval() {
        let root = tempfile::tempdir().unwrap();
        let store = StudioStore::open(root.path()).await.unwrap().store;
        let draft:DraftCourse=serde_json::from_value(json!({"schema_version":1,"title":"合成","audience":"测试","source_sha256":"a".repeat(64),"page_count":1,"chapters":[{"id":1,"title":"章"}],"core_items":[{"id":"k","page":1,"text":"点"}],"units":[{"id":"u","page":1,"chapter":1,"kind":"lecture","narration":"句","core_ids":["k"]}]})).unwrap();
        let id = store
            .create_project("历史", &draft.source_sha256, &draft)
            .await
            .unwrap()
            .id;
        let other = store
            .create_project("另一个工程", &draft.source_sha256, &draft)
            .await
            .unwrap()
            .id;
        assert!(store
            .project_delivery_records(&id, 1, 1)
            .await
            .unwrap()
            .is_empty());
        let mut record = DeliveryRecord {
            media_bundle_sha256: String::new(),
            delivered_at: chrono::Utc::now().to_rfc3339(),
            version: 1,
            seq: 1,
            delivery_name: "合成课程".into(),
            files: vec!["course.mp4".into(), "chapter-01.mp4".into()],
        };
        let hash = "d".repeat(64);
        store
            .record_native_delivery(&id, &hash, record.clone())
            .await
            .unwrap();
        store
            .record_native_delivery(&id, &hash, record.clone())
            .await
            .unwrap();
        assert_eq!(
            store
                .project_delivery_records(&id, 1, 1)
                .await
                .unwrap()
                .len(),
            1
        );
        record.files = vec!["../private".into()];
        assert!(store
            .record_native_delivery(&id, &hash, record)
            .await
            .is_err());
        assert!(store
            .project_delivery_records(&other, 1, 1)
            .await
            .unwrap()
            .is_empty());
        let rev = store.fork_current_revision(&id, 1, 1).await.unwrap();
        assert_eq!(rev, 2);
        // A staged candidate was copied when v1 was current; a new revision
        // appeared before the final atomic rename. The previous file must survive.
        let old = root.path().join("test-only-old");
        let tmp = root.path().join("test-only-staged");
        let target = root.path().join("test-only-new");
        std::fs::write(&old, b"unchanged").unwrap();
        std::fs::write(&tmp, b"new").unwrap();
        assert!(store
            .publish_if_current(&id, 1, 1, || std::fs::rename(&tmp, &target))
            .await
            .is_err());
        assert!(!target.exists());
        assert_eq!(std::fs::read(&old).unwrap(), b"unchanged");
        store
            .publish_if_current(&id, 2, 1, || std::fs::rename(&tmp, &target))
            .await
            .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(store.project_delivery_records(&id, 1, 1).await.is_err());
        store.pool().close().await;
        drop(store);
        let store = StudioStore::open(root.path()).await.unwrap().store;
        let rows = store.project_delivery_records(&id, 2, 1).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, 1);
        assert_eq!(rows[0].files, ["course.mp4", "chapter-01.mp4"]);
        store.pool().close().await;
    }
}
