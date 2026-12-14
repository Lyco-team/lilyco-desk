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
        if trimmed.is_empty() || trimmed.len() > 32_768 {
            return Err(DeskError::InvalidInput {
                field: "content".to_string(),
                reason: "clipboard text must be 1..=32768 bytes".to_string(),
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

    pub fn toggle_pin(&self, id: i64) -> Result<bool, DeskError> {
        let guard = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "clipboard mutex poisoned".to_string(),
        })?;
        let updated = guard
            .execute(
                "UPDATE clipboard_history SET pinned = CASE WHEN pinned = 0 THEN 1 ELSE 0 END WHERE id = ?1",
                params![id],
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("toggle pin failed: {e}"),
            })?;
        Ok(updated > 0)
    }

    pub fn delete(&self, id: i64) -> Result<bool, DeskError> {
        let guard = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "clipboard mutex poisoned".to_string(),
        })?;
        let deleted = guard
            .execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])
            .map_err(|e| DeskError::Storage {
                reason: format!("delete clip failed: {e}"),
            })?;
        Ok(deleted > 0)
    }

    pub fn list(&self, query: Option<&str>) -> Result<Vec<ClipEntry>, DeskError> {
        let guard = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "clipboard mutex poisoned".to_string(),
        })?;

        let filter = query.unwrap_or("").trim().to_lowercase();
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
            let entry = item.map_err(|e| DeskError::Storage {
                reason: format!("row decode failed: {e}"),
            })?;
            if filter.is_empty() || entry.content.to_lowercase().contains(&filter) {
                out.push(entry);
            }
        }
        Ok(out)
    }
}

/// Read real OS system clipboard via `arboard` on Windows/Linux (safe fallback on Android).
pub fn read_os_clipboard() -> Result<String, DeskError> {
    #[cfg(not(target_os = "android"))]
    {
        let mut cb = arboard::Clipboard::new().map_err(|e| DeskError::SidecarUnavailable {
            tool: "arboard".to_string(),
            hint: format!("OS clipboard unavailable in this session: {e}"),
        })?;
        cb.get_text().map_err(|e| DeskError::SidecarUnavailable {
            tool: "arboard".to_string(),
            hint: format!("Clipboard empty or non-text: {e}"),
        })
    }
    #[cfg(target_os = "android")]
    {
        Err(DeskError::SidecarUnavailable {
            tool: "arboard".to_string(),
            hint: "Use Tauri Android clipboard plugin on mobile".to_string(),
        })
    }
}

/// Write text directly to OS system clipboard via `arboard` on Windows/Linux.
pub fn write_os_clipboard(text: &str) -> Result<(), DeskError> {
    #[cfg(not(target_os = "android"))]
    {
        let mut cb = arboard::Clipboard::new().map_err(|e| DeskError::SidecarUnavailable {
            tool: "arboard".to_string(),
            hint: format!("OS clipboard unavailable: {e}"),
        })?;
        cb.set_text(text.to_string())
            .map_err(|e| DeskError::SidecarUnavailable {
                tool: "arboard".to_string(),
                hint: format!("Write OS clipboard failed: {e}"),
            })
    }
    #[cfg(target_os = "android")]
    {
        let _ = text;
        Err(DeskError::SidecarUnavailable {
            tool: "arboard".to_string(),
            hint: "Use Tauri Android clipboard plugin on mobile".to_string(),
        })
    }
}
