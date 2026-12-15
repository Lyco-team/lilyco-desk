use crate::brain::{
    check_minicpm_online, find_binary, run_local_ocr, BrainStore, BrainToolStep, MarketToolSpec,
};
use desk_core::error::DeskError;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use utoipa::ToSchema;

/// A declarative Lilyco or third-party app provider loaded from `config/providers/*.toml`.
/// Adding a new app (`moji`, `lyco_music`, `lyblive`, `lycodl`, or any third-party tool)
/// requires ONLY dropping a `.toml` file into `config/providers/` — zero Rust changes!
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProviderManifest {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub tools: Vec<ProviderToolDef>,
}

/// Generic, composable tool definition inside a ProviderManifest.
/// Supported `kind` values:
/// - `"http"`: GET `endpoint` (with `{arg}` substitution), optional `fallback_endpoint` / `sqlite_db` + `sqlite_query`
/// - `"cli"`: Cross-platform CLI command (`command` with optional `{arg}`)
/// - `"sqlite_ro"`: Read-only SQLite `SELECT` against any local app DB (`sqlite_db` + `sqlite_query`)
/// - `"ocr_image"`: Generic image-to-OCR pipeline (resolves image via `sqlite_db` + `image_dir` or direct path/URL, then runs Umi-OCR/Tesseract)
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProviderToolDef {
    pub name: String,
    pub kind: String,
    pub description: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub fallback_endpoint: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub sqlite_db: Option<String>,
    #[serde(default)]
    pub sqlite_query: Option<String>,
    #[serde(default)]
    pub image_dir: Option<String>,
    #[serde(default)]
    pub default_arg: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegisterProviderRequest {
    pub id: String,
    pub toml_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UnifiedAiManifest {
    pub protocol: String,
    pub app: String,
    pub active_engine: String,
    pub colibri_online: bool,
    pub colibri_endpoint: String,
    pub embedded_llama_online: bool,
    pub embedded_llama_endpoint: String,
    pub providers_dir: String,
    pub providers: Vec<ProviderManifest>,
    pub active_tools: Vec<MarketToolSpec>,
}

pub fn providers_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("LILYCO_PROVIDERS_DIR") {
        return PathBuf::from(custom);
    }
    PathBuf::from("config/providers")
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = user_home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

/// Hot-loads all `*.toml` provider manifests from `config/providers/`.
/// No server restart or Rust recompilation needed when adding third-party providers.
pub fn load_all_providers() -> Vec<ProviderManifest> {
    let dir = providers_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut manifests = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("toml") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(m) = toml::from_str::<ProviderManifest>(&text) {
                manifests.push(m);
            }
        }
    }
    manifests.sort_by(|a, b| a.id.cmp(&b.id));
    manifests
}

/// Persist a validated third-party TOML provider manifest into `config/providers/<id>.toml`.
pub fn register_provider_toml(
    req: &RegisterProviderRequest,
) -> Result<ProviderManifest, DeskError> {
    let id = req.id.trim();
    let valid_id = !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid_id {
        return Err(DeskError::InvalidInput {
            field: "id".to_string(),
            reason: "provider id 仅允许字母、数字、下划线和连字符".to_string(),
        });
    }
    let manifest: ProviderManifest =
        toml::from_str(&req.toml_content).map_err(|e| DeskError::InvalidInput {
            field: "toml_content".to_string(),
            reason: format!("TOML 格式校验失败: {e}"),
        })?;
    let dir = providers_dir();
    std::fs::create_dir_all(&dir).map_err(|e| DeskError::Storage {
        reason: format!("create providers dir: {e}"),
    })?;
    let dest = dir.join(format!("{id}.toml"));
    std::fs::write(&dest, &req.toml_content).map_err(|e| DeskError::Storage {
        reason: format!("write provider toml: {e}"),
    })?;
    Ok(manifest)
}

