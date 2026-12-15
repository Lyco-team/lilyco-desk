use base64::Engine;
use desk_core::error::DeskError;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::process::Command;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BrainMemory {
    pub id: i64,
    pub kind: String, // "episodic" | "ocr" | "kuake" | "schedule"
    pub title: String,
    pub content: String,
    pub tags: String,
    pub source_tool: String,
    pub recall_count: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BrainSchedule {
    pub id: i64,
    pub time_slot: String,
    pub title: String,
    pub done: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EcosystemTool {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub available: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BrainToolStep {
    pub tool: String,
    pub action: String,
    pub ok: bool,
    pub output_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BrainStatus {
    pub minicpm_endpoint: String,
    pub minicpm_model: String,
    pub minicpm_online: bool,
    pub colibri_online: bool,
    pub active_engine: String,
    pub turso_synced: bool,
    pub memory_count: i64,
    pub tools: Vec<EcosystemTool>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BrainChatRequest {
    pub prompt: String,
    pub minicpm_endpoint: Option<String>,
    pub minicpm_model: Option<String>,
    pub human_tools: Option<Vec<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BrainChatResponse {
    pub reply: String,
    pub used_minicpm: bool,
    pub steps: Vec<BrainToolStep>,
    pub recalled_memories: Vec<BrainMemory>,
    pub saved_memory_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateScheduleRequest {
    pub time_slot: String,
    pub title: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveSecretsRequest {
    pub kuake_cookie: Option<String>,
    pub turso_url: Option<String>,
    pub turso_token: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretsStatus {
    pub kuake_cookie_set: bool,
    pub turso_configured: bool,
    pub gguf_downloaded: bool,
    pub gguf_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AmbientContext {
    pub local_time: String,
    pub hour: u32,
    pub is_late_night: bool,
    pub active_app: String,
    pub inferred_activity: String,
    pub keystrokes: u64,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AmbientCheckRequest {
    pub operator_id: Option<String>,
    pub operator_name: Option<String>,
    pub trigger: Option<String>, // "timer" | "typing_burst" | "click" | "manual"
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AmbientCheckResponse {
    pub context: AmbientContext,
    pub voice_key: String,
    pub voice_line: String,
    pub bubble_text: String,
    pub used_minicpm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarketToolSpec {
    pub name: String,
    pub provider: String,
    pub kind: String, // "builtin" | "http" | "cli"
    pub description: String,
    pub endpoint_or_cmd: String,
    pub installed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RegisterToolRequest {
    pub name: String,
    pub provider: Option<String>,
    pub kind: String, // "http" | "cli"
    pub description: String,
    pub endpoint_or_cmd: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct InstallMarketToolRequest {
    pub name: String,
}

#[derive(Clone)]
pub struct BrainStore {
    conn: Arc<Mutex<Connection>>,
}

impl BrainStore {
    pub fn open(db_path: &str) -> Result<Self, DeskError> {
        let conn = Connection::open(db_path).map_err(|e| DeskError::Storage {
            reason: format!("open brain sqlite: {e}"),
        })?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS brain_memories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                tags TEXT NOT NULL DEFAULT '',
                source_tool TEXT NOT NULL DEFAULT 'brain',
                recall_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS brain_memories_fts USING fts5(
                title, content, tags, content='brain_memories', content_rowid='id'
            );
            CREATE TRIGGER IF NOT EXISTS brain_memories_ai AFTER INSERT ON brain_memories BEGIN
                INSERT INTO brain_memories_fts(rowid, title, content, tags)
                VALUES (new.id, new.title, new.content, new.tags);
            END;
            CREATE TRIGGER IF NOT EXISTS brain_memories_ad AFTER DELETE ON brain_memories BEGIN
                INSERT INTO brain_memories_fts(brain_memories_fts, rowid, title, content, tags)
                VALUES('delete', old.id, old.title, old.content, old.tags);
            END;
            CREATE TABLE IF NOT EXISTS brain_schedules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                time_slot TEXT NOT NULL,
                title TEXT NOT NULL,
                done INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
            );
            CREATE TABLE IF NOT EXISTS brain_secrets (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS brain_tools (
                name TEXT PRIMARY KEY,
                provider TEXT NOT NULL,
                kind TEXT NOT NULL,
                description TEXT NOT NULL,
                endpoint_or_cmd TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS brain_profile (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("init brain schema: {e}"),
        })?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn add_memory(
        &self,
        kind: &str,
        title: &str,
        content: &str,
        tags: &str,
        source_tool: &str,
    ) -> Result<BrainMemory, DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        conn.execute(
            "INSERT INTO brain_memories (kind, title, content, tags, source_tool) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kind, title, content, tags, source_tool],
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("insert memory: {e}"),
        })?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT id, kind, title, content, tags, source_tool, recall_count, created_at FROM brain_memories WHERE id = ?1",
            params![id],
            |r| {
                Ok(BrainMemory {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    title: r.get(2)?,
                    content: r.get(3)?,
                    tags: r.get(4)?,
                    source_tool: r.get(5)?,
                    recall_count: r.get(6)?,
                    created_at: r.get(7)?,
                })
            },
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("fetch inserted memory: {e}"),
        })
    }

    pub fn recall(&self, query: Option<&str>, limit: usize) -> Result<Vec<BrainMemory>, DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        let limit_i64 = limit.min(100) as i64;
        let q = query.map(str::trim).unwrap_or("");
        let mut results = Vec::new();

        if q.is_empty() {
            let mut stmt = conn
                .prepare(
                    "SELECT id, kind, title, content, tags, source_tool, recall_count, created_at
                     FROM brain_memories ORDER BY id DESC LIMIT ?1",
                )
                .map_err(|e| DeskError::Storage {
                    reason: format!("prepare list memories: {e}"),
                })?;
            let rows = stmt
                .query_map(params![limit_i64], |r| {
                    Ok(BrainMemory {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        title: r.get(2)?,
                        content: r.get(3)?,
                        tags: r.get(4)?,
                        source_tool: r.get(5)?,
                        recall_count: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })
                .map_err(|e| DeskError::Storage {
                    reason: format!("query list memories: {e}"),
                })?;
            for r in rows.flatten() {
                results.push(r);
            }
        } else {
            let pattern = format!("%{q}%");
            let mut stmt = conn
                .prepare(
                    "SELECT id, kind, title, content, tags, source_tool, recall_count, created_at
                     FROM brain_memories
                     WHERE title LIKE ?1 OR content LIKE ?1 OR tags LIKE ?1
                     ORDER BY recall_count DESC, id DESC LIMIT ?2",
                )
                .map_err(|e| DeskError::Storage {
                    reason: format!("prepare search memories: {e}"),
                })?;
            let rows = stmt
                .query_map(params![pattern, limit_i64], |r| {
                    Ok(BrainMemory {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        title: r.get(2)?,
                        content: r.get(3)?,
                        tags: r.get(4)?,
                        source_tool: r.get(5)?,
                        recall_count: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })
                .map_err(|e| DeskError::Storage {
                    reason: format!("query search memories: {e}"),
                })?;
            for r in rows.flatten() {
                let _ = conn.execute(
                    "UPDATE brain_memories SET recall_count = recall_count + 1 WHERE id = ?1",
                    params![r.id],
                );
                results.push(r);
            }
        }
        Ok(results)
    }

    pub fn memory_count(&self) -> i64 {
        let Ok(conn) = self.conn.lock() else {
            return 0;
        };
        conn.query_row("SELECT COUNT(*) FROM brain_memories", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn list_schedules(&self) -> Result<Vec<BrainSchedule>, DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        let mut stmt = conn
            .prepare(
                "SELECT id, time_slot, title, done, created_at FROM brain_schedules ORDER BY done ASC, id DESC LIMIT 40",
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("prepare schedules: {e}"),
            })?;
        let rows = stmt
            .query_map([], |r| {
                let done_i: i64 = r.get(3)?;
                Ok(BrainSchedule {
                    id: r.get(0)?,
                    time_slot: r.get(1)?,
                    title: r.get(2)?,
                    done: done_i != 0,
                    created_at: r.get(4)?,
                })
            })
            .map_err(|e| DeskError::Storage {
                reason: format!("query schedules: {e}"),
            })?;
        Ok(rows.flatten().collect())
    }

    pub fn add_schedule(&self, time_slot: &str, title: &str) -> Result<BrainSchedule, DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        conn.execute(
            "INSERT INTO brain_schedules (time_slot, title) VALUES (?1, ?2)",
            params![time_slot.trim(), title.trim()],
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("insert schedule: {e}"),
        })?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT id, time_slot, title, done, created_at FROM brain_schedules WHERE id = ?1",
            params![id],
            |r| {
                let done_i: i64 = r.get(3)?;
                Ok(BrainSchedule {
                    id: r.get(0)?,
                    time_slot: r.get(1)?,
                    title: r.get(2)?,
                    done: done_i != 0,
                    created_at: r.get(4)?,
                })
            },
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("fetch schedule: {e}"),
        })
    }

    pub fn toggle_schedule(&self, id: i64) -> Result<bool, DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        let changed = conn
            .execute(
                "UPDATE brain_schedules SET done = CASE WHEN done = 0 THEN 1 ELSE 0 END WHERE id = ?1",
                params![id],
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("toggle schedule: {e}"),
            })?;
        Ok(changed > 0)
    }

    pub fn set_secret(&self, key: &str, value: &str) -> Result<(), DeskError> {
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        let trimmed = value.trim();
        if trimmed.is_empty() {
            conn.execute("DELETE FROM brain_secrets WHERE key = ?1", params![key])
                .map_err(|e| DeskError::Storage {
                    reason: format!("delete secret: {e}"),
                })?;
        } else {
            conn.execute(
                "INSERT INTO brain_secrets (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, trimmed],
            )
            .map_err(|e| DeskError::Storage {
                reason: format!("save secret: {e}"),
            })?;
        }
        Ok(())
    }

    pub fn get_secret(&self, key: &str) -> Option<String> {
        if let Ok(env_val) = std::env::var(key) {
            if !env_val.trim().is_empty() {
                return Some(env_val);
            }
        }
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT value FROM brain_secrets WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .filter(|s| !s.trim().is_empty())
    }

    pub fn list_installed_tools(&self) -> Vec<MarketToolSpec> {
        let mut out = core_builtin_tools();
        // Hot-load default-enabled tools from declarative config/providers/*.toml
        for spec in crate::provider::provider_tools_as_market_specs() {
            if spec.installed && !out.iter().any(|x| x.name == spec.name) {
                out.push(spec);
            }
        }
        let Ok(conn) = self.conn.lock() else {
            return out;
        };
        if let Ok(mut stmt) = conn.prepare(
            "SELECT name, provider, kind, description, endpoint_or_cmd FROM brain_tools ORDER BY name ASC",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok(MarketToolSpec {
                    name: r.get(0)?,
                    provider: r.get(1)?,
                    kind: r.get(2)?,
                    description: r.get(3)?,
                    endpoint_or_cmd: r.get(4)?,
                    installed: true,
                })
            }) {
                for spec in rows.flatten() {
                    if !out.iter().any(|x| x.name == spec.name) {
                        out.push(spec);
                    }
                }
            }
        }
        out
    }

    pub fn upsert_tool(&self, spec: &MarketToolSpec) -> Result<(), DeskError> {
        let valid_name = !spec.name.is_empty()
            && spec.name.len() <= 40
            && spec
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid_name {
            return Err(DeskError::InvalidInput {
                field: "name".to_string(),
                reason: "工具名仅允许字母、数字、下划线和连字符".to_string(),
            });
        }
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        conn.execute(
            "INSERT INTO brain_tools (name, provider, kind, description, endpoint_or_cmd)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(name) DO UPDATE SET
               provider = excluded.provider,
               kind = excluded.kind,
               description = excluded.description,
               endpoint_or_cmd = excluded.endpoint_or_cmd",
            params![
                spec.name,
                spec.provider,
                spec.kind,
                spec.description,
                spec.endpoint_or_cmd
            ],
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("upsert tool: {e}"),
        })?;
        Ok(())
    }

    pub fn set_profile(&self, key: &str, value: &str) -> Result<(), DeskError> {
        let k = key.trim();
        let v = value.trim();
        if k.is_empty() || v.is_empty() {
            return Err(DeskError::InvalidInput {
                field: "profile".to_string(),
                reason: "请提供 key=value 格式的用户信息".to_string(),
            });
        }
        let conn = self.conn.lock().map_err(|_| DeskError::Storage {
            reason: "brain db lock poisoned".to_string(),
        })?;
        conn.execute(
            "INSERT INTO brain_profile (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![k, v],
        )
        .map_err(|e| DeskError::Storage {
            reason: format!("upsert profile: {e}"),
        })?;
        Ok(())
    }

    pub fn list_profile(&self) -> Vec<(String, String)> {
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM brain_profile ORDER BY key ASC")
        {
            if let Ok(rows) =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            {
                for pair in rows.flatten() {
                    out.push(pair);
                }
            }
        }
        out
    }
}

fn core_builtin_tools() -> Vec<MarketToolSpec> {
    vec![
        MarketToolSpec {
            name: "ltime".to_string(),
            provider: "lilyco-core".to_string(),
            kind: "builtin".to_string(),
            description: "查询当前本地日期与时间".to_string(),
            endpoint_or_cmd: "ltime".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "kuake_list".to_string(),
            provider: "kuake-studio".to_string(),
            kind: "builtin".to_string(),
            description: "列出夸克网盘目录文件，参数为路径（如 /）".to_string(),
            endpoint_or_cmd: "kuake list".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "kuake_ocr".to_string(),
            provider: "lilyco-ocr".to_string(),
            kind: "builtin".to_string(),
            description: "下载夸克网盘图片并用 OCR 提取文字，参数为远程路径".to_string(),
            endpoint_or_cmd: "kuake+ocr".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "clipboard_read".to_string(),
            provider: "lilyco-desk".to_string(),
            kind: "builtin".to_string(),
            description: "读取当前系统剪贴板内容".to_string(),
            endpoint_or_cmd: "arboard".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "schedule_add".to_string(),
            provider: "lilyco-brain".to_string(),
            kind: "builtin".to_string(),
            description: "添加日程提醒，参数为日程内容".to_string(),
            endpoint_or_cmd: "brain_schedules".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "schedule_list".to_string(),
            provider: "lilyco-brain".to_string(),
            kind: "builtin".to_string(),
            description: "查看已有日程列表".to_string(),
            endpoint_or_cmd: "brain_schedules".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "memory_recall".to_string(),
            provider: "lilyco-brain".to_string(),
            kind: "builtin".to_string(),
            description: "检索历史仿人脑记忆，参数为关键词".to_string(),
            endpoint_or_cmd: "brain_memories_fts".to_string(),
            installed: true,
        },
        MarketToolSpec {
            name: "profile_save".to_string(),
            provider: "lilyco-brain".to_string(),
            kind: "builtin".to_string(),
            description: "永久记住用户的长期信息（如常住地/昵称/偏好），参数格式：key=value（如 location=安徽合肥肥东县）".to_string(),
            endpoint_or_cmd: "brain_profile".to_string(),
            installed: true,
        },
    ]
}

/// Dynamic Lilyco Agent Tool Market catalog — 100% driven by `config/providers/*.toml`
/// + runtime SQLite `brain_tools` (zero hardcoded third-party apps in Rust).
pub fn market_catalog(store: &BrainStore) -> Vec<MarketToolSpec> {
    let installed = store.list_installed_tools();
    let mut catalog = crate::provider::provider_tools_as_market_specs();
    for item in &mut catalog {
        item.installed = installed.iter().any(|x| x.name == item.name);
    }
    for inst in installed {
        if !catalog.iter().any(|x| x.name == inst.name) {
            catalog.push(inst);
        }
    }
    catalog
}

pub fn install_market_tool(store: &BrainStore, name: &str) -> Result<MarketToolSpec, DeskError> {
    let clean = name.trim();
    let Some(mut spec) = market_catalog(store).into_iter().find(|t| t.name == clean) else {
        return Err(DeskError::InvalidInput {
            field: "name".to_string(),
            reason: format!("市场中未找到工具 `{clean}`"),
        });
    };
    spec.installed = true;
    store.upsert_tool(&spec)?;
    Ok(spec)
}

pub fn default_gguf_path() -> std::path::PathBuf {
    std::path::PathBuf::from("local_models/MiniCPM4-0.5B-Q4_K_M.gguf")
}

/// Download official OpenBMB MiniCPM4-0.5B QAT-Int4 GGUF (~253 MB) from HF-Mirror / HuggingFace
/// into gitignored `local_models/`.
pub async fn download_minicpm_gguf() -> Result<std::path::PathBuf, DeskError> {
    let dest = default_gguf_path();
    if dest.is_file() {
        return Ok(dest);
    }
    let urls = [
        "https://hf-mirror.com/openbmb/MiniCPM4-0.5B-QAT-Int4-GGUF/resolve/main/MiniCPM4-0.5B-QAT-Int4_gptq_aware_q4_0.gguf",
        "https://huggingface.co/openbmb/MiniCPM4-0.5B-QAT-Int4-GGUF/resolve/main/MiniCPM4-0.5B-QAT-Int4_gptq_aware_q4_0.gguf",
    ];
    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-MiniCPM/1.0")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: "hf-mirror.com".to_string(),
            reason: format!("http client: {e}"),
        })?;
    for url in urls {
        if let Ok(resp) = client.get(url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() > 10_000_000 {
                        if let Some(parent) = dest.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| DeskError::Storage {
                                reason: format!("create local_models: {e}"),
                            })?;
                        }
                        std::fs::write(&dest, bytes).map_err(|e| DeskError::Storage {
                            reason: format!("write gguf: {e}"),
                        })?;
                        return Ok(dest);
                    }
                }
            }
        }
    }
    Err(DeskError::NetworkProbe {
        host: "hf-mirror.com".to_string(),
        reason:
            "下载 MiniCPM4-0.5B-Q4_K_M.gguf 失败，可手动放入 local_models/MiniCPM4-0.5B-Q4_K_M.gguf"
                .to_string(),
    })
}

