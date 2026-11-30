use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;

/// SQLite cache for analytics results, keyed by `(repo_id, kind, head_oid)`.
pub struct AnalyticsCache {
    conn: Connection,
}

impl std::fmt::Debug for AnalyticsCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AnalyticsCache")
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS analytics (
    repo_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    head_oid TEXT NOT NULL,
    computed_at INTEGER NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (repo_id, kind)
);";

impl AnalyticsCache {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = match Self::init(Connection::open(path)?) {
            Ok(c) => c,
            Err(_) => {
                // Corrupted cache: it is only a cache, rebuild it.
                let _ = std::fs::remove_file(path);
                Self::init(Connection::open(path)?)?
            }
        };
        Ok(Self { conn })
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Ok(Self {
            conn: Self::init(Connection::open_in_memory()?)?,
        })
    }

    fn init(conn: Connection) -> Result<Connection, StoreError> {
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES ('schema', '1')",
            [],
        )?;
        // Force a read to detect corruption early.
        conn.query_row("SELECT count(*) FROM analytics", [], |r| r.get::<_, i64>(0))?;
        Ok(conn)
    }

    /// Cached payload for `(repo, kind)` regardless of HEAD: `(payload, head_oid, computed_at)`.
    pub fn get(&self, repo: u64, kind: &str) -> Result<Option<(String, String, i64)>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT payload, head_oid, computed_at FROM analytics WHERE repo_id = ?1 AND kind = ?2",
                params![repo as i64, kind],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    /// Cached payload only if it was computed for `head_oid`.
    pub fn get_fresh(&self, repo: u64, kind: &str, head_oid: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .get(repo, kind)?
            .filter(|(_, h, _)| h == head_oid)
            .map(|x| x.0))
    }

    pub fn put(&self, repo: u64, kind: &str, head_oid: &str, payload: &str) -> Result<(), StoreError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO analytics(repo_id, kind, head_oid, computed_at, payload) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(repo_id, kind) DO UPDATE SET head_oid = excluded.head_oid, computed_at = excluded.computed_at, payload = excluded.payload",
            params![repo as i64, kind, head_oid, now, payload],
        )?;
        Ok(())
    }

    pub fn forget_repo(&self, repo: u64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM analytics WHERE repo_id = ?1", params![repo as i64])?;
        Ok(())
    }
}
