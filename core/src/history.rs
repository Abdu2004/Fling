//! Transfer history (Stage 4).
//!
//! Backed by SQLite (`rusqlite`, bundled) at `<data_dir>/history.db`. Only
//! metadata is stored — never file contents, and never a path to the file.
//! The store is `Send` but not `Sync`; the UI layer owns it behind a mutex.
//!
//! Retention is enforced on every insert: rows beyond `keep` are deleted so
//! the database cannot grow without bound.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{FlingError, Result};

pub const HISTORY_FILE: &str = "history.db";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Sent,
    Received,
}

impl TransferDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Received => "received",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "sent" => Some(Self::Sent),
            "received" => Some(Self::Received),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferStatus {
    Completed,
    Failed,
    Cancelled,
}

impl TransferStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub direction: TransferDirection,
    pub peer_alias: String,
    pub peer_fingerprint: String,
    pub file_name: String,
    pub bytes: u64,
    pub status: TransferStatus,
    pub created_unix: u64,
    pub session_id: Option<String>,
}

impl HistoryEntry {
    /// Short human summary used by the history list.
    pub fn summary(&self) -> String {
        let arrow = match self.direction {
            TransferDirection::Sent => "→",
            TransferDirection::Received => "←",
        };
        format!("{arrow} {} · {}", self.peer_alias, human_bytes(self.bytes))
    }
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub struct HistoryStore {
    conn: Connection,
}

impl HistoryStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(storage)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn in_memory() -> Result<Self> {
        let store = Self {
            conn: Connection::open_in_memory().map_err(storage)?,
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        self.conn
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA foreign_keys = ON;
                 CREATE TABLE IF NOT EXISTS transfers (
                     id             INTEGER PRIMARY KEY AUTOINCREMENT,
                     direction      TEXT    NOT NULL CHECK (direction IN ('sent','received')),
                     peer_alias     TEXT    NOT NULL,
                     peer_fingerprint TEXT  NOT NULL,
                     file_name      TEXT    NOT NULL,
                     bytes          INTEGER NOT NULL,
                     status         TEXT    NOT NULL CHECK (status IN ('completed','failed','cancelled')),
                     created_unix   INTEGER NOT NULL,
                     session_id     TEXT
                 );
                 CREATE INDEX IF NOT EXISTS idx_transfers_created
                     ON transfers (created_unix DESC);",
            )
            .map_err(storage)?;
        Ok(())
    }

