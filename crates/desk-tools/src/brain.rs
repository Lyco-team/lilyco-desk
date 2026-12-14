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
        reason: "下载 MiniCPM4-0.5B-Q4_K_M.gguf 失败，可手动放入 local_models/MiniCPM4-0.5B-Q4_K_M.gguf".to_string(),
    })
}

fn find_binary(name: &str) -> Option<String> {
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
    let opened = std::process::Command::new("xdg-open").arg(url).spawn().is_ok();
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
    let model = std::env::var("MINICPM_MODEL")
        .unwrap_or_else(|_| "MiniCPM4-0.5B-Q4_K_M".to_string());

    let prompt = format!(
        "当前时间 {}，活跃应用「{}」，推测状态「{}」，今日敲键 {} 次，触发来源 {}。\
        请你扮演明日方舟干员「{}」，从 [rest_late_night, coding_encourage, break_reminder, tap_interact, greeting] 中选一个最贴合此刻的标签，并用一句话关心博士。\
        严格按格式输出：标签|台词（不超过40字）",
        ctx.local_time, ctx.active_app, ctx.inferred_activity, ctx.keystrokes, trigger, op_name
    );

    if let Some(raw) = call_minicpm(&endpoint, &model, &prompt, "桌面伴侣主动关怀事件").await {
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
        ("kuake", "Quark Cloud CLI (kuake)", "kuake", "列出/搜索/下载夸克网盘文件"),
        ("umi-ocr", "Umi-OCR (Paddle)", "umi-ocr", "本地高精度中文图片文字识别"),
        ("tesseract", "Tesseract OCR", "tesseract", "轻量离线 CLI OCR 识别"),
        ("chsrc", "chsrc 换源工具", "chsrc", "全平台软件源测速与一键切换"),
        ("lilyco", "Lilyco App CLI", "lilyco", "Lilyco 生态应用注册与调度"),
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

async fn run_local_ocr(image_path: &Path) -> BrainToolStep {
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
                                action: format!("POST 127.0.0.1:1224/api/ocr ({})", image_path.display()),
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
                    String::from_utf8_lossy(&out.stderr).chars().take(240).collect()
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

async fn call_minicpm_messages(
    endpoint: &str,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .ok()?;
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "max_tokens": max_tokens,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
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

async fn call_minicpm(
    endpoint: &str,
    model: &str,
    user_prompt: &str,
    tool_context: &str,
) -> Option<String> {
    let short_ctx: String = tool_context.chars().take(280).collect();
    let sys = format!(
        "你是明日方舟干员阿米娅，称呼用户为博士。根据以下工具结果直接用一句中文回答，不要反问或复述问题。\n{short_ctx}"
    );
    call_minicpm_messages(endpoint, model, &sys, user_prompt, 140).await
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
const TOOL_CATALOG_PROMPT: &str = "\
你是明日方舟干员阿米娅，称呼用户为博士。可用 Lilyco 工具：
- ltime: 查询当前日期与时间
- kuake_list: 列出夸克网盘目录，参数为路径
- kuake_ocr: 下载夸克网盘图片并 OCR 识别，参数为路径
- clipboard_read: 读取系统剪贴板
- schedule_add: 添加日程提醒，参数为内容
- schedule_list: 查看日程列表
- memory_recall: 检索历史记忆，参数为关键词

示例：
用户：现在几点了
输出：CALL: ltime
用户：看看夸克网盘文件
输出：CALL: kuake_list /
用户：我刚才复制了什么
输出：CALL: clipboard_read
用户：你好
输出：你好博士，阿米娅随时在桌角陪着您！

需要工具时只输出一行 CALL: <tool> [arg]，否则直接回复。";

const REGISTERED_TOOLS: &[&str] = &[
    "ltime",
    "kuake_list",
    "kuake_ocr",
    "clipboard_read",
    "schedule_add",
    "schedule_list",
    "memory_recall",
];

fn parse_tool_call(raw: &str) -> Option<(String, String)> {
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
                .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .to_lowercase();
            let arg = parts
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(')')
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if REGISTERED_TOOLS.contains(&tool.as_str()) {
                return Some((tool, arg));
            }
        }
        // Also accept direct `<tool_name>: <arg>` or `<tool_name>(<arg>)` emitted by small models
        for &tool in REGISTERED_TOOLS {
            if let Some(after) = trimmed.strip_prefix(tool) {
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
                    return Some((tool.to_string(), arg));
                }
            }
        }
    }
    None
}

async fn execute_registered_tool(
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
            dl_cmd.args(["download", &remote_path, tmp_dest.to_string_lossy().as_ref()]);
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
            let title = if arg.is_empty() { "未命名日程" } else { arg };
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
                        .map(|m| format!("[{}] {}", m.title, m.content.chars().take(100).collect::<String>()))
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
        other => (
            BrainToolStep {
                tool: other.to_string(),
                action: format!("{other}({arg})"),
                ok: false,
                output_preview: format!("未知工具 `{other}`"),
            },
            Vec::new(),
        ),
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

    let endpoint = req
        .minicpm_endpoint
        .clone()
        .or_else(|| std::env::var("MINICPM_API_URL").ok())
        .unwrap_or_else(|| "http://127.0.0.1:4897/v1/chat/completions".to_string());
    let model = req
        .minicpm_model
        .clone()
        .or_else(|| std::env::var("MINICPM_MODEL").ok())
        .unwrap_or_else(|| "MiniCPM4-0.5B-Q4_K_M".to_string());

    let mut steps: Vec<BrainToolStep> = Vec::new();
    let mut recalled: Vec<BrainMemory> = Vec::new();

    // Turn 1: Let the LLM itself decide whether to invoke a registered Lilyco tool (`CALL: tool arg`)
    let turn1 = call_minicpm_messages(&endpoint, &model, TOOL_CATALOG_PROMPT, prompt, 96).await;

    let (reply, used_minicpm) = match turn1 {
        Some(raw) => {
            if let Some((tool_name, arg)) = parse_tool_call(&raw) {
                let (step, mems) = execute_registered_tool(store, &tool_name, &arg).await;
                if !mems.is_empty() {
                    recalled = mems;
                }
                let obs = format!("工具 {} 执行结果：{}", step.tool, step.output_preview);
                steps.push(step);
                // Turn 2: Feed real tool Observation back to the LLM to synthesize final reply
                let final_reply = call_minicpm(&endpoint, &model, prompt, &obs)
                    .await
                    .filter(|s| {
                        s != prompt
                            && !s
                                .trim_end_matches(['？', '?'])
                                .eq(prompt.trim_end_matches(['？', '?']))
                    })
                    .unwrap_or(obs);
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
        if steps.is_empty() { "episodic" } else { source_tool },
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