/// Convert all provider tools into `MarketToolSpec` entries for discovery & market display.
pub fn provider_tools_as_market_specs() -> Vec<MarketToolSpec> {
    let mut out = Vec::new();
    for prov in load_all_providers() {
        for t in prov.tools {
            let endpoint_or_cmd = t
                .endpoint
                .clone()
                .or_else(|| t.command.clone())
                .or_else(|| t.sqlite_db.clone())
                .or_else(|| t.image_dir.clone())
                .unwrap_or_else(|| format!("provider://{}", prov.id));
            out.push(MarketToolSpec {
                name: t.name,
                provider: prov.id.clone(),
                kind: t.kind,
                description: t.description,
                endpoint_or_cmd,
                installed: prov.default_enabled,
            });
        }
    }
    out
}

/// Find a declared tool definition across all loaded `config/providers/*.toml` files.
pub fn find_provider_tool(tool_name: &str) -> Option<(ProviderManifest, ProviderToolDef)> {
    for prov in load_all_providers() {
        if let Some(tool) = prov.tools.iter().find(|t| t.name == tool_name).cloned() {
            return Some((prov, tool));
        }
    }
    None
}

fn run_sqlite_ro_query(db_raw: &str, sql: &str) -> Result<String, DeskError> {
    let sql_trim = sql.trim();
    if !sql_trim.to_ascii_uppercase().starts_with("SELECT") {
        return Err(DeskError::InvalidInput {
            field: "sqlite_query".to_string(),
            reason: "安全限制：sqlite_ro 仅允许只读 SELECT 查询".to_string(),
        });
    }
    let db_path = expand_tilde(db_raw);
    if !db_path.is_file() {
        return Err(DeskError::SidecarUnavailable {
            tool: "sqlite_ro".to_string(),
            hint: format!("未找到本地数据库文件 {}", db_path.display()),
        });
    }
    let conn = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| DeskError::Storage {
        reason: format!("open sqlite read-only: {e}"),
    })?;

    let mut stmt = conn.prepare(sql_trim).map_err(|e| DeskError::Storage {
        reason: format!("prepare sqlite_ro: {e}"),
    })?;
    let col_count = stmt.column_count();
    let col_names: Vec<String> = (0..col_count)
        .map(|i| stmt.column_name(i).unwrap_or("col").to_string())
        .collect();

    let rows = stmt
        .query_map([], |row| {
            let mut pairs = Vec::with_capacity(col_count);
            for (idx, name) in col_names.iter().enumerate() {
                let val_str = match row.get_ref(idx)? {
                    rusqlite::types::ValueRef::Null => "null".to_string(),
                    rusqlite::types::ValueRef::Integer(i) => i.to_string(),
                    rusqlite::types::ValueRef::Real(f) => format!("{f:.2}"),
                    rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).to_string(),
                    rusqlite::types::ValueRef::Blob(b) => format!("<blob {}B>", b.len()),
                };
                pairs.push(format!("{name}={val_str}"));
            }
            Ok(pairs.join(" · "))
        })
        .map_err(|e| DeskError::Storage {
            reason: format!("query sqlite_ro: {e}"),
        })?;

    let lines: Vec<String> = rows.flatten().take(15).collect();
    if lines.is_empty() {
        Ok("(查询结果为空)".to_string())
    } else {
        Ok(lines.join("\n"))
    }
}

