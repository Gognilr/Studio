//! A backup must be self-contained even when another Studio process holds the WAL open.
use crate::StoreError;
use chrono::Utc;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::fs::{self, File};
use std::path::Path;
use uuid::Uuid;

pub(super) async fn backup_library(db: &SqlitePool, data_root: &Path) -> Result<(), StoreError> {
    let dir = data_root.join("backups");
    fs::create_dir_all(&dir)?;
    let name = format!(
        "library_{}_{}",
        Utc::now().format("%Y%m%dT%H%M%SZ"),
        Uuid::new_v4().simple()
    );
    let pending = dir.join(format!(".{name}.tmp"));
    let result = async {
        // SQLite, not a file copy/checkpoint, selects one consistent committed snapshot.
        sqlx::query("VACUUM main INTO ?1")
            .bind(pending.to_str().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "backup path is not UTF-8")
            })?)
            .execute(db)
            .await?;
        File::options().write(true).open(&pending)?.sync_all()?;
        let opts = SqliteConnectOptions::new()
            .filename(&pending)
            .read_only(true);
        let mut restored = SqliteConnection::connect_with(&opts).await?;
        let checks = sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_all(&mut restored)
            .await?;
        restored.close().await?;
        if checks != ["ok"] {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "SQLite backup failed integrity_check",
            )
            .into());
        }
        fs::rename(&pending, dir.join(format!("{name}.sqlite.bak")))?;
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(&pending);
    }
    result
}