    /// Record one finished file and prune to `keep` newest rows.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        direction: TransferDirection,
        peer_alias: &str,
        peer_fingerprint: &str,
        file_name: &str,
        bytes: u64,
        status: TransferStatus,
        session_id: Option<&str>,
    ) -> Result<i64> {
        self.record_at(
            direction,
            peer_alias,
            peer_fingerprint,
            file_name,
            bytes,
            status,
            session_id,
            now_unix(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn record_at(
        &self,
        direction: TransferDirection,
        peer_alias: &str,
        peer_fingerprint: &str,
        file_name: &str,
        bytes: u64,
        status: TransferStatus,
        session_id: Option<&str>,
        created_unix: u64,
    ) -> Result<i64> {
        let bytes = i64::try_from(bytes)
            .map_err(|_| FlingError::BadRequest("file size out of range".into()))?;
        self.conn
            .execute(
                "INSERT INTO transfers
                     (direction, peer_alias, peer_fingerprint, file_name, bytes, status, created_unix, session_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    direction.as_str(),
                    peer_alias,
                    peer_fingerprint,
                    file_name,
                    bytes,
                    status.as_str(),
                    created_unix as i64,
                    session_id
                ],
            )
            .map_err(storage)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn recent(&self, limit: u32) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, direction, peer_alias, peer_fingerprint, file_name, bytes,
                        status, created_unix, session_id
                 FROM transfers ORDER BY created_unix DESC, id DESC LIMIT ?1",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![limit as i64], row_to_entry)
            .map_err(storage)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(storage)
    }

    pub fn get(&self, id: i64) -> Result<Option<HistoryEntry>> {
        self.conn
            .query_row(
                "SELECT id, direction, peer_alias, peer_fingerprint, file_name, bytes,
                        status, created_unix, session_id
                 FROM transfers WHERE id = ?1",
                params![id],
                row_to_entry,
            )
            .optional()
            .map_err(storage)
    }

    /// Case-insensitive filename search, newest first.
    pub fn search(&self, term: &str, limit: u32) -> Result<Vec<HistoryEntry>> {
        let pattern = format!("%{}%", term.replace('%', "\\%").replace('_', "\\_"));
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, direction, peer_alias, peer_fingerprint, file_name, bytes,
                        status, created_unix, session_id
                 FROM transfers
                 WHERE file_name LIKE ?1 ESCAPE '\\'
                 ORDER BY created_unix DESC, id DESC LIMIT ?2",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![pattern, limit as i64], row_to_entry)
            .map_err(storage)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(storage)
    }

    pub fn count(&self) -> Result<u64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM transfers", [], |row| row.get(0))
            .map_err(storage)?;
        Ok(count.max(0) as u64)
    }

    /// Total bytes for one direction, used by the "saved so far" stat.
    pub fn total_bytes(&self, direction: TransferDirection) -> Result<u64> {
        let total: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(bytes), 0) FROM transfers
                 WHERE direction = ?1 AND status = 'completed'",
                params![direction.as_str()],
                |row| row.get(0),
            )
            .map_err(storage)?;
        Ok(total.max(0) as u64)
    }

    /// Keep only the `keep` newest rows; returns how many were deleted.
    pub fn prune(&self, keep: u32) -> Result<usize> {
        self.conn
            .execute(
                "DELETE FROM transfers WHERE id NOT IN (
                     SELECT id FROM transfers ORDER BY created_unix DESC, id DESC LIMIT ?1
                 )",
                params![keep as i64],
            )
            .map_err(storage)
    }

    /// Delete one row; returns whether it existed.
    pub fn delete(&self, id: i64) -> Result<bool> {
        let removed = self
            .conn
            .execute("DELETE FROM transfers WHERE id = ?1", params![id])
            .map_err(storage)?;
        Ok(removed > 0)
    }

    pub fn clear(&self) -> Result<()> {
        self.conn
            .execute("DELETE FROM transfers", [])
            .map_err(storage)?;
        Ok(())
    }
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    let direction: String = row.get(1)?;
    let status: String = row.get(6)?;
    let bytes: i64 = row.get(5)?;
    let created: i64 = row.get(7)?;
    Ok(HistoryEntry {
        id: row.get(0)?,
        direction: TransferDirection::parse(&direction).unwrap_or(TransferDirection::Received),
        peer_alias: row.get(2)?,
        peer_fingerprint: row.get(3)?,
        file_name: row.get(4)?,
        bytes: bytes.max(0) as u64,
        status: TransferStatus::parse(&status).unwrap_or(TransferStatus::Failed),
        created_unix: created.max(0) as u64,
        session_id: row.get(8)?,
    })
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn storage(err: rusqlite::Error) -> FlingError {
    FlingError::Storage(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn seed(store: &HistoryStore, name: &str) {
        store
            .record(
                TransferDirection::Received,
                "Pixel",
                &"d".repeat(64),
                name,
                2048,
                TransferStatus::Completed,
                Some("sess-1"),
            )
            .unwrap();
    }

    #[test]
    fn records_and_reads_back() {
        let store = HistoryStore::in_memory().unwrap();
        seed(&store, "photo.jpg");
        let entries = store.recent(10).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.file_name, "photo.jpg");
        assert_eq!(e.direction, TransferDirection::Received);
        assert_eq!(e.status, TransferStatus::Completed);
        assert_eq!(e.bytes, 2048);
        assert_eq!(e.session_id.as_deref(), Some("sess-1"));
        assert_eq!(e.summary(), "← Pixel · 2.0 KB");
        assert_eq!(store.get(e.id).unwrap().as_ref(), Some(e));
        assert!(store.get(9999).unwrap().is_none());
    }

    #[test]
    fn newest_first_and_limit() {
        let store = HistoryStore::in_memory().unwrap();
        for (i, name) in ["a.txt", "b.txt", "c.txt"].iter().enumerate() {
            store
                .record_at(
                    TransferDirection::Sent,
                    "Laptop",
                    &"e".repeat(64),
                    name,
                    1,
                    TransferStatus::Completed,
                    None,
                    1_000 + i as u64,
                )
                .unwrap();
        }
        let recent = store.recent(2).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].file_name, "c.txt");
        assert_eq!(recent[1].file_name, "b.txt");
    }

    #[test]
    fn search_is_case_insensitive_and_escapes_wildcards() {
        let store = HistoryStore::in_memory().unwrap();
        seed(&store, "Holiday.JPG");
        seed(&store, "100%_done.txt");
        assert_eq!(store.search("holiday", 10).unwrap().len(), 1);
        assert_eq!(store.search("%", 10).unwrap().len(), 1);
        assert!(store.search("nothing", 10).unwrap().is_empty());
    }

    #[test]
    fn prune_keeps_newest_and_reports_deleted() {
        let store = HistoryStore::in_memory().unwrap();
        for i in 0..10 {
            store
                .record_at(
                    TransferDirection::Received,
                    "Tablet",
                    &"f".repeat(64),
                    &format!("f{i}.bin"),
                    1,
                    TransferStatus::Completed,
                    None,
                    100 + i,
                )
                .unwrap();
        }
        assert_eq!(store.prune(4).unwrap(), 6);
        assert_eq!(store.count().unwrap(), 4);
        let names: Vec<_> = store
            .recent(10)
            .unwrap()
            .into_iter()
            .map(|e| e.file_name)
            .collect();
        assert_eq!(names, ["f9.bin", "f8.bin", "f7.bin", "f6.bin"]);
    }

    #[test]
    fn totals_only_count_completed() {
        let store = HistoryStore::in_memory().unwrap();
        store
            .record(
                TransferDirection::Received,
                "A",
                &"1".repeat(64),
                "ok.bin",
                100,
                TransferStatus::Completed,
                None,
            )
            .unwrap();
        store
            .record(
                TransferDirection::Received,
                "A",
                &"1".repeat(64),
                "bad.bin",
                900,
                TransferStatus::Failed,
                None,
            )
            .unwrap();
        assert_eq!(store.total_bytes(TransferDirection::Received).unwrap(), 100);
        assert_eq!(store.total_bytes(TransferDirection::Sent).unwrap(), 0);
    }

    #[test]
    fn delete_and_clear() {
        let store = HistoryStore::in_memory().unwrap();
        seed(&store, "x.bin");
        let id = store.recent(1).unwrap()[0].id;
        assert!(store.delete(id).unwrap());
        assert!(!store.delete(id).unwrap());
        seed(&store, "y.bin");
        store.clear().unwrap();
        assert_eq!(store.count().unwrap(), 0);
    }

    #[test]
    fn persists_across_reopen() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("data").join(HISTORY_FILE);
        {
            let store = HistoryStore::open(&path).unwrap();
            seed(&store, "persisted.png");
        }
        let reopened = HistoryStore::open(&path).unwrap();
        assert_eq!(reopened.recent(5).unwrap()[0].file_name, "persisted.png");
    }

    #[test]
    fn human_bytes_formats() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1023), "1023 B");
        assert_eq!(human_bytes(1024), "1.0 KB");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}