fn compact_http_body(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        // Baidu Baike LemmaCard JSON (`title` + `desc` + `abstract`)
        if let Some(abs) = val.get("abstract").and_then(|v| v.as_str()) {
            let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("词条");
            let desc = val.get("desc").and_then(|v| v.as_str()).unwrap_or("");
            let short_abs: String = abs.chars().take(420).collect();
            return if desc.is_empty() {
                format!("【百度百科 · {title}】{short_abs}")
            } else {
                format!("【百度百科 · {title}（{desc}）】{short_abs}")
            };
        }
        // Wikipedia REST summary JSON (`title` + `extract`)
        if let Some(extract) = val.get("extract").and_then(|v| v.as_str()) {
            let title = val
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("维基百科");
            let short_ext: String = extract.chars().take(420).collect();
            return format!("【维基百科 · {title}】{short_ext}");
        }
        // Baidu Realtime Hot Board JSON (`data.cards[0].content[0].content`)
        if let Some(items) = val
            .pointer("/data/cards/0/content/0/content")
            .and_then(|v| v.as_array())
        {
            let lines: Vec<String> = items
                .iter()
                .filter_map(|it| {
                    let word = it.get("word").and_then(|v| v.as_str())?;
                    let desc = it.get("desc").and_then(|v| v.as_str()).unwrap_or("");
                    if desc.is_empty() {
                        Some(word.to_string())
                    } else {
                        let d: String = desc.chars().take(48).collect();
                        Some(format!("{word} — {d}"))
                    }
                })
                .take(8)
                .enumerate()
                .map(|(i, s)| format!("{}. {s}", i + 1))
                .collect();
            if !lines.is_empty() {
                return format!("当前实时热搜 Top {}：\n{}", lines.len(), lines.join("\n"));
            }
        }
        // Compact formatting for common song/lyrics/list JSON payloads so 4B models read cleanly
        if let Some(arr) = val.get("results").and_then(|v| v.as_array()) {
            let lines: Vec<String> = arr
                .iter()
                .take(5)
                .enumerate()
                .filter_map(|(i, item)| {
                    let track = item.get("trackName").and_then(|v| v.as_str())?;
                    let artist = item
                        .get("artistName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("未知歌手");
                    let album = item
                        .get("collectionName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    Some(format!("{}. {} - {} 《{}》", i + 1, track, artist, album))
                })
                .collect();
            if !lines.is_empty() {
                return lines.join("\n");
            }
        }
        if let Some(arr) = val.as_array() {
            if let Some(first) = arr.iter().find(|it| {
                it.get("plainLyrics")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            }) {
                let title = first
                    .get("trackName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("歌词");
                let artist = first
                    .get("artistName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let lyrics: String = first
                    .get("plainLyrics")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(500)
                    .collect();
                return format!("《{title}》- {artist}\n{lyrics}");
            }
        }
    }
    trimmed.chars().take(500).collect()
}

async fn run_generic_http(tool: &ProviderToolDef, arg: &str) -> BrainToolStep {
    let effective_arg = if arg.trim().is_empty() {
        tool.default_arg.as_deref().unwrap_or("")
    } else {
        arg.trim()
    };
    let encoded = urlencoding(effective_arg);
    let mut urls = Vec::new();
    if let Some(ep) = &tool.endpoint {
        urls.push(ep.replace("{arg}", &encoded));
    }
    if let Some(fb) = &tool.fallback_endpoint {
        urls.push(fb.replace("{arg}", &encoded));
    }

    let client = match reqwest::Client::builder()
        .user_agent("LilycoDesk-Provider/1.0")
        .timeout(std::time::Duration::from_secs(8))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return BrainToolStep {
                tool: tool.name.clone(),
                action: "http".to_string(),
                ok: false,
                output_preview: e.to_string(),
            }
        }
    };

    let has_fallback = tool.fallback_endpoint.is_some()
        || (tool.sqlite_db.is_some() && tool.sqlite_query.is_some());
    let mut last_err = String::new();
    for url in &urls {
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.text().await.unwrap_or_default();
                let lower_head: String = body
                    .trim_start()
                    .chars()
                    .take(32)
                    .collect::<String>()
                    .to_ascii_lowercase();
                if has_fallback
                    && (lower_head.starts_with("<!doctype html") || lower_head.starts_with("<html"))
                {
                    last_err = format!("HTML SPA fallback from {url}, switching to fallback");
                    continue;
                }
                let preview = compact_http_body(&body);
                return BrainToolStep {
                    tool: tool.name.clone(),
                    action: format!("GET {url}"),
                    ok: true,
                    output_preview: if preview.is_empty() {
                        "(空响应)".to_string()
                    } else {
                        preview
                    },
                };
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                last_err = format!("{url} -> {e}");
            }
        }
    }

    // Declarative read-only SQLite fallback if configured in TOML (e.g., offline Moji shelf)
    if let (Some(db), Some(sql)) = (&tool.sqlite_db, &tool.sqlite_query) {
        if let Ok(out) = run_sqlite_ro_query(db, sql) {
            return BrainToolStep {
                tool: tool.name.clone(),
                action: format!("sqlite_ro({db})"),
                ok: true,
                output_preview: out,
            };
        }
    }

    BrainToolStep {
        tool: tool.name.clone(),
        action: urls.first().cloned().unwrap_or_else(|| "http".to_string()),
        ok: false,
        output_preview: if last_err.is_empty() {
            "请求失败".to_string()
        } else {
            last_err
        },
    }
}

