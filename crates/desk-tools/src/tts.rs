use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TtsStatus {
    pub zonos_online: bool,
    pub zonos_installed: bool,
    pub tts_endpoint: String,
    pub active_backend: String,
    pub architecture_note: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TtsSpeakRequest {
    pub text: String,
    pub voice: Option<String>,
    pub language: Option<String>,
    pub speed: Option<f32>,
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

fn zonos_ggml_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("ZONOS3_GGML_DIR") {
        return PathBuf::from(custom);
    }
    user_home_dir()
        .map(|h| h.join("work").join("ZONOS3-Mini").join("servers").join("ggml"))
        .unwrap_or_else(|| PathBuf::from("../ZONOS3-Mini/servers/ggml"))
}

pub fn default_tts_endpoint() -> String {
    std::env::var("TTS_API_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8001/v1/audio/speech".to_string())
}

async fn probe_tts_server(endpoint: &str) -> bool {
    let base = endpoint
        .split("/v1/")
        .next()
        .unwrap_or("http://127.0.0.1:8001")
        .trim_end_matches('/');
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(600))
        .build()
    else {
        return false;
    };
    for path in ["/health", "/v1/models", "/"] {
        if let Ok(resp) = client.get(format!("{base}{path}")).send().await {
            if resp.status().is_success() {
                return true;
            }
        }
    }
    false
}

pub async fn check_tts_status() -> TtsStatus {
    let endpoint = default_tts_endpoint();
    let dir = zonos_ggml_dir();
    let bin = dir.join("build").join("zonos3-server");
    let model = dir.join("gguf").join("backbone-ptq.gguf");
    let zonos_installed = bin.is_file() && model.is_file();
    let zonos_online = probe_tts_server(&endpoint).await;

    let active_backend = if zonos_online {
        "zonos3-mini:0.1B-MoE-ggml".to_string()
    } else {
        "web-speech-fallback".to_string()
    };

    TtsStatus {
        zonos_online,
        zonos_installed,
        tts_endpoint: endpoint,
        active_backend,
        architecture_note:
            "Colibri 分层理念复刻到 TTS：ZONOS3-Mini Top-2/64 稀疏 MoE (0.1B 激活) + Gated DeltaNet + 0.66GB GGUF mmap + nice -n 19 零干扰低优先级"
                .to_string(),
    }
}

/// Synthesize speech via local ZONOS3-Mini (`servers/ggml` :8001) or any OpenAI-compatible
/// `/v1/audio/speech` server. Returns `(content_type, audio_bytes)`.
pub async fn synthesize_tts_audio(req: &TtsSpeakRequest) -> Result<(String, Vec<u8>), DeskError> {
    let clean = req.text.trim();
    if clean.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "text".to_string(),
            reason: "朗读文本不能为空".to_string(),
        });
    }
    let endpoint = default_tts_endpoint();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: endpoint.clone(),
            reason: e.to_string(),
        })?;

    let body = serde_json::json!({
        "model": "zonos3-mini",
        "input": clean.chars().take(400).collect::<String>(),
        "voice": req.voice.as_deref().unwrap_or("amiya"),
        "language": req.language.as_deref().unwrap_or("zh"),
        "speed": req.speed.unwrap_or(1.0),
        "response_format": "wav"
    });

    let resp = client
        .post(&endpoint)
        .json(&body)
        .send()
        .await
        .map_err(|e| DeskError::SidecarUnavailable {
            tool: "zonos3-tts".to_string(),
            hint: format!("本地 TTS 服务未启动（{endpoint}），前端将无缝降级浏览器语音: {e}"),
        })?;

    if !resp.status().is_success() {
        return Err(DeskError::SidecarUnavailable {
            tool: "zonos3-tts".to_string(),
            hint: format!("TTS 服务返回 HTTP {}", resp.status()),
        });
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/wav")
        .to_string();
    let bytes = resp.bytes().await.map_err(|e| DeskError::Storage {
        reason: format!("read tts audio bytes: {e}"),
    })?;
    Ok((content_type, bytes.to_vec()))
}

/// Launch `zonos3-server` with Colibri-style zero-interference scheduling
/// (`nice -n 19 ionice -c 3` + GGUF mmap on 127.0.0.1:8001).
pub fn launch_zonos3_low_priority() -> Result<String, DeskError> {
    let dir = zonos_ggml_dir();
    let bin = dir.join("build").join("zonos3-server");
    let model = dir.join("gguf").join("backbone-ptq.gguf");
    if !bin.is_file() || !model.is_file() {
        return Err(DeskError::SidecarUnavailable {
            tool: "zonos3-server".to_string(),
            hint: format!(
                "未检测到 ZONOS3-Mini GGML 产物（期望：{} 与 {}），请参考 docs/COLIBRI-TTS-ARCHITECTURE.md 一键构建",
                bin.display(),
                model.display()
            ),
        });
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("nice")
        .args(["-n", "19", "ionice", "-c", "3"])
        .arg(&bin)
        .args([
            model.to_string_lossy().as_ref(),
            "--host",
            "127.0.0.1",
            "--port",
            "8001",
        ])
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();

    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let spawned = std::process::Command::new(&bin)
        .args([
            model.to_string_lossy().as_ref(),
            "--host",
            "127.0.0.1",
            "--port",
            "8001",
        ])
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();

    if spawned {
        Ok("http://127.0.0.1:8001/v1/audio/speech".to_string())
    } else {
        Err(DeskError::SidecarUnavailable {
            tool: "zonos3-server".to_string(),
            hint: "启动 zonos3-server 失败".to_string(),
        })
    }
}

/// Stop `zonos3-server` cleanly to immediately release RAM.
pub fn stop_zonos3_server() -> Result<(), DeskError> {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("pkill")
            .args(["-f", "zonos3-server"])
            .output();
    }
    Ok(())
}