pub(crate) fn find_binary(name: &str) -> Option<String> {
    let names: Vec<String> = if cfg!(target_os = "windows") && !name.ends_with(".exe") {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if let Some(home_dir) = home {
        for n in &names {
            let local = Path::new(&home_dir).join(".local").join("bin").join(n);
            if local.is_file() {
                return Some(local.to_string_lossy().to_string());
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for n in &names {
                let cand = dir.join(n);
                if cand.is_file() {
                    return Some(cand.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

/// Cross-platform launcher for Quark Cloud Drive login (prefers ego-browser, falls back to system browser).
pub fn open_kuake_login_browser() -> Result<String, DeskError> {
    let url = "https://pan.quark.cn/";
    for browser in ["ego-browser", "ego-lite"] {
        if let Some(bin) = find_binary(browser) {
            if std::process::Command::new(&bin).arg(url).spawn().is_ok() {
                return Ok(format!("已通过 {browser} 打开夸克网盘登录页"));
            }
        }
    }
    #[cfg(target_os = "linux")]
    let opened = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .is_ok();
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("open").arg(url).spawn().is_ok();
    #[cfg(target_os = "windows")]
    let opened = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn()
        .is_ok();
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let opened = false;

    if opened {
        Ok("已调用系统浏览器打开夸克网盘登录页，登录后可复制 Cookie 粘贴至凭证框".to_string())
    } else {
        Err(DeskError::SidecarUnavailable {
            tool: "browser".to_string(),
            hint: format!("请手动在浏览器访问 {url}"),
        })
    }
}

async fn detect_active_window_name() -> String {
    #[cfg(target_os = "linux")]
    {
        for (bin, args) in [
            ("kdotool", vec!["getactivewindow", "getwindowname"]),
            ("xdotool", vec!["getactivewindow", "getwindowname"]),
        ] {
            if let Some(path) = find_binary(bin) {
                if let Ok(out) = Command::new(path).args(&args).output().await {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return s.chars().take(60).collect();
                    }
                }
            }
        }
        "Desktop Workspace".to_string()
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("osascript")
            .args([
                "-e",
                "tell application \"System Events\" to get name of first application process whose frontmost is true",
            ])
            .output()
            .await
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
        "macOS Desktop".to_string()
    }
    #[cfg(target_os = "windows")]
    {
        "Windows Desktop".to_string()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        "Mobile Workspace".to_string()
    }
}

pub async fn detect_ambient_context(keystrokes: u64) -> AmbientContext {
    // Use local clock (compatible with ltime / system TZ)
    let (local_time, hour) = match Command::new("date").arg("+%H:%M").output().await {
        Ok(out) => {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let h = s
                .split(':')
                .next()
                .and_then(|x| x.parse::<u32>().ok())
                .unwrap_or(12);
            (if s.is_empty() { "12:00".to_string() } else { s }, h)
        }
        Err(_) => ("12:00".to_string(), 12),
    };
    let is_late_night = !(6..23).contains(&hour);
    let active_app = detect_active_window_name().await;
    let low = active_app.to_lowercase();
    let inferred_activity = if is_late_night {
        "深夜仍在电脑前工作"
    } else if low.contains("code")
        || low.contains("zed")
        || low.contains("vim")
        || low.contains("terminal")
        || low.contains("konsole")
        || low.contains("cursor")
        || keystrokes > 80
    {
        "正在专注写代码 / 高频打字"
    } else if low.contains("chrome") || low.contains("firefox") || low.contains("ego") {
        "正在浏览资料与网页"
    } else {
        "桌面日常办公中"
    }
    .to_string();

    AmbientContext {
        local_time,
        hour,
        is_late_night,
        active_app,
        inferred_activity,
        keystrokes,
    }
}

fn voice_line_for_key(voice_key: &str, op_name: &str) -> String {
    match voice_key {
        "rest_late_night" => format!(
            "博士，已经很晚啦。工作虽然重要，但身体才是罗德岛最宝贵的财富，{op_name}陪您早点休息吧。"
        ),
        "coding_encourage" => format!(
            "博士专注敲代码的样子真可靠呢！{op_name}会一直在桌角陪着您的，加油！"
        ),
        "break_reminder" => {
            "博士已经连续输入很久啦，稍微站起来活动一下肩膀、喝口温水吧？".to_string()
        }
        "tap_interact" => format!(
            "嗯？博士有什么吩咐吗？{op_name}随时待命哦！"
        ),
        _ => format!("欢迎回来，博士！今天也要和{op_name}一起加油呢。"),
    }
}

/// Event-driven companion check: MiniCPM chooses both the Arknights voice line category
/// and a personalized speech bubble based on local time, active window, and typing activity.
pub async fn run_ambient_companion(
    keystrokes: u64,
    req: &AmbientCheckRequest,
) -> AmbientCheckResponse {
    let ctx = detect_ambient_context(keystrokes).await;
    let op_name = req
        .operator_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("阿米娅");
    let trigger = req.trigger.as_deref().unwrap_or("timer");

    let default_voice_key = if trigger == "click" {
        "tap_interact"
    } else if ctx.is_late_night {
        "rest_late_night"
    } else if ctx.keystrokes >= 300 && trigger == "typing_burst" {
        "break_reminder"
    } else if ctx.inferred_activity.contains("写代码") {
        "coding_encourage"
    } else {
        "greeting"
    };

    let endpoint = std::env::var("MINICPM_API_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:4897/v1/chat/completions".to_string());
    let model =
        std::env::var("MINICPM_MODEL").unwrap_or_else(|_| "MiniCPM4-0.5B-Q4_K_M".to_string());

    let prompt = format!(
        "当前时间 {}，活跃应用「{}」，推测状态「{}」，今日敲键 {} 次，触发来源 {}。\
        请你扮演明日方舟干员「{}」，从 [rest_late_night, coding_encourage, break_reminder, tap_interact, greeting] 中选一个最贴合此刻的标签，并用一句话关心博士。\
        严格按格式输出：标签|台词（不超过40字）",
        ctx.local_time, ctx.active_app, ctx.inferred_activity, ctx.keystrokes, trigger, op_name
    );

    if let Some(raw) = call_minicpm(&endpoint, &model, &prompt, "桌面伴侣主动关怀事件").await
    {
        let mut parts = raw.splitn(2, '|');
        let first = parts.next().unwrap_or("").trim();
        let second = parts.next().map(str::trim).unwrap_or("");
        let valid_keys = [
            "rest_late_night",
            "coding_encourage",
            "break_reminder",
            "tap_interact",
            "greeting",
        ];
        let (chosen_key, bubble) = if valid_keys.contains(&first) && !second.is_empty() {
            (first.to_string(), second.to_string())
        } else {
            (default_voice_key.to_string(), raw)
        };
        let voice_line = voice_line_for_key(&chosen_key, op_name);
        return AmbientCheckResponse {
            context: ctx,
            voice_key: chosen_key,
            voice_line,
            bubble_text: bubble,
            used_minicpm: true,
        };
    }

    let line = voice_line_for_key(default_voice_key, op_name);
    AmbientCheckResponse {
        context: ctx,
        voice_key: default_voice_key.to_string(),
        voice_line: line.clone(),
        bubble_text: line,
        used_minicpm: false,
    }
}

pub fn discover_ecosystem_tools() -> Vec<EcosystemTool> {
    let specs = [
        (
            "kuake",
            "Quark Cloud CLI (kuake)",
            "kuake",
            "列出/搜索/下载夸克网盘文件",
        ),
        (
            "umi-ocr",
            "Umi-OCR (Paddle)",
            "umi-ocr",
            "本地高精度中文图片文字识别",
        ),
        (
            "tesseract",
            "Tesseract OCR",
            "tesseract",
            "轻量离线 CLI OCR 识别",
        ),
        (
            "chsrc",
            "chsrc 换源工具",
            "chsrc",
            "全平台软件源测速与一键切换",
        ),
        (
            "lilyco",
            "Lilyco App CLI",
            "lilyco",
            "Lilyco 生态应用注册与调度",
        ),
    ];
    specs
        .into_iter()
        .map(|(id, name, bin, desc)| {
            let resolved = find_binary(bin);
            EcosystemTool {
                id: id.to_string(),
                name: name.to_string(),
                binary: resolved.clone().unwrap_or_else(|| bin.to_string()),
                available: resolved.is_some(),
                description: desc.to_string(),
            }
        })
        .collect()
}

/// Optional TursoDB HTTP pipeline sync (zero extra C deps, uses rustls-tls reqwest).
async fn sync_memory_to_turso(store: &BrainStore, mem: &BrainMemory) {
    let (Some(url), Some(token)) = (
        store.get_secret("TURSO_DATABASE_URL"),
        store.get_secret("TURSO_AUTH_TOKEN"),
    ) else {
        return;
    };
    let http_url = url
        .replace("libsql://", "https://")
        .trim_end_matches('/')
        .to_string();
    let endpoint = format!("{http_url}/v2/pipeline");
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .build()
    else {
        return;
    };
    let body = serde_json::json!({
        "requests": [
            {
                "type": "execute",
                "stmt": {
                    "sql": "CREATE TABLE IF NOT EXISTS brain_memories (id INTEGER PRIMARY KEY, kind TEXT, title TEXT, content TEXT, tags TEXT, source_tool TEXT, created_at TEXT)"
                }
            },
            {
                "type": "execute",
                "stmt": {
                    "sql": "INSERT OR REPLACE INTO brain_memories (id, kind, title, content, tags, source_tool, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    "args": [
                        {"type": "integer", "value": mem.id.to_string()},
                        {"type": "text", "value": mem.kind},
                        {"type": "text", "value": mem.title},
                        {"type": "text", "value": mem.content},
                        {"type": "text", "value": mem.tags},
                        {"type": "text", "value": mem.source_tool},
                        {"type": "text", "value": mem.created_at}
                    ]
                }
            },
            { "type": "close" }
        ]
    });
    let _ = client
        .post(endpoint)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await;
}

async fn run_kuake_list(store: &BrainStore, path: &str) -> BrainToolStep {
    let Some(bin) = find_binary("kuake") else {
        return BrainToolStep {
            tool: "kuake".to_string(),
            action: format!("kuake list {path}"),
            ok: false,
            output_preview: "未找到 kuake CLI（请确认 ~/.local/bin/kuake 存在）".to_string(),
        };
    };
    let mut cmd = Command::new(bin);
    cmd.args(["list", path]);
    if let Some(cookie) = store.get_secret("KUAKE_COOKIE") {
        cmd.env("KUAKE_COOKIE", cookie);
    }
    match cmd.output().await {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let combined = if stdout.is_empty() { stderr } else { stdout };
            let preview: String = combined.chars().take(600).collect();
            BrainToolStep {
                tool: "kuake".to_string(),
                action: format!("kuake list {path}"),
                ok: out.status.success(),
                output_preview: if preview.is_empty() {
                    "(空目录)".to_string()
                } else {
                    preview
                },
            }
        }
        Err(e) => BrainToolStep {
            tool: "kuake".to_string(),
            action: format!("kuake list {path}"),
            ok: false,
            output_preview: format!("执行失败: {e}"),
        },
    }
}

pub(crate) async fn run_local_ocr(image_path: &Path) -> BrainToolStep {
    // 1. Try Umi-OCR local HTTP API (127.0.0.1:1224/api/ocr) if running
    if let Ok(bytes) = tokio::fs::read(image_path).await {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        if let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
        {
            if let Ok(resp) = client
                .post("http://127.0.0.1:1224/api/ocr")
                .json(&serde_json::json!({ "base64": b64 }))
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
                        let lines: Vec<&str> = arr
                            .iter()
                            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
                            .collect();
                        if !lines.is_empty() {
                            return BrainToolStep {
                                tool: "umi-ocr".to_string(),
                                action: format!(
                                    "POST 127.0.0.1:1224/api/ocr ({})",
                                    image_path.display()
                                ),
                                ok: true,
                                output_preview: lines.join("\n").chars().take(600).collect(),
                            };
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback to tesseract CLI
    if let Some(bin) = find_binary("tesseract") {
        if let Ok(out) = Command::new(bin)
            .args([
                image_path.to_string_lossy().as_ref(),
                "stdout",
                "-l",
                "chi_sim+eng",
            ])
            .output()
            .await
        {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return BrainToolStep {
                tool: "tesseract".to_string(),
                action: format!("tesseract {} stdout -l chi_sim+eng", image_path.display()),
                ok: out.status.success() && !text.is_empty(),
                output_preview: if text.is_empty() {
                    String::from_utf8_lossy(&out.stderr)
                        .chars()
                        .take(240)
                        .collect()
                } else {
                    text.chars().take(600).collect()
                },
            };
        }
    }

    BrainToolStep {
        tool: "ocr".to_string(),
        action: format!("ocr {}", image_path.display()),
        ok: false,
        output_preview: "请启动 umi-ocr 或安装 tesseract chi_sim 语言包".to_string(),
    }
}

pub async fn check_minicpm_online(endpoint: &str) -> bool {
    let base = endpoint
        .trim_end_matches("/chat/completions")
        .trim_end_matches('/');
    let models_url = format!("{base}/models");
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(800))
        .build()
    else {
        return false;
    };
    client
        .get(models_url)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

async fn call_minicpm_conversation(
    endpoint: &str,
    model: &str,
    system: &str,
    history: &[(String, String)],
    user: &str,
    max_tokens: u32,
    temperature: f32,
) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .ok()?;
    let mut messages = vec![serde_json::json!({ "role": "system", "content": system })];
    for (q, a) in history {
        messages.push(serde_json::json!({ "role": "user", "content": q }));
        messages.push(serde_json::json!({ "role": "assistant", "content": a }));
    }
    messages.push(serde_json::json!({ "role": "user", "content": user }));
    let body = serde_json::json!({
        "model": model,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "messages": messages
    });
    let resp = client.post(endpoint).json(&body).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val = resp.json::<serde_json::Value>().await.ok()?;
    val.pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn load_recent_working_memory(store: &BrainStore, limit: usize) -> Vec<(String, String)> {
    let Ok(mems) = store.recall(None, limit * 2) else {
        return Vec::new();
    };
    let mut turns: Vec<(String, String)> = Vec::new();
    for m in mems {
        if m.content.contains("大脑历史记忆命中") {
            continue;
        }
        let mut q: Option<String> = None;
        let mut a: Option<String> = None;
        for line in m.content.lines() {
            if let Some(rest) = line.strip_prefix("问：") {
                q = Some(rest.trim().chars().take(80).collect());
            } else if let Some(rest) = line.strip_prefix("答：") {
                a = Some(rest.trim().chars().take(120).collect());
            }
        }
        if let (Some(qv), Some(av)) = (q, a) {
            if !qv.is_empty() && !av.is_empty() {
                turns.push((qv, av));
                if turns.len() >= limit {
                    break;
                }
            }
        }
    }
    turns.reverse();
    turns
}

async fn call_minicpm(
    endpoint: &str,
    model: &str,
    user_prompt: &str,
    tool_context: &str,
) -> Option<String> {
    let short_ctx: String = tool_context.chars().take(320).collect();
    let sys = format!(
        "你是明日方舟干员阿米娅，称呼用户为博士。必须严格按以下工具真实输出用一句中文回答，严禁篡改时间、数字、天气或错误信息，不要编造也不要反问。\n{short_ctx}"
    );
    call_minicpm_conversation(endpoint, model, &sys, &[], user_prompt, 140, 0.1).await
}

async fn run_ltime_tool() -> BrainToolStep {
    if let Some(bin) = find_binary("ltime") {
        if let Ok(out) = Command::new(bin).output().await {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && !s.is_empty() {
                return BrainToolStep {
                    tool: "ltime".to_string(),
                    action: "ltime".to_string(),
                    ok: true,
                    output_preview: s,
                };
            }
        }
    }
    let now_str = match Command::new("date")
        .arg("+%Y年%m月%d日 %H:%M:%S %A")
        .output()
        .await
    {
        Ok(out) => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        Err(_) => "未知时间".to_string(),
    };
    BrainToolStep {
        tool: "ltime".to_string(),
        action: "local_clock".to_string(),
        ok: true,
        output_preview: format!("当前本地时间：{now_str}"),
    }
}

/// Declarative Lilyco Tool Registry — the LLM itself chooses which tool to invoke
/// via `CALL: <tool_name> <arg>` (zero hardcoded user-input keyword hooks).
fn build_dynamic_tool_catalog_prompt(tools: &[MarketToolSpec]) -> String {
    let mut s = String::from("你是明日方舟干员阿米娅，称呼用户为博士。可用 Lilyco 工具：\n");
    for t in tools {
        s.push_str(&format!("- {}: {}\n", t.name, t.description));
    }
    s.push_str("- market_install: 从 Lilyco 工具市场安装新工具，参数为工具名（如 weather / ip_geo / gh_repo）\n\n");
    s.push_str(
        "示例：\n\
         用户：现在几点了\n\
         输出：CALL: ltime\n\
         用户：看看夸克网盘文件\n\
         输出：CALL: kuake_list /\n\
         用户：北京天气怎么样\n\
         输出：CALL: weather Beijing\n\
         用户：我在安徽合肥肥东县\n\
         输出：CALL: profile_save location=安徽合肥肥东县\n\
         用户：看看我 Moji 书架有哪些漫画\n\
         输出：CALL: moji_shelf\n\
         用户：帮我用 OCR 一起看看孤独小姐第 2 页画了什么\n\
         输出：CALL: moji_read_ocr 孤独小姐 2\n\
         用户：帮我挑首周杰伦的歌\n\
         输出：CALL: music_search 周杰伦\n\
         用户：你好\n\
         输出：你好博士，阿米娅随时在桌角陪着您！\n\n\
         需要工具时只输出一行 CALL: <tool> [arg]，否则直接回复。",
    );
    s
}

fn parse_tool_call(raw: &str, valid_names: &[String]) -> Option<(String, String)> {
    for line in raw.lines() {
        let trimmed = line.trim();
        let rest = trimmed
            .strip_prefix("CALL:")
            .or_else(|| trimmed.strip_prefix("call:"))
            .or_else(|| trimmed.strip_prefix("输出：CALL:"))
            .or_else(|| trimmed.strip_prefix("输出: CALL:"));
        if let Some(body) = rest {
            let body = body.trim();
            let mut parts = body.splitn(2, |c: char| c.is_whitespace() || c == '(');
            let tool = parts
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .to_lowercase();
            let arg = parts
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(')')
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if valid_names.iter().any(|n| n == &tool) {
                return Some((tool, arg));
            }
        }
        for tool in valid_names {
            if let Some(after) = trimmed.strip_prefix(tool.as_str()) {
                if after.is_empty()
                    || after.starts_with(':')
                    || after.starts_with('(')
                    || after.starts_with(' ')
                {
                    let arg = after
                        .trim_start_matches([':', '(', ' '])
                        .trim_end_matches(')')
                        .trim()
                        .to_string();
                    return Some((tool.clone(), arg));
                }
            }
        }
    }
    None
}

async fn execute_http_tool(spec: &MarketToolSpec, arg: &str) -> BrainToolStep {
    let encoded_arg = if arg.trim().is_empty() {
        "Beijing".to_string()
    } else {
        arg.trim().replace(' ', "%20")
    };
    let url = spec.endpoint_or_cmd.replace("{arg}", &encoded_arg);
    let Ok(client) = reqwest::Client::builder()
        .user_agent("LilycoDesk-ToolMarket/1.0")
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return BrainToolStep {
            tool: spec.name.clone(),
            action: format!("GET {url}"),
            ok: false,
            output_preview: "HTTP client init failed".to_string(),
        };
    };
    match client.get(&url).send().await {
        Ok(resp) => {
            let ok = resp.status().is_success();
            let text = resp.text().await.unwrap_or_default();
            let preview: String = text.trim().chars().take(400).collect();
            BrainToolStep {
                tool: spec.name.clone(),
                action: format!("GET {url}"),
                ok,
                output_preview: if preview.is_empty() {
                    "(空响应)".to_string()
                } else {
                    preview
                },
            }
        }
        Err(e) => BrainToolStep {
            tool: spec.name.clone(),
            action: format!("GET {url}"),
            ok: false,
            output_preview: format!("请求失败: {e}"),
        },
    }
}

async fn execute_cli_tool(spec: &MarketToolSpec, arg: &str) -> BrainToolStep {
    let mut parts = spec.endpoint_or_cmd.split_whitespace();
    let Some(bin_name) = parts.next() else {
        return BrainToolStep {
            tool: spec.name.clone(),
            action: spec.endpoint_or_cmd.clone(),
            ok: false,
            output_preview: "空命令".to_string(),
        };
    };
    let Some(bin_path) = find_binary(bin_name) else {
        return BrainToolStep {
            tool: spec.name.clone(),
            action: spec.endpoint_or_cmd.clone(),
            ok: false,
            output_preview: format!("未找到本机命令 `{bin_name}`"),
        };
    };
    let mut args: Vec<String> = parts.map(str::to_string).collect();
    if !arg.trim().is_empty() {
        args.push(arg.trim().to_string());
    }
    match Command::new(bin_path).args(&args).output().await {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let combined = if stdout.is_empty() { stderr } else { stdout };
            BrainToolStep {
                tool: spec.name.clone(),
                action: format!("{} {}", bin_name, args.join(" ")),
                ok: out.status.success(),
                output_preview: combined.chars().take(400).collect(),
            }
        }
        Err(e) => BrainToolStep {
            tool: spec.name.clone(),
            action: spec.endpoint_or_cmd.clone(),
            ok: false,
            output_preview: format!("执行失败: {e}"),
        },
    }
}

pub async fn execute_registered_tool(
    store: &BrainStore,
    tool: &str,
    arg: &str,
) -> (BrainToolStep, Vec<BrainMemory>) {
    match tool {
        "ltime" | "time" | "clock" => (run_ltime_tool().await, Vec::new()),
        "kuake_list" | "kuake" => {
            let path = if arg.is_empty() { "/" } else { arg };
            (run_kuake_list(store, path).await, Vec::new())
        }
        "kuake_ocr" | "ocr" => {
            let remote_path = if arg.starts_with('/') {
                arg.to_string()
            } else {
                format!("/{arg}")
            };
            let Some(kuake_bin) = find_binary("kuake") else {
                return (
                    BrainToolStep {
                        tool: "kuake_ocr".to_string(),
                        action: format!("kuake download {remote_path}"),
                        ok: false,
                        output_preview: "未找到 kuake CLI".to_string(),
                    },
                    Vec::new(),
                );
            };
            let tmp_dest = std::env::temp_dir().join("lilyco_kuake_ocr_target.png");
            let mut dl_cmd = Command::new(kuake_bin);
            dl_cmd.args([
                "download",
                &remote_path,
                tmp_dest.to_string_lossy().as_ref(),
            ]);
            if let Some(cookie) = store.get_secret("KUAKE_COOKIE") {
                dl_cmd.env("KUAKE_COOKIE", cookie);
            }
            let dl_ok = dl_cmd
                .output()
                .await
                .map(|o| o.status.success())
                .unwrap_or(false);
            if !dl_ok || !tmp_dest.is_file() {
                return (
                    BrainToolStep {
                        tool: "kuake_ocr".to_string(),
                        action: format!("kuake download {remote_path}"),
                        ok: false,
                        output_preview: "下载未成功（请确认 KUAKE_COOKIE 与文件路径）".to_string(),
                    },
                    Vec::new(),
                );
            }
            let ocr_step = run_local_ocr(&tmp_dest).await;
            let _ = tokio::fs::remove_file(&tmp_dest).await;
            (ocr_step, Vec::new())
        }
        "clipboard_read" | "clipboard" => match crate::clipboard::read_os_clipboard() {
            Ok(text) => (
                BrainToolStep {
                    tool: "clipboard_read".to_string(),
                    action: "arboard::read".to_string(),
                    ok: true,
                    output_preview: text.chars().take(300).collect(),
                },
                Vec::new(),
            ),
            Err(e) => (
                BrainToolStep {
                    tool: "clipboard_read".to_string(),
                    action: "arboard::read".to_string(),
                    ok: false,
                    output_preview: e.to_string(),
                },
                Vec::new(),
            ),
        },
        "schedule_add" => {
            let title = if arg.is_empty() {
                "未命名日程"
            } else {
                arg
            };
            match store.add_schedule("待办", title) {
                Ok(item) => (
                    BrainToolStep {
                        tool: "schedule_add".to_string(),
                        action: format!("add_schedule({})", item.title),
                        ok: true,
                        output_preview: format!("已添加日程 #{}: {}", item.id, item.title),
                    },
                    Vec::new(),
                ),
                Err(e) => (
                    BrainToolStep {
                        tool: "schedule_add".to_string(),
                        action: "add_schedule".to_string(),
                        ok: false,
                        output_preview: e.to_string(),
                    },
                    Vec::new(),
                ),
            }
        }
        "schedule_list" => match store.list_schedules() {
            Ok(list) => {
                let preview = if list.is_empty() {
                    "当前暂无日程".to_string()
                } else {
                    list.iter()
                        .take(8)
                        .map(|s| format!("[{}] {}", s.time_slot, s.title))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                (
                    BrainToolStep {
                        tool: "schedule_list".to_string(),
                        action: "list_schedules".to_string(),
                        ok: true,
                        output_preview: preview,
                    },
                    Vec::new(),
                )
            }
            Err(e) => (
                BrainToolStep {
                    tool: "schedule_list".to_string(),
                    action: "list_schedules".to_string(),
                    ok: false,
                    output_preview: e.to_string(),
                },
                Vec::new(),
            ),
        },
        "memory_recall" => match store.recall(if arg.is_empty() { None } else { Some(arg) }, 5) {
            Ok(mems) => {
                let preview = if mems.is_empty() {
                    "未检索到相关历史记忆".to_string()
                } else {
                    mems.iter()
                        .map(|m| {
                            format!(
                                "[{}] {}",
                                m.title,
                                m.content.chars().take(100).collect::<String>()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                (
                    BrainToolStep {
                        tool: "memory_recall".to_string(),
                        action: format!("recall({arg})"),
                        ok: true,
                        output_preview: preview,
                    },
                    mems,
                )
            }
            Err(e) => (
                BrainToolStep {
                    tool: "memory_recall".to_string(),
                    action: format!("recall({arg})"),
                    ok: false,
                    output_preview: e.to_string(),
                },
                Vec::new(),
            ),
        },
        "profile_save" => {
            let (k, v) = if let Some((left, right)) = arg.split_once('=') {
                (left.trim(), right.trim())
            } else {
                ("location", arg.trim())
            };
            match store.set_profile(k, v) {
                Ok(()) => (
                    BrainToolStep {
                        tool: "profile_save".to_string(),
                        action: format!("profile_save({k}={v})"),
                        ok: true,
                        output_preview: format!("已永久记住用户信息：{k} = {v}"),
                    },
                    Vec::new(),
                ),
                Err(e) => (
                    BrainToolStep {
                        tool: "profile_save".to_string(),
                        action: format!("profile_save({arg})"),
                        ok: false,
                        output_preview: e.to_string(),
                    },
                    Vec::new(),
                ),
            }
        }
        "market_install" => match install_market_tool(store, arg) {
            Ok(spec) => (
                BrainToolStep {
                    tool: "market_install".to_string(),
                    action: format!("install({})", spec.name),
                    ok: true,
                    output_preview: format!(
                        "已从 Lilyco 工具市场安装 `{}`（{}）",
                        spec.name, spec.description
                    ),
                },
                Vec::new(),
            ),
            Err(e) => (
                BrainToolStep {
                    tool: "market_install".to_string(),
                    action: format!("install({arg})"),
                    ok: false,
                    output_preview: e.to_string(),
                },
                Vec::new(),
            ),
        },
        other => {
            // 1. Hot-loaded declarative TOML providers (`config/providers/*.toml`)
            if let Some((_prov, def)) = crate::provider::find_provider_tool(other) {
                return (
                    crate::provider::execute_provider_tool(&def, arg).await,
                    Vec::new(),
                );
            }
            // 2. Runtime-registered custom SQLite tools
            if let Some(spec) = store
                .list_installed_tools()
                .into_iter()
                .find(|t| t.name == other)
            {
                if spec.kind == "http" {
                    return (execute_http_tool(&spec, arg).await, Vec::new());
                }
                if spec.kind == "cli" {
                    return (execute_cli_tool(&spec, arg).await, Vec::new());
                }
            }
            (
                BrainToolStep {
                    tool: other.to_string(),
                    action: format!("{other}({arg})"),
                    ok: false,
                    output_preview: format!(
                        "未知或未安装的工具 `{other}`，可在 config/providers/ 或工具市场添加"
                    ),
                },
                Vec::new(),
            )
        }
    }
}

pub async fn run_brain_agent(
    store: &BrainStore,
    req: &BrainChatRequest,
) -> Result<BrainChatResponse, DeskError> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "prompt".to_string(),
            reason: "请输入指令".to_string(),
        });
    }

    let colibri_ep = "http://127.0.0.1:8000/v1/chat/completions".to_string();
    let (endpoint, model) = if let Some(ep) = req
        .minicpm_endpoint
        .clone()
        .filter(|s| !s.trim().is_empty())
    {
        let m = req
            .minicpm_model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if ep.contains(":8000") {
                    "bonsai-4b".to_string()
                } else {
                    "MiniCPM4-0.5B-Q4_K_M".to_string()
                }
            });
        (ep, m)
    } else if check_minicpm_online(&colibri_ep).await {
        (
            colibri_ep,
            req.minicpm_model
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "bonsai-4b".to_string()),
        )
    } else {
        (
            std::env::var("MINICPM_API_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:4897/v1/chat/completions".to_string()),
            req.minicpm_model
                .clone()
                .or_else(|| std::env::var("MINICPM_MODEL").ok())
                .unwrap_or_else(|| "MiniCPM4-0.5B-Q4_K_M".to_string()),
        )
    };

    let mut steps: Vec<BrainToolStep> = Vec::new();
    let mut recalled: Vec<BrainMemory> = Vec::new();

    let installed_tools = store.list_installed_tools();
    let mut catalog_prompt = build_dynamic_tool_catalog_prompt(&installed_tools);
    let mut valid_names: Vec<String> = installed_tools.iter().map(|t| t.name.clone()).collect();
    valid_names.push("market_install".to_string());
    let profile_items = store.list_profile();
    if !profile_items.is_empty() {
        catalog_prompt
            .push_str("\n\n用户长期画像记忆（必须优先遵循，如查天气时使用用户常住城市）：\n");
        for (k, v) in &profile_items {
            catalog_prompt.push_str(&format!("- {k}: {v}\n"));
        }
    }
    if let Some(ht) = &req.human_tools {
        let joined = if ht.is_empty() {
            "无（请极简回复）".to_string()
        } else {
            ht.join("、")
        };
        catalog_prompt.push_str(&format!(
            "\n\n博士当前启用的人类感官与工具上下文：{joined}（若未启用视力请避免依赖图片、若未启用听力请用清晰文字呈现）。"
        ));
    }
    let working_memory = load_recent_working_memory(store, 3);
    if !working_memory.is_empty() {
        catalog_prompt.push_str("\n\n最近对话（短期工作记忆）：\n");
        for (q, a) in &working_memory {
            catalog_prompt.push_str(&format!("- 博士说：{q}｜阿米娅答：{a}\n"));
        }
    }
    catalog_prompt.push_str(
        "\n重要规则：若用户告知个人信息（如常住地/偏好）请用 `CALL: profile_save key=value` 记住；若需要查询实时信息（时间/天气/网盘/日程/IP/漫画/音乐等），只输出一行 `CALL: 工具名 参数`；若只是闲聊直接用中文回答。",
    );

    // Multi-step ReAct loop (up to 2 sequential tool steps, e.g. ip_geo -> weather)
    let turn1 =
        call_minicpm_conversation(&endpoint, &model, &catalog_prompt, &[], prompt, 96, 0.1).await;

    let (reply, used_minicpm) = match turn1 {
        Some(raw) => {
            if let Some((tool_name, arg)) = parse_tool_call(&raw, &valid_names) {
                let (step1, mems) = execute_registered_tool(store, &tool_name, &arg).await;
                if !mems.is_empty() {
                    recalled = mems;
                }
                let mut obs_all = format!("工具 {} 执行结果：{}", step1.tool, step1.output_preview);
                let mut last_ok = step1.ok;
                let mut last_tool = step1.tool.clone();
                let mut last_preview = step1.output_preview.clone();
                steps.push(step1);

                // Allow a second chained tool call if needed (e.g. after checking ip_geo, query weather)
                let turn2_prompt = format!(
                    "原问题：{prompt}\n已完成工具调用：\n{obs_all}\n若还需再调一个工具请输出 `CALL: 工具名 参数`，否则直接用一句中文回答博士（严禁篡改时间/数字/温度）。"
                );
                let turn2 = call_minicpm_conversation(
                    &endpoint,
                    &model,
                    &catalog_prompt,
                    &[],
                    &turn2_prompt,
                    140,
                    0.1,
                )
                .await;

                let llm_summary = if let Some(ref t2) = turn2 {
                    if let Some((tool2, arg2)) = parse_tool_call(t2, &valid_names) {
                        let (step2, mems2) = execute_registered_tool(store, &tool2, &arg2).await;
                        if !mems2.is_empty() {
                            recalled.extend(mems2);
                        }
                        obs_all.push_str(&format!("\n工具 {} 执行结果：{}", step2.tool, step2.output_preview));
                        last_ok = step2.ok;
                        last_tool = step2.tool.clone();
                        last_preview = step2.output_preview.clone();
                        steps.push(step2);
                        call_minicpm(&endpoint, &model, prompt, &obs_all).await
                    } else {
                        turn2
                    }
                } else {
                    None
                };

                let llm_summary = llm_summary.filter(|s| {
                    s != prompt
                        && !s
                            .trim_end_matches(['？', '?'])
                            .eq(prompt.trim_end_matches(['？', '?']))
                });
                let final_reply = match llm_summary {
                    Some(summary) if last_ok && !summary.contains(&last_preview) => {
                        format!("{last_preview}\n\n（阿米娅：{summary}）")
                    }
                    Some(summary) => summary,
                    None => format!("[{last_tool}] {last_preview}"),
                };
                (final_reply, true)
            } else {
                (raw, true)
            }
        }
        None => (
            format!(
                "内嵌 llama.cpp / MiniCPM 服务未响应（{endpoint}），请先确认已下载 GGUF 并启动 `desk-llm`。"
            ),
            false,
        ),
    };

    // Persist interaction into Human-Brain Memory (SQLite FTS5 + optional TursoDB)
    let source_tool = steps.first().map(|s| s.tool.as_str()).unwrap_or("minicpm");
    let mem_content = if steps.is_empty() {
        format!("问：{prompt}\n答：{reply}")
    } else {
        format!(
            "问：{prompt}\n工具：{}\n答：{reply}",
            steps
                .iter()
                .map(|s| format!("[{}] {}", s.tool, s.output_preview))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let saved = store.add_memory(
        if steps.is_empty() {
            "episodic"
        } else {
            source_tool
        },
        &prompt.chars().take(48).collect::<String>(),
        &mem_content,
        source_tool,
        source_tool,
    )?;
    sync_memory_to_turso(store, &saved).await;

    Ok(BrainChatResponse {
        reply,
        used_minicpm,
        steps,
        recalled_memories: recalled,
        saved_memory_id: Some(saved.id),
    })
}

struct StreamMetrics {
    full_text: String,
    output_tokens: u32,
    ttft_ms: Option<f64>,
    tokens_per_sec: f64,
}

async fn stream_openai_completion(
    endpoint: &str,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
    tx: &tokio::sync::mpsc::Sender<serde_json::Value>,
    turn_started: std::time::Instant,
) -> Option<StreamMetrics> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .ok()?;
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.15,
        "max_tokens": max_tokens,
        "stream": true,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
    });
    let mut resp = client.post(endpoint).json(&body).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let mut buf = String::new();
    let mut full_text = String::new();
    let mut output_tokens: u32 = 0;
    let mut first_token_at: Option<std::time::Instant> = None;

    while let Ok(Some(bytes)) = resp.chunk().await {
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf = buf[pos + 1..].to_string();
            if !line.starts_with("data:") {
                continue;
            }
            let payload = line[5..].trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            let Ok(val) = serde_json::from_str::<serde_json::Value>(payload) else {
                continue;
            };
            let delta = val
                .pointer("/choices/0/delta/content")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    val.pointer("/choices/0/message/content")
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("");
            if !delta.is_empty() {
                let now = std::time::Instant::now();
                let first = *first_token_at.get_or_insert(now);
                output_tokens += 1;
                full_text.push_str(delta);
                let ttft_ms = first.duration_since(turn_started).as_secs_f64() * 1000.0;
                let gen_secs = now.duration_since(first).as_secs_f64().max(0.03);
                let tps = (output_tokens as f64) / gen_secs;
                let _ = tx
                    .send(serde_json::json!({
                        "type": "token",
                        "delta": delta,
                        "ttft_ms": ttft_ms,
                        "output_tokens": output_tokens,
                        "tokens_per_sec": tps
                    }))
                    .await;
            }
        }
    }

    if full_text.trim().is_empty() {
        return None;
    }
    let now = std::time::Instant::now();
    let ttft_ms = first_token_at.map(|f| f.duration_since(turn_started).as_secs_f64() * 1000.0);
    let gen_secs = first_token_at
        .map(|f| now.duration_since(f).as_secs_f64().max(0.03))
        .unwrap_or(0.1);
    Some(StreamMetrics {
        full_text: full_text.trim().to_string(),
        output_tokens,
        ttft_ms,
        tokens_per_sec: (output_tokens as f64) / gen_secs,
    })
}

/// Real end-to-end SSE streaming agent runner emitting DeepSeek Harness-compatible
/// `status`, `tool_start`, `tool_done`, `token` (live `tok/s` + `ttft_ms`), and `done` events.
pub async fn run_brain_agent_stream(
    store: BrainStore,
    req: BrainChatRequest,
    tx: tokio::sync::mpsc::Sender<serde_json::Value>,
) {
    let turn_started = std::time::Instant::now();
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() {
        let _ = tx
            .send(serde_json::json!({ "type": "error", "message": "请输入指令" }))
            .await;
        return;
    }

    let colibri_ep = "http://127.0.0.1:8000/v1/chat/completions".to_string();
    let (endpoint, model, engine_label) = if let Some(ep) = req
        .minicpm_endpoint
        .clone()
        .filter(|s| !s.trim().is_empty())
    {
        let is_colibri = ep.contains(":8000");
        let m = req
            .minicpm_model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if is_colibri {
                    "bonsai-4b".to_string()
                } else {
                    "MiniCPM4-0.5B-Q4_K_M".to_string()
                }
            });
        (
            ep,
            m,
            if is_colibri {
                "colibri"
            } else {
                "embedded-llama"
            },
        )
    } else if check_minicpm_online(&colibri_ep).await {
        (
            colibri_ep,
            req.minicpm_model
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "bonsai-4b".to_string()),
            "colibri",
        )
    } else {
        (
            std::env::var("MINICPM_API_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:4897/v1/chat/completions".to_string()),
            req.minicpm_model
                .clone()
                .or_else(|| std::env::var("MINICPM_MODEL").ok())
                .unwrap_or_else(|| "MiniCPM4-0.5B-Q4_K_M".to_string()),
            "embedded-llama",
        )
    };

    let _ = tx
        .send(serde_json::json!({
            "type": "status",
            "text": format!("已连接 {engine_label}/{model}，分析意图与工具目录..."),
            "engine": engine_label,
            "model": model
        }))
        .await;

    let installed_tools = store.list_installed_tools();
    let mut catalog_prompt = build_dynamic_tool_catalog_prompt(&installed_tools);
    let mut valid_names: Vec<String> = installed_tools.iter().map(|t| t.name.clone()).collect();
    valid_names.push("market_install".to_string());
    let profile_items = store.list_profile();
    if !profile_items.is_empty() {
        catalog_prompt
            .push_str("\n\n用户长期画像记忆（必须优先遵循，如查天气时使用用户常住城市）：\n");
        for (k, v) in &profile_items {
            catalog_prompt.push_str(&format!("- {k}: {v}\n"));
        }
    }
    if let Some(ht) = &req.human_tools {
        let joined = if ht.is_empty() {
            "无（请极简回复）".to_string()
        } else {
            ht.join("、")
        };
        catalog_prompt.push_str(&format!(
            "\n\n博士当前启用的人类感官与工具上下文：{joined}（若未启用视力请避免依赖图片、若未启用听力请用清晰文字呈现）。"
        ));
    }
    let working_memory = load_recent_working_memory(&store, 3);
    if !working_memory.is_empty() {
        catalog_prompt.push_str("\n\n最近对话（短期工作记忆）：\n");
        for (q, a) in &working_memory {
            catalog_prompt.push_str(&format!("- 博士说：{q}｜阿米娅答：{a}\n"));
        }
    }
    catalog_prompt.push_str(
        "\n重要规则：若用户告知个人信息（如常住地/偏好）请用 `CALL: profile_save key=value` 记住；若需要查询实时信息（时间/天气/网盘/日程/IP/漫画/音乐等），只输出一行 `CALL: 工具名 参数`；若只是闲聊直接用中文回答。",
    );

    let mut steps: Vec<BrainToolStep> = Vec::new();
    let turn1 =
        call_minicpm_conversation(&endpoint, &model, &catalog_prompt, &[], &prompt, 96, 0.1).await;

    let final_reply: String;
    let mut final_tps: f64 = 0.0;
    let mut final_ttft: Option<f64> = None;
    let mut final_out_tokens: u32 = 0;

    match turn1 {
        Some(raw) => {
            if let Some((tool_name, arg)) = parse_tool_call(&raw, &valid_names) {
                let provider_name = installed_tools
                    .iter()
                    .find(|t| t.name == tool_name)
                    .map(|t| t.provider.clone())
                    .unwrap_or_else(|| "lilyco-core".to_string());
                let _ = tx
                    .send(serde_json::json!({
                        "type": "tool_start",
                        "tool": tool_name,
                        "provider": provider_name,
                        "action": if arg.is_empty() { tool_name.clone() } else { format!("{tool_name}({arg})") }
                    }))
                    .await;
                let t0 = std::time::Instant::now();
                let (step, _mems) = execute_registered_tool(&store, &tool_name, &arg).await;
                let dur_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let _ = tx
                    .send(serde_json::json!({
                        "type": "tool_done",
                        "tool": step.tool,
                        "provider": provider_name,
                        "action": step.action,
                        "ok": step.ok,
                        "duration_ms": dur_ms,
                        "output_preview": step.output_preview
                    }))
                    .await;
                let obs = format!("工具 {} 执行结果：{}", step.tool, step.output_preview);
                let step_preview = step.output_preview.clone();
                let step_ok = step.ok;
                steps.push(step);

                let _ = tx
                    .send(serde_json::json!({
                        "type": "status",
                        "text": "流式生成最终回复..."
                    }))
                    .await;

                let sys2 = format!(
                    "你是明日方舟干员阿米娅，称呼用户为博士。必须严格按以下工具真实输出用简洁中文回答，严禁篡改时间、数字、温度或错误信息，不要编造也不要反问。\n{}",
                    obs.chars().take(480).collect::<String>()
                );
                if let Some(m) = stream_openai_completion(
                    &endpoint,
                    &model,
                    &sys2,
                    &prompt,
                    180,
                    &tx,
                    turn_started,
                )
                .await
                {
                    final_tps = m.tokens_per_sec;
                    final_ttft = m.ttft_ms;
                    final_out_tokens = m.output_tokens;
                    final_reply = if step_ok && !m.full_text.contains(&step_preview) {
                        format!("{step_preview}\n\n（阿米娅：{}）", m.full_text)
                    } else {
                        m.full_text
                    };
                } else {
                    final_reply = step_preview;
                }
            } else {
                // Direct conversational answer — emit as smooth streaming tokens
                let first_ms = turn_started.elapsed().as_secs_f64() * 1000.0;
                final_ttft = Some(first_ms);
                let chars: Vec<char> = raw.chars().collect();
                for chunk in chars.chunks(3) {
                    let delta: String = chunk.iter().collect();
                    final_out_tokens += 1;
                    let _ = tx
                        .send(serde_json::json!({
                            "type": "token",
                            "delta": delta,
                            "ttft_ms": first_ms,
                            "output_tokens": final_out_tokens
                        }))
                        .await;
                    tokio::time::sleep(std::time::Duration::from_millis(14)).await;
                }
                let gen_s = turn_started.elapsed().as_secs_f64().max(0.05);
                final_tps = (final_out_tokens as f64) / gen_s;
                final_reply = raw;
            }
        }
        None => {
            let _ = tx
                .send(serde_json::json!({
                    "type": "error",
                    "message": format!("端侧推理引擎未响应（{endpoint}）")
                }))
                .await;
            return;
        }
    }

    let source_tool = steps.first().map(|s| s.tool.as_str()).unwrap_or("minicpm");
    let mem_content = if steps.is_empty() {
        format!("问：{prompt}\n答：{final_reply}")
    } else {
        format!(
            "问：{prompt}\n工具：{}\n答：{final_reply}",
            steps
                .iter()
                .map(|s| format!("[{}] {}", s.tool, s.output_preview))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let saved_id = store
        .add_memory(
            if steps.is_empty() {
                "episodic"
            } else {
                source_tool
            },
            &prompt.chars().take(48).collect::<String>(),
            &mem_content,
            source_tool,
            source_tool,
        )
        .ok()
        .map(|m| m.id);

    let elapsed_ms = turn_started.elapsed().as_secs_f64() * 1000.0;
    let _ = tx
        .send(serde_json::json!({
            "type": "done",
            "text": final_reply,
            "engine": engine_label,
            "model": model,
            "tokens_per_sec": final_tps,
            "ttft_ms": final_ttft,
            "elapsed_ms": elapsed_ms,
            "output_tokens": final_out_tokens,
            "total_tokens": final_out_tokens + ((prompt.chars().count() as u32) / 2).max(16),
            "saved_memory_id": saved_id
        }))
        .await;
}