async fn run_generic_cli(tool: &ProviderToolDef, arg: &str) -> BrainToolStep {
    let cmd_tpl = tool.command.as_deref().unwrap_or("");
    let effective_arg = if arg.trim().is_empty() {
        tool.default_arg.as_deref().unwrap_or("")
    } else {
        arg.trim()
    };
    let expanded = if cmd_tpl.contains("{arg}") {
        cmd_tpl.replace("{arg}", effective_arg)
    } else if effective_arg.is_empty() {
        cmd_tpl.to_string()
    } else {
        format!("{cmd_tpl} {effective_arg}")
    };

    let mut parts = expanded.split_whitespace();
    let Some(bin_name) = parts.next() else {
        return BrainToolStep {
            tool: tool.name.clone(),
            action: "cli".to_string(),
            ok: false,
            output_preview: "空 CLI 命令".to_string(),
        };
    };
    let Some(bin_path) = find_binary(bin_name) else {
        let msg = format!("本机未安装 CLI `{bin_name}`，安装后即可自动调用");
        return BrainToolStep {
            tool: tool.name.clone(),
            action: expanded,
            ok: false,
            output_preview: msg,
        };
    };
    let args: Vec<&str> = parts.collect();
    match Command::new(bin_path).args(&args).output().await {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let combined = if stdout.is_empty() { stderr } else { stdout };
            BrainToolStep {
                tool: tool.name.clone(),
                action: format!("{bin_name} {}", args.join(" ")),
                ok: out.status.success(),
                output_preview: combined.chars().take(500).collect(),
            }
        }
        Err(e) => BrainToolStep {
            tool: tool.name.clone(),
            action: expanded,
            ok: false,
            output_preview: format!("CLI 执行失败: {e}"),
        },
    }
}

fn find_image_in_dir(dir: &Path, page: i64) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    for ext in ["webp", "png", "jpg", "jpeg"] {
        let padded = dir.join(format!("{page:06}.{ext}"));
        if padded.is_file() {
            return Some(padded);
        }
        let plain = dir.join(format!("{page}.{ext}"));
        if plain.is_file() {
            return Some(plain);
        }
    }
    None
}

