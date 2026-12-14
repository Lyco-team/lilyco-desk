use desk_core::error::DeskError;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ClipEntry {
    pub id: i64,
    pub content: String,
    pub pinned: bool,
    pub source_os: String,
}

#[derive(Clone)]
pub struct ClipboardStore {
    conn: Arc<Mutex<Connection>>,
    max_items: usize,
}

impl ClipboardStore {
    pub fn open(path: &str, max_items: usize) -> Result<Self, DeskError> {
        let conn = if path == ":memory:" {
            Connection::open_in_memory()
        } else {
            Connection::open(path)
        }
        .map_err(|e| DeskError::Storage {
            reason: format!("sqlite open failed: {e}"),
        })?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS clipboard_history (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               content TEXT NOT NULL,
               pinned INTEGER NOT NULL DEFAULT 0,
               source_os TEXT NOT NULL
             );",
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("sqlite schema failed: {e}"),
        })?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            max_items: max_items.max(10),
        })
    }

    pub fn push(&self, content: &str, source_os: &str) -> Result<ClipEntry, DeskError> {
        let trimmed = content.trim();
        if trimmed.is_empty() || trimmed.len() > 16_384 {
            return Err(DeskError::InvalidInput {
                field: "content".to_string(),
                reason: "clipboard text must be 1..=16384 bytes".to_string(),
            });
        }

        let guard = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "clipboard mutex poisoned".to_string(),
        })?;

        guard
            .execute(
                "INSERT INTO clipboard_history (content, pinned, source_os) VALUES (?1, 0, ?2)",
                params![trimmed, source_os],
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("insert clipboard failed: {e}"),
            })?;
        let id = guard.last_insert_rowid();

        let _ = guard.execute(
            "DELETE FROM clipboard_history WHERE pinned = 0 AND id NOT IN (
                SELECT id FROM clipboard_history ORDER BY pinned DESC, id DESC LIMIT ?1
            )",
            params![self.max_items as i64],
        );

        Ok(ClipEntry {
            id,
            content: trimmed.to_string(),
            pinned: false,
            source_os: source_os.to_string(),
        })
    }

    pub fn list(&self) -> Result<Vec<ClipEntry>, DeskError> {
        let guard = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "clipboard mutex poisoned".to_string(),
        })?;

        let mut stmt = guard
            .prepare(
                "SELECT id, content, pinned, source_os FROM clipboard_history
                 ORDER BY pinned DESC, id DESC LIMIT ?1",
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("prepare list failed: {e}"),
            })?;

        let rows = stmt
            .query_map(params![self.max_items as i64], |r| {
                let pinned_int: i64 = r.get(2)?;
                Ok(ClipEntry {
                    id: r.get(0)?,
                    content: r.get(1)?,
                    pinned: pinned_int != 0,
                    source_os: r.get(3)?,
                })
            })
            .map_err(|e| DeskError::Storage {
                reason: format!("query clipboard failed: {e}"),
            })?;

        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| DeskError::Storage {
                reason: format!("row decode failed: {e}"),
            })?);
        }
        Ok(out)
    }
}