fn resolve_ocr_target_from_sqlite(
    tool: &ProviderToolDef,
    trimmed: &str,
) -> Option<(String, i64, i64, PathBuf)> {
    let (db_raw, dir_raw) = (tool.sqlite_db.as_deref()?, tool.image_dir.as_deref()?);
    let db_path = expand_tilde(db_raw);
    let base_dir = expand_tilde(dir_raw);
    if !db_path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let mut page_override: Option<i64> = None;
    let mut q_parts = Vec::new();
    for tok in trimmed.split_whitespace() {
        if let Ok(p) = tok
            .trim_start_matches(['p', 'P', '第'])
            .trim_end_matches('页')
            .parse::<i64>()
        {
            if p >= 1 {
                page_override = Some(p);
                continue;
            }
        }
        q_parts.push(tok);
    }
    let q = q_parts.join(" ").to_lowercase();
    let sql = tool.sqlite_query.as_deref().unwrap_or(
        "SELECT b.id, b.title, b.pages, COALESCE(p.page, 1)
         FROM books b LEFT JOIN progress p ON p.book = b.id
         ORDER BY COALESCE(p.updated_at, 0) DESC",
    );
    let mut stmt = conn.prepare(sql).ok()?;
    let entries: Vec<(String, String, i64, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .ok()?
        .flatten()
        .collect();
    let (book_id, title, total_pages, cur_page) = if q.is_empty() {
        entries.first().cloned()?
    } else {
        entries
            .iter()
            .find(|(id, title, _, _)| {
                id.to_lowercase().contains(&q) || title.to_lowercase().contains(&q)
            })
            .cloned()
            .or_else(|| entries.first().cloned())?
    };
    let page = page_override
        .unwrap_or(cur_page)
        .clamp(1, total_pages.max(1));
    let img = find_image_in_dir(&base_dir.join(&book_id), page)?;
    Some((title, page, total_pages, img))
}

async fn run_generic_ocr_image(tool: &ProviderToolDef, arg: &str) -> BrainToolStep {
    let trimmed = arg.trim();
    // 1. Direct local image file path
    let direct = expand_tilde(trimmed);
    if !trimmed.is_empty() && direct.is_file() {
        let mut step = run_local_ocr(&direct).await;
        step.tool = tool.name.clone();
        return step;
    }

    // 2. Declarative SQLite + image_dir lookup (Connection dropped before `.await` to stay Send)
    if let Some((title, page, total_pages, img)) = resolve_ocr_target_from_sqlite(tool, trimmed) {
        let ocr = run_local_ocr(&img).await;
        return BrainToolStep {
            tool: tool.name.clone(),
            action: format!("ocr_image(《{title}》 p.{page}/{total_pages})"),
            ok: ocr.ok,
            output_preview: format!(
                "《{title}》第 {page}/{total_pages} 页 OCR 识别内容：\n{}",
                ocr.output_preview
            ),
        };
    }

    BrainToolStep {
        tool: tool.name.clone(),
        action: format!("ocr_image({trimmed})"),
        ok: false,
        output_preview: "未找到可识别的图片页（请检查路径或本地阅读器缓存目录）".to_string(),
    }
}

/// Generic dispatcher for ANY declarative provider tool (zero hardcoded app branches).
pub async fn execute_provider_tool(tool: &ProviderToolDef, arg: &str) -> BrainToolStep {
    match tool.kind.as_str() {
        "http" => run_generic_http(tool, arg).await,
        "cli" => run_generic_cli(tool, arg).await,
        "sqlite_ro" => match (&tool.sqlite_db, &tool.sqlite_query) {
            (Some(db), Some(sql)) => match run_sqlite_ro_query(db, sql) {
                Ok(out) => BrainToolStep {
                    tool: tool.name.clone(),
                    action: format!("sqlite_ro({db})"),
                    ok: true,
                    output_preview: out,
                },
                Err(e) => BrainToolStep {
                    tool: tool.name.clone(),
                    action: format!("sqlite_ro({db})"),
                    ok: false,
                    output_preview: e.to_string(),
                },
            },
            _ => BrainToolStep {
                tool: tool.name.clone(),
                action: "sqlite_ro".to_string(),
                ok: false,
                output_preview: "sqlite_ro 工具缺少 sqlite_db 或 sqlite_query 配置".to_string(),
            },
        },
        "ocr_image" => run_generic_ocr_image(tool, arg).await,
        other => BrainToolStep {
            tool: tool.name.clone(),
            action: other.to_string(),
            ok: false,
            output_preview: format!("不支持的 provider 工具类型 `{other}`"),
        },
    }
}

/// Launch Colibri `bonsai-4b` on `127.0.0.1:8000` with low CPU/IO priority (`nice -n 19 ionice -c 3`)
/// so it NEVER interferes with daily desktop usage.
pub fn launch_colibri_bonsai() -> Result<String, DeskError> {
    let colibri_dir = std::env::var("COLIBRI_DIR")
        .map(PathBuf::from)
        .ok()
        .or_else(|| user_home_dir().map(|h| h.join("work").join("colibri")))
        .unwrap_or_else(|| PathBuf::from("../colibri"));

    let coli_bin = colibri_dir.join("c").join("coli");
    let model_dir = colibri_dir.join("models").join("bonsai-4b");
    if !coli_bin.is_file() || !model_dir.is_dir() {
        return Err(DeskError::SidecarUnavailable {
            tool: "colibri".to_string(),
            hint: format!(
                "未找到 Colibri 或 bonsai-4b 模型（期望路径：{}）",
                model_dir.display()
            ),
        });
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("nice")
        .args(["-n", "19", "ionice", "-c", "3"])
        .arg(&coli_bin)
        .args([
            "serve",
            "--model",
            model_dir.to_string_lossy().as_ref(),
            "--host",
            "127.0.0.1",
            "--port",
            "8000",
            "--model-id",
            "bonsai-4b",
            "--ctx",
            "4096",
            "--no-think",
        ])
        .current_dir(&colibri_dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();

    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let spawned = std::process::Command::new(&coli_bin)
        .args([
            "serve",
            "--model",
            model_dir.to_string_lossy().as_ref(),
            "--host",
            "127.0.0.1",
            "--port",
            "8000",
            "--model-id",
            "bonsai-4b",
            "--ctx",
            "4096",
            "--no-think",
        ])
        .current_dir(&colibri_dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();

    if spawned {
        Ok("http://127.0.0.1:8000/v1/chat/completions".to_string())
    } else {
        Err(DeskError::SidecarUnavailable {
            tool: "colibri".to_string(),
            hint: "启动 Colibri 进程失败".to_string(),
        })
    }
}

/// Stop Colibri cleanly to immediately release RAM when entering idle/sleep mode.
pub fn stop_colibri_server() -> Result<(), DeskError> {
    let colibri_dir = std::env::var("COLIBRI_DIR")
        .map(PathBuf::from)
        .ok()
        .or_else(|| user_home_dir().map(|h| h.join("work").join("colibri")))
        .unwrap_or_else(|| PathBuf::from("../colibri"));
    let coli_bin = colibri_dir.join("c").join("coli");
    if coli_bin.is_file() {
        let _ = std::process::Command::new(&coli_bin)
            .arg("stop")
            .current_dir(&colibri_dir)
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("pkill")
            .args(["-f", "coli serve.*bonsai-4b"])
            .output();
    }
    Ok(())
}

/// Build the unified Lilyco AI Ecosystem Manifest dynamically from `config/providers/*.toml`
/// + runtime SQLite `brain_tools`.
pub async fn build_unified_ai_manifest(store: &BrainStore) -> UnifiedAiManifest {
    let colibri_endpoint = "http://127.0.0.1:8000/v1/chat/completions".to_string();
    let embedded_llama_endpoint = "http://127.0.0.1:4897/v1/chat/completions".to_string();
    let colibri_online = check_minicpm_online(&colibri_endpoint).await;
    let embedded_llama_online = check_minicpm_online(&embedded_llama_endpoint).await;
    let active_engine = if colibri_online {
        "colibri:bonsai-4b".to_string()
    } else if embedded_llama_online {
        "embedded-llama:MiniCPM4-0.5B".to_string()
    } else {
        "offline".to_string()
    };

    UnifiedAiManifest {
        protocol: "lilyco-ai-manifest/v1".to_string(),
        app: "lilyco-desk".to_string(),
        active_engine,
        colibri_online,
        colibri_endpoint,
        embedded_llama_online,
        embedded_llama_endpoint,
        providers_dir: providers_dir().to_string_lossy().to_string(),
        providers: load_all_providers(),
        active_tools: store.list_installed_tools(),
    }
}

fn urlencoding(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}
