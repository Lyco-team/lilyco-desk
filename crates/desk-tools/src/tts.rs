use crate::arknights::cache_root as ark_cache_root;
use crate::sherpa::{
    api, decode_wav, encode_wav, kokoro_engine, normalize_zh_text, resample_linear,
    runtime_available, sensevoice_engine, split_chunks, zipvoice_engine, AsrEngine, TtsEngine,
};
use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use utoipa::ToSchema;

/// Colibri-style low-priority offload for CPU-heavy ONNX inference.
async fn run_blocking<T, F>(f: F) -> Result<T, DeskError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| DeskError::Storage {
            reason: format!("inference task join failed: {e}"),
        })?
        .map_err(|reason| DeskError::SidecarUnavailable {
            tool: "sherpa-onnx".to_string(),
            hint: reason,
        })
}

// ────────────────────────────────────────────────────────────────────────────
// Model / workspace path resolution
// ────────────────────────────────────────────────────────────────────────────

fn user_home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

/// `~/work/lilyco-tts/models` (preferred) or `~/tts-lab/models` (lab on this machine).
pub fn model_root() -> PathBuf {
    if let Ok(custom) = std::env::var("LYLI_TTS_MODEL_DIR") {
        return PathBuf::from(custom);
    }
    let home = user_home_dir().unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        home.join("work/lilyco-tts/models"),
        home.join("tts-lab/models"),
        PathBuf::from("local_models/tts"),
    ];
    for dir in &candidates {
        if dir.join("kokoro-multi-lang-v1_1").is_dir() {
            return dir.clone();
        }
    }
    candidates[0].clone()
}

pub fn kokoro_dir() -> PathBuf {
    model_root().join("kokoro-multi-lang-v1_1")
}

pub fn zipvoice_dir() -> PathBuf {
    let root = model_root();
    let distill = root.join("sherpa-onnx-zipvoice-distill-int8-zh-en-emilia");
    if distill.join("vocos_24khz.onnx").is_file() {
        return distill;
    }
    let full = root.join("sherpa-onnx-zipvoice-zh-en-emilia");
    if full.join("vocos_24khz.onnx").is_file() {
        return full;
    }
    distill
}

pub fn sensevoice_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("SENSEVOICE_MODEL_DIR") {
        return PathBuf::from(custom);
    }
    let home = user_home_dir().unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        home.join(".dsh/speech-to-text/sensevoice/models/sensevoice-onnx"),
        home.join("work/lilyco-tts/models/sensevoice-onnx"),
        PathBuf::from("local_models/sensevoice-onnx"),
    ];
    for dir in &candidates {
        if dir.join("model.int8.onnx").is_file() {
            return dir.clone();
        }
    }
    candidates[0].clone()
}

pub fn kokoro_installed() -> bool {
    let d = kokoro_dir();
    d.join("model.onnx").is_file() && d.join("voices.bin").is_file()
}

pub fn zipvoice_installed() -> bool {
    let d = zipvoice_dir();
    d.join("encoder.int8.onnx").is_file()
        && d.join("decoder.int8.onnx").is_file()
        && d.join("vocos_24khz.onnx").is_file()
}

pub fn sensevoice_installed() -> bool {
    let d = sensevoice_dir();
    d.join("model.int8.onnx").is_file() && d.join("tokens.txt").is_file()
}

pub fn zonos_ggml_dir() -> PathBuf {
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
        .timeout(Duration::from_millis(600))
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

// ────────────────────────────────────────────────────────────────────────────
// Public DTOs
// ────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TtsStatus {
    pub zonos_online: bool,
    pub zonos_installed: bool,
    pub tts_endpoint: String,
    pub active_backend: String,
    pub architecture_note: String,
    /// In-process sherpa-onnx C API available via dlopen (zero Python runtime).
    pub local_runtime_available: bool,
    pub local_tts_installed: bool,
    pub local_tts_model: String,
    pub local_tts_voices: i32,
    pub zipvoice_installed: bool,
    pub zipvoice_model: String,
    pub asr_installed: bool,
    pub asr_model: String,
    pub reference_char_id: Option<String>,
    pub reference_clips: usize,
    pub reference_source: Option<String>,
    pub norm_rules: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TtsSpeakRequest {
    pub text: String,
    pub voice: Option<String>,
    pub language: Option<String>,
    pub speed: Option<f32>,
    /// `auto` (default), `kokoro`, `zipvoice`, `zonos`, `browser`.
    pub backend: Option<String>,
    /// 0..=102 Kokoro speaker id (`zf_001`=3, `zf_002`=50, `zm_009`=58).
    pub sid: Option<i32>,
    /// Operator char_id whose cached Arknights CN voice clips are used for ZipVoice cloning.
    pub char_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReferenceSampleInfo {
    pub char_id: String,
    pub clip: String,
    pub url: String,
    pub local_path: String,
    pub size_bytes: u64,
    pub duration_secs: f32,
    pub transcript: String,
    pub language: String,
    pub learned_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReferenceStatus {
    pub char_id: Option<String>,
    pub clips: Vec<ReferenceSampleInfo>,
    pub active_reference: Option<String>,
    pub reference_text: String,
    pub source: String,
    pub source_url_template: String,
    pub supported_languages: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LearnVoiceRequest {
    pub char_id: String,
    /// `cn` (default), `jp`, `en`, `kr`.
    pub lang: Option<String>,
    /// 1-based clip numbers (cn_001..cn_xxx); default discovers 1..30.
    pub clips: Option<Vec<u32>>,
    /// Max clips to keep (default 8, 1..=24).
    pub limit: Option<u32>,
    /// Override reference transcript (if omitted, auto-transcribed by SenseVoice).
    pub transcript: Option<String>,
    /// Skip ASR auto-transcription (for unit/offline tests).
    pub skip_asr: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LearnVoiceResp {
    pub ok: bool,
    pub char_id: String,
    pub lang: String,
    pub downloaded: usize,
    pub transcribed: usize,
    pub skipped: usize,
    pub active_reference: Option<String>,
    pub reference_text: String,
    pub clips: Vec<ReferenceSampleInfo>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TtsSpeakMeta {
    pub backend: String,
    pub voice: String,
    pub text_normalized: String,
    pub sample_rate: u32,
    pub duration_secs: f32,
    pub wall_secs: f32,
    pub rtf: f32,
    pub audio_base64: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AsrTranscribeRequest {
    /// Base64-encoded 16-bit PCM WAV audio (mono/stereo).
    pub wav_base64: String,
    /// `zh` (default), `auto`, `yue`, `en`, `ja`, `ko`.
    pub language: Option<String>,
    pub filename: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AsrUrlRequest {
    pub url: String,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AsrTranscript {
    pub text: String,
    pub language: String,
    pub emotion: String,
    pub event: String,
    pub duration_secs: f32,
    pub wall_secs: f32,
    pub rtf: f32,
    pub model: String,
}

// ────────────────────────────────────────────────────────────────────────────
// Arknights CN voice reference cache & auto-learn (ASR auto-transcription)
// ────────────────────────────────────────────────────────────────────────────

const PRTS_VOICE_BASE: &str = "https://torappu.prts.wiki/assets/audio/voice_{lang}/{char_id}/{lang}_{num:03}.mp3";
const ARK_VOICE_LANGS: &[&str] = &["cn", "jp", "en", "kr"];

pub fn voices_cache_root(char_id: &str) -> PathBuf {
    ark_cache_root().join(char_id).join("voices")
}

pub fn normalize_lang(lang: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "jp" | "ja" | "japanese" => "jp".to_string(),
        "en" | "english" => "en".to_string(),
        "kr" | "ko" | "korean" => "kr".to_string(),
        _ => "cn".to_string(),
    }
}

pub fn voice_url(char_id: &str, lang: &str, clip_num: u32) -> String {
    PRTS_VOICE_BASE
        .replace("{lang}", lang)
        .replace("{char_id}", char_id)
        .replace("{num:03}", &format!("{clip_num:03}"))
}

fn safe_char_id(char_id: &str) -> bool {
    !char_id.is_empty()
        && char_id.len() <= 64
        && char_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Learn (= download + ASR transcribe) Arknights voice clips for one operator into
/// `local_ark_cache/<char_id>/voices/<lang>/` and persist `reference.json`.
pub async fn learn_voice_reference(req: &LearnVoiceRequest) -> Result<LearnVoiceResp, DeskError> {
    let char_id = req.char_id.trim();
    if !safe_char_id(char_id) {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: "char_id 仅允许字母、数字、下划线、连字符".to_string(),
        });
    }
    let lang = normalize_lang(req.lang.as_deref().unwrap_or("cn"));
    if !ARK_VOICE_LANGS.contains(&lang.as_str()) {
        return Err(DeskError::InvalidInput {
            field: "lang".to_string(),
            reason: "lang 仅支持 cn/jp/en/kr".to_string(),
        });
    }
    let limit = req.limit.unwrap_or(8).clamp(1, 24);
    let explicit_clips = req.clips.as_ref().filter(|c| !c.is_empty());
    let skip_asr = req.skip_asr.unwrap_or(false);
    if !skip_asr && !sensevoice_installed() {
        return Err(DeskError::SidecarUnavailable {
            tool: "sensevoice-asr".to_string(),
            hint: format!(
                "未找到 SenseVoice 模型（期望 {}），请检查 SENSEVOICE_MODEL_DIR",
                sensevoice_dir().display()
            ),
        });
    }
    if !runtime_available() {
        return Err(DeskError::SidecarUnavailable {
            tool: "sherpa-onnx".to_string(),
            hint: "未找到 libsherpa-onnx-c-api.so（可设置 SHERPA_ONNX_LIB）".to_string(),
        });
    }

    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-VoiceLearn/1.0")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: "torappu.prts.wiki".to_string(),
            reason: e.to_string(),
        })?;

    let base_dir = voices_cache_root(char_id).join(&lang);
    std::fs::create_dir_all(&base_dir).map_err(|e| DeskError::Storage {
        reason: format!("create voice cache dir: {e}"),
    })?;

    let candidate_nums: Vec<u32> = match explicit_clips {
        Some(clips) => clips.iter().copied().take(limit as usize).collect(),
        None => (1..=30).collect(),
    };

    let mut downloaded = 0usize;
    let mut transcribed = 0usize;
    let mut skipped = 0usize;
    let mut infos: Vec<ReferenceSampleInfo> = Vec::new();
    let mut first_manual_transcript: Option<String> = None;

    for num in candidate_nums {
        if infos.len() >= limit as usize {
            break;
        }
        let clip_id = format!("{lang}_{num:03}");
        let url = voice_url(char_id, &lang, num);
        let mp3_path = base_dir.join(format!("{clip_id}.mp3"));
        let wav_path = base_dir.join(format!("{clip_id}.wav"));

        let bytes = if mp3_path.is_file() {
            match std::fs::read(&mp3_path) {
                Ok(b) if !b.is_empty() => b,
                _ => continue,
            }
        } else {
            match client.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                    Ok(b) if !b.is_empty() => {
                        // Reject HTML error pages masquerading as 200.
                        if b.starts_with(b"<") {
                            skipped += 1;
                            continue;
                        }
                        if let Err(e) = std::fs::write(&mp3_path, &b) {
                            return Err(DeskError::Storage {
                                reason: format!("write {}: {e}", mp3_path.display()),
                            });
                        }
                        downloaded += 1;
                        b.to_vec()
                    }
                    _ => {
                        skipped += 1;
                        continue;
                    }
                },
                _ => {
                    skipped += 1;
                    continue;
                }
            }
        };

        // Decode MP3 → 16k mono WAV via ffmpeg (or reuse existing wav).
        let (samples, _sample_rate, duration_secs) = match ensure_16k_wav(&mp3_path, &wav_path).await
        {
            Ok(v) => v,
            Err(_) => {
                let _ = std::fs::remove_file(&mp3_path);
                skipped += 1;
                continue;
            }
        };
        if samples.is_empty() || duration_secs < 0.4 {
            skipped += 1;
            continue;
        }

        let transcript = if let Some(manual) = req.transcript.clone().filter(|t| !t.trim().is_empty())
        {
            first_manual_transcript.get_or_insert_with(|| manual.clone());
            manual
        } else if skip_asr {
            String::new()
        } else {
            let samples_for_asr = samples.clone();
            let lang_hint = if lang == "cn" { "zh" } else { "auto" };
            let text = run_blocking(move || {
                let engine: Arc<AsrEngine> = sensevoice_engine(&sensevoice_dir(), lang_hint)?;
                let (text, _, _, _) = engine.transcribe_16k(&samples_for_asr)?;
                Ok(text)
            })
            .await
            .unwrap_or_default();
            if !text.is_empty() {
                transcribed += 1;
            }
            text
        };

        let learned_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        infos.push(ReferenceSampleInfo {
            char_id: char_id.to_string(),
            clip: clip_id,
            url,
            local_path: wav_path.to_string_lossy().to_string(),
            size_bytes: bytes.len() as u64,
            duration_secs,
            transcript,
            language: lang.clone(),
            learned_at_unix: learned_at,
        });
    }

    if infos.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: format!("未能获取 {char_id} 的 {lang} 语音样本（请确认角色 ID，如 char_002_amiya）"),
        });
    }

    // Prefer the first usable reference: 2.0..=10.0s and non-empty transcript.
    let active = infos
        .iter()
        .find(|c| (2.0..=10.0).contains(&c.duration_secs) && !c.transcript.trim().is_empty())
        .or_else(|| infos.iter().find(|c| !c.transcript.trim().is_empty()))
        .or_else(|| infos.first())
        .cloned();

    let status = ReferenceStatus {
        char_id: Some(char_id.to_string()),
        clips: infos.clone(),
        active_reference: active.as_ref().map(|c| c.local_path.clone()),
        reference_text: active
            .as_ref()
            .map(|c| c.transcript.clone())
            .or_else(|| first_manual_transcript.clone())
            .unwrap_or_default(),
        source: "PRTS Wiki (torappu.prts.wiki) 官方语音资源 · 仅本地学习不随发行包分发".to_string(),
        source_url_template: PRTS_VOICE_BASE.to_string(),
        supported_languages: ARK_VOICE_LANGS.iter().map(|s| s.to_string()).collect(),
    };
    let json_path = voices_cache_root(char_id).join(format!("reference_{lang}.json"));
    if let Ok(json) = serde_json::to_string_pretty(&status) {
        let _ = std::fs::write(json_path, json);
    }

    Ok(LearnVoiceResp {
        ok: true,
        char_id: char_id.to_string(),
        lang,
        downloaded,
        transcribed,
        skipped,
        active_reference: status.active_reference,
        reference_text: status.reference_text,
        clips: infos,
    })
}

async fn ensure_16k_wav(
    mp3_path: &Path,
    wav_path: &Path,
) -> Result<(Vec<f32>, u32, f32), String> {
    if !wav_path.is_file() {
        let status = tokio::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(mp3_path)
            .args(["-ar", "16000", "-ac", "1"])
            .arg(wav_path)
            .output()
            .await
            .map_err(|e| format!("spawn ffmpeg: {e}"))?;
        if !status.status.success() {
            return Err(format!(
                "ffmpeg decode failed: {}",
                String::from_utf8_lossy(&status.stderr)
            ));
        }
    }
    let bytes = std::fs::read(wav_path).map_err(|e| format!("read wav: {e}"))?;
    let (samples, sr) = decode_wav(&bytes)?;
    let duration = samples.len() as f32 / sr.max(1) as f32;
    Ok((samples, sr, duration))
}

/// Load cached voice reference status for an operator (latest learned language or cn).
pub fn reference_status(char_id: Option<&str>) -> ReferenceStatus {
    let cid = char_id
        .map(|s| s.to_string())
        .or_else(|| std::env::var("LYLI_TTS_CHAR_ID").ok())
        .unwrap_or_else(|| "char_002_amiya".to_string());
    if !safe_char_id(&cid) {
        return empty_reference_status(None);
    }
    let root = voices_cache_root(&cid);
    for lang in ARK_VOICE_LANGS {
        let path = root.join(format!("reference_{lang}.json"));
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut st) = serde_json::from_str::<ReferenceStatus>(&text) {
                st.char_id = Some(cid.clone());
                return st;
            }
        }
    }
    empty_reference_status(Some(cid))
}

fn empty_reference_status(char_id: Option<String>) -> ReferenceStatus {
    ReferenceStatus {
        char_id,
        clips: Vec::new(),
        active_reference: None,
        reference_text: String::new(),
        source: "PRTS Wiki (torappu.prts.wiki) 官方语音资源 · 仅本地学习不随发行包分发".to_string(),
        source_url_template: PRTS_VOICE_BASE.to_string(),
        supported_languages: ARK_VOICE_LANGS.iter().map(|s| s.to_string()).collect(),
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Status
// ────────────────────────────────────────────────────────────────────────────

pub async fn check_tts_status() -> TtsStatus {
    let endpoint = default_tts_endpoint();
    let dir = zonos_ggml_dir();
    let bin = dir.join("build").join("zonos3-server");
    let model = dir.join("gguf").join("backbone-ptq.gguf");
    let zonos_installed = bin.is_file() && model.is_file();
    let zonos_online = probe_tts_server(&endpoint).await;

    let local_runtime_available = runtime_available();
    let local_tts_installed = kokoro_installed();
    let zip_installed = zipvoice_installed();
    let asr_installed = sensevoice_installed();
    let ref_status = reference_status(None);

    let active_backend = if zonos_online {
        "zonos3-mini:0.1B-MoE-ggml".to_string()
    } else if local_runtime_available && local_tts_installed {
        "sherpa-kokoro-82m-v1.1-zh(in-process)".to_string()
    } else if local_runtime_available && zip_installed {
        "sherpa-zipvoice-distill-int8(in-process)".to_string()
    } else {
        "web-speech-fallback".to_string()
    };

    TtsStatus {
        zonos_online,
        zonos_installed,
        tts_endpoint: endpoint,
        active_backend,
        architecture_note: format!(
            "Colibri 端侧语音栈：纯 Rust 经 dlopen 进程内直调 sherpa-onnx C API（零 Python 运行时）；Kokoro-82M 中文 {} 音色 + number-zh FST 数字规范化 + nice 19 低优先级；ZipVoice 零样本克隆；SenseVoice int8 ASR 自动转写方舟语音参考",
            kokoro_engine(&kokoro_dir())
                .map(|e| e.num_speakers.max(0))
                .unwrap_or(0)
        ),
        local_runtime_available,
        local_tts_installed,
        local_tts_model: kokoro_dir().to_string_lossy().to_string(),
        local_tts_voices: kokoro_engine(&kokoro_dir())
            .map(|e| e.num_speakers)
            .unwrap_or(0),
        zipvoice_installed: zip_installed,
        zipvoice_model: zipvoice_dir().to_string_lossy().to_string(),
        asr_installed,
        asr_model: sensevoice_dir().to_string_lossy().to_string(),
        reference_char_id: ref_status.char_id.clone(),
        reference_clips: ref_status.clips.len(),
        reference_source: ref_status.active_reference.clone(),
        norm_rules: vec![
            "年份逐位读 (2026年 → 二零二六年)".to_string(),
            "ISO 日期 (2025-06-18 → 二零二五年六月十八日)".to_string(),
            "时间 (2点30分 → 二点三十分)".to_string(),
            "小数 (3.5 → 三点五) / 百分数 / 长号码逐位读".to_string(),
            "符号 (℃ → 摄氏度, *`#>~ 过滤)".to_string(),
        ],
    }
}

/// Pick a Kokoro sid from a name (or Chinese voice label). Default: zf_002 (sid 50).
pub fn resolve_kokoro_sid(voice: Option<&str>) -> i32 {
    let raw = voice.unwrap_or("amiya").trim().to_ascii_lowercase();
    if let Ok(v) = raw.parse::<i32>() {
        return v.clamp(0, 102);
    }
    match raw.as_str() {
        "amiya" | "阿米娅" | "zf_002" => 50,
        "default" | "zf_001" => 3,
        "zf_003" => 4,
        "zf_004" => 5,
        "zf_005" => 6,
        "zf_006" => 7,
        "zf_007" => 8,
        "zf_008" => 9,
        "zf_017" => 10,
        "zf_018" => 11,
        "zf_019" => 12,
        "zf_021" => 13,
        "zf_022" => 14,
        "zf_023" => 15,
        "zf_024" => 16,
        "zf_026" => 17,
        "zf_027" => 18,
        "zf_028" => 19,
        "zf_032" => 20,
        "zf_036" => 21,
        "zf_038" => 22,
        "zf_039" => 23,
        "zf_040" => 24,
        "zf_042" => 25,
        "zf_043" => 26,
        "zf_044" => 27,
        "zf_046" => 28,
        "zf_047" => 29,
        "zf_048" => 30,
        "zf_049" => 31,
        "zf_051" => 32,
        "zf_059" => 33,
        "zf_060" => 34,
        "zf_067" => 35,
        "zf_070" => 36,
        "zf_071" => 37,
        "zf_072" => 38,
        "zf_073" => 39,
        "zf_074" => 40,
        "zf_075" => 41,
        "zf_076" => 42,
        "zf_077" => 43,
        "zf_078" => 44,
        "zf_079" => 45,
        "zf_083" => 46,
        "zf_084" => 47,
        "zf_085" => 48,
        "zf_086" => 49,
        "zf_087" => 51,
        "zf_088" => 52,
        "zf_090" => 53,
        "zf_092" => 54,
        "zf_093" => 55,
        "zf_094" => 56,
        "zf_099" => 57,
        "zm_009" => 58,
        "zm_010" => 59,
        "zm_011" => 60,
        "zm_012" => 61,
        "zm_013" => 62,
        "zm_014" => 63,
        "zm_015" => 64,
        "zm_016" => 65,
        "zm_020" => 66,
        "zm_025" => 67,
        "zm_029" => 68,
        "zm_030" => 69,
        "zm_031" => 70,
        "zm_033" => 71,
        "zm_034" => 72,
        "zm_035" => 73,
        "zm_037" => 74,
        "zm_041" => 75,
        "zm_045" => 76,
        "zm_050" => 77,
        "zm_052" => 78,
        "zm_053" => 79,
        "zm_054" => 80,
        "zm_055" => 81,
        "zm_056" => 82,
        "zm_057" => 83,
        "zm_058" => 84,
        "zm_061" => 85,
        "zm_062" => 86,
        "zm_063" => 87,
        "zm_064" => 88,
        "zm_065" => 89,
        "zm_066" => 90,
        "zm_068" => 91,
        "zm_069" => 92,
        "zm_080" => 93,
        "zm_081" => 94,
        "zm_082" => 95,
        "zm_089" => 96,
        "zm_091" => 97,
        "zm_095" => 98,
        "zm_096" => 99,
        "zm_097" => 100,
        "zm_098" => 101,
        "zm_100" => 102,
        _ => 50,
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Synthesis: local in-process Kokoro/ZipVoice → ZONOS3 HTTP → error (frontend browser fallback)
// ────────────────────────────────────────────────────────────────────────────

fn error_from_kokoro(dir: &Path, reason: String) -> DeskError {
    DeskError::SidecarUnavailable {
        tool: "sherpa-kokoro".to_string(),
        hint: format!("Kokoro 模型不可用（{}）: {reason}", dir.display()),
    }
}

/// Synthesize speech via:
/// 1. `backend=kokoro` / auto with local sherpa-onnx Kokoro-82M v1.1-zh (in-process),
/// 2. `backend=zipvoice` / auto when `char_id` has cached Arknights reference clips,
/// 3. `backend=zonos` or any OpenAI-compatible `/v1/audio/speech` server,
/// 4. returns `SidecarUnavailable` so frontend falls back to Web Speech API.
pub async fn synthesize_tts_audio(req: &TtsSpeakRequest) -> Result<(String, Vec<u8>), DeskError> {
    let clean = req.text.trim();
    if clean.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "text".to_string(),
            reason: "朗读文本不能为空".to_string(),
        });
    }
    let truncated: String = clean.chars().take(400).collect();
    let backend = req
        .backend
        .as_deref()
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase();

    if matches!(backend.as_str(), "auto" | "local" | "kokoro" | "zipvoice") {
        let lang = req.language.as_deref().unwrap_or("zh");
        let norm = normalize_zh_text(&truncated);
        let speed = req.speed.unwrap_or(1.0).clamp(0.5, 2.0);

        if backend == "zipvoice" {
            let char_id = req.char_id.clone().unwrap_or_default();
            return synthesize_zipvoice(&norm, &char_id, req.voice.clone(), speed).await;
        }
        if backend == "kokoro" || !zipvoice_installed() || req.char_id.is_none() {
            if runtime_available() && kokoro_installed() && lang.starts_with("zh") {
                let dir = kokoro_dir();
                let sid = resolve_kokoro_sid(req.voice.as_deref());
                let norm_for_worker = norm.clone();
                let audio = run_blocking(move || {
                    let engine: Arc<TtsEngine> = kokoro_engine(&dir)?;
                    // Kokoro with rule_fsts (number-zh.fst) already handles digits; pass the
                    // normalized text because the FST also covers dates and phone numbers.
                    let chunks = split_chunks(&norm_for_worker, 80);
                    let mut all_samples: Vec<f32> = Vec::new();
                    let mut sr = engine.sample_rate;
                    for chunk in chunks {
                        let (mut s, chunk_sr) = engine.generate_simple(&chunk, sid, speed)?;
                        sr = chunk_sr;
                        all_samples.append(&mut s);
                    }
                    Ok((encode_wav(&all_samples, sr), sr, all_samples.len() as f32 / sr as f32))
                })
                .await;
                match audio {
                    Ok((wav, _sr, _dur)) => return Ok(("audio/wav".to_string(), wav)),
                    Err(e) if backend == "kokoro" => return Err(e),
                    Err(_) => { /* fall through */ }
                }
            } else if backend == "kokoro" {
                return Err(error_from_kokoro(
                    &kokoro_dir(),
                    "Kokoro 未安装或本地 sherpa-onnx 运行时不可用".to_string(),
                ));
            }
        }
        if backend == "auto" {
            if let Some(char_id) = req.char_id.as_deref().filter(|s| !s.is_empty()) {
                if zipvoice_installed() && reference_status(Some(char_id)).active_reference.is_some()
                {
                    if let Ok(result) =
                        synthesize_zipvoice(&norm, char_id, req.voice.clone(), speed).await
                    {
                        return Ok(result);
                    }
                }
            }
        }
    }

    if matches!(backend.as_str(), "auto" | "zonos") {
        if let Ok(result) = synthesize_via_http(&truncated, req).await {
            return Ok(result);
        }
        if backend == "zonos" {
            return synthesize_via_http(&truncated, req).await;
        }
    }

    Err(DeskError::SidecarUnavailable {
        tool: "tts".to_string(),
        hint: format!(
            "本地神经 TTS 不可用（runtime={}, kokoro={}, zipvoice={}），前端将降级浏览器语音",
            runtime_available(),
            kokoro_installed(),
            zipvoice_installed(),
        ),
    })
}

async fn synthesize_via_http(
    text: &str,
    req: &TtsSpeakRequest,
) -> Result<(String, Vec<u8>), DeskError> {
    let endpoint = default_tts_endpoint();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: endpoint.clone(),
            reason: e.to_string(),
        })?;

    let body = serde_json::json!({
        "model": "zonos3-mini",
        "input": text,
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

/// Zero-shot ZipVoice cloning using learned Arknights clips; splits by sentence and normalizes
/// digits in Rust beforehand (ZipVoice is fragile on long multi-clause text and drops digits).
async fn synthesize_zipvoice(
    norm_text: &str,
    char_id: &str,
    _voice: Option<String>,
    speed: f32,
) -> Result<(String, Vec<u8>), DeskError> {
    if !runtime_available() || !zipvoice_installed() {
        return Err(DeskError::SidecarUnavailable {
            tool: "sherpa-zipvoice".to_string(),
            hint: format!(
                "ZipVoice 未安装（期望 {}），请从 k2-fsa/sherpa-onnx tts-models 下载 distill-int8 模型",
                zipvoice_dir().display()
            ),
        });
    }
    let status = reference_status(Some(char_id));
    let (Some(active), Some(ref_text)) = (
        status.active_reference.clone(),
        (!status.reference_text.trim().is_empty()).then(|| status.reference_text.clone()),
    ) else {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: format!("干员 {char_id} 尚无已学习的语音参考，请先 POST /api/tts/reference/learn"),
        });
    };
    let wav_bytes = std::fs::read(&active).map_err(|e| DeskError::Storage {
        reason: format!("read reference wav {}: {e}", active),
    })?;
    let (mut ref_samples, ref_sr) = decode_wav(&wav_bytes).map_err(|reason| DeskError::Storage {
        reason: format!("decode reference wav {}: {reason}", active),
    })?;
    if ref_sr != 16000 {
        ref_samples = resample_linear(&ref_samples, ref_sr, 16000);
    }
    let dir = zipvoice_dir();
    let text = norm_text.to_string();
    let chunks = split_chunks(&text, 48);
    run_blocking(move || {
        let engine: Arc<TtsEngine> = zipvoice_engine(&dir)?;
        let mut all: Vec<f32> = Vec::new();
        let mut sr = engine.sample_rate;
        for chunk in chunks {
            // Shorter 4-step flow matching for interactive latency (RTF ~0.3-0.7 CPU).
            let (mut samples, c_sr) =
                engine.generate_zip(&chunk, &ref_text, &ref_samples, 16000, speed, 4)?;
            sr = c_sr;
            all.append(&mut samples);
            // 180ms breathing gap between sentences.
            let gap = (sr as f32 * 0.18) as usize;
            all.extend(std::iter::repeat_n(0.0f32, gap));
        }
        Ok((encode_wav(&all, sr), sr, all.len() as f32 / sr as f32))
    })
    .await
    .map(|(wav, _sr, _dur)| ("audio/wav".to_string(), wav))
}

/// Synthesize and return JSON metadata + base64 WAV (for UI telemetry / latency checks).
pub async fn synthesize_tts_with_meta(req: &TtsSpeakRequest) -> Result<TtsSpeakMeta, DeskError> {
    let started = std::time::Instant::now();
    let clean = req.text.trim();
    if clean.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "text".to_string(),
            reason: "朗读文本不能为空".to_string(),
        });
    }
    let norm = normalize_zh_text(clean);
    let (ct, bytes) = synthesize_tts_audio(req).await?;
    let wall = started.elapsed().as_secs_f32();
    let (sample_rate, duration_secs) = if ct.contains("wav") {
        match decode_wav(&bytes) {
            Ok((samples, sr)) => (sr, samples.len() as f32 / sr.max(1) as f32),
            Err(_) => (0, 0.0),
        }
    } else {
        (0, 0.0)
    };
    let rtf = if duration_secs > 0.0 {
        wall / duration_secs
    } else {
        0.0
    };
    use base64::Engine as _;
    Ok(TtsSpeakMeta {
        backend: req.backend.clone().unwrap_or_else(|| "auto".to_string()),
        voice: req
            .voice
            .clone()
            .unwrap_or_else(|| format!("kokoro:sid={}", resolve_kokoro_sid(req.voice.as_deref()))),
        text_normalized: norm,
        sample_rate,
        duration_secs,
        wall_secs: wall,
        rtf,
        audio_base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
    })
}

// ────────────────────────────────────────────────────────────────────────────
// ASR (SenseVoice int8, in-process) — "Hearing" for AI / voice reference auto-learn
// ────────────────────────────────────────────────────────────────────────────

pub async fn transcribe_wav_bytes(
    wav_bytes: &[u8],
    language: Option<&str>,
) -> Result<AsrTranscript, DeskError> {
    if wav_bytes.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "audio".to_string(),
            reason: "音频数据为空".to_string(),
        });
    }
    let (samples, sr) = decode_wav(wav_bytes).map_err(|reason| DeskError::InvalidInput {
        field: "wav_base64".to_string(),
        reason: format!("仅支持 16-bit PCM WAV: {reason}"),
    })?;
    if samples.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "audio".to_string(),
            reason: "WAV 不含采样数据".to_string(),
        });
    }
    let (samples_16k, duration_secs) = if sr == 16000 {
        (samples, 0.0)
    } else {
        (resample_linear(&samples, sr, 16000), 0.0)
    };
    let duration_secs = if duration_secs > 0.0 {
        duration_secs
    } else {
        samples_16k.len() as f32 / 16000.0
    };
    let lang = language.unwrap_or("zh").to_string();
    if !runtime_available() || !sensevoice_installed() {
        return Err(DeskError::SidecarUnavailable {
            tool: "sherpa-sensevoice".to_string(),
            hint: format!(
                "SenseVoice 不可用（runtime={}, installed={}, dir={}）",
                runtime_available(),
                sensevoice_installed(),
                sensevoice_dir().display()
            ),
        });
    }
    let started = std::time::Instant::now();
    let samples_for_worker = samples_16k;
    let lang_for_worker = lang.clone();
    let (text, detected_lang, emotion, event) = run_blocking(move || {
        let engine: Arc<AsrEngine> = sensevoice_engine(&sensevoice_dir(), &lang_for_worker)?;
        engine.transcribe_16k(&samples_for_worker)
    })
    .await?;
    let wall_secs = started.elapsed().as_secs_f32();
    let rtf = if duration_secs > 0.0 {
        wall_secs / duration_secs
    } else {
        0.0
    };
    Ok(AsrTranscript {
        text,
        language: if detected_lang.is_empty() {
            lang
        } else {
            detected_lang
        },
        emotion,
        event,
        duration_secs,
        wall_secs,
        rtf,
        model: "SenseVoiceSmall-int8 (sherpa-onnx)".to_string(),
    })
}

pub async fn transcribe_wav_base64(
    wav_b64: &str,
    language: Option<&str>,
    filename: Option<&str>,
) -> Result<AsrTranscript, DeskError> {
    use base64::Engine as _;
    let clean = wav_b64
        .split_once(',')
        .map(|(_, rest)| rest)
        .unwrap_or(wav_b64)
        .trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean)
        .map_err(|e| DeskError::InvalidInput {
            field: "wav_base64".to_string(),
            reason: format!("base64 解码失败: {e}"),
        })?;
    // If an MP3/other compressed audio was uploaded, convert through ffmpeg when needed.
    if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" {
        return transcribe_wav_bytes(&bytes, language).await;
    }
    let ext = filename
        .and_then(|f| f.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()))
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5)
        .unwrap_or_else(|| "mp3".to_string());
    let tmp_dir = std::env::temp_dir().join("lilyco-desk-asr");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let input = tmp_dir.join(format!("in_{stamp}.{ext}"));
    let output = tmp_dir.join(format!("in_{stamp}.wav"));
    std::fs::write(&input, &bytes).map_err(|e| DeskError::Storage {
        reason: format!("write temp audio: {e}"),
    })?;
    let conv = tokio::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&input)
        .args(["-ar", "16000", "-ac", "1"])
        .arg(&output)
        .output()
        .await;
    let _ = std::fs::remove_file(&input);
    let result = match conv {
        Ok(out) if out.status.success() => match std::fs::read(&output) {
            Ok(wav) => transcribe_wav_bytes(&wav, language).await,
            Err(e) => Err(DeskError::Storage {
                reason: format!("read converted wav: {e}"),
            }),
        },
        Ok(out) => Err(DeskError::InvalidInput {
            field: "wav_base64".to_string(),
            reason: format!(
                "ffmpeg 转码失败: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        }),
        Err(e) => Err(DeskError::SidecarUnavailable {
            tool: "ffmpeg".to_string(),
            hint: format!("非 WAV 音频需要 ffmpeg 转码: {e}"),
        }),
    };
    let _ = std::fs::remove_file(&output);
    result
}

/// Download an audio URL (MP3/WAV) and transcribe it with SenseVoice.
pub async fn transcribe_url(url: &str, language: Option<&str>) -> Result<AsrTranscript, DeskError> {
    let parsed = reqwest::Url::parse(url).map_err(|e| DeskError::InvalidInput {
        field: "url".to_string(),
        reason: format!("invalid URL: {e}"),
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DeskError::InvalidInput {
            field: "url".to_string(),
            reason: "仅支持 http/https".to_string(),
        });
    }
    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-ASR/1.0")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: parsed.host_str().unwrap_or("unknown").to_string(),
            reason: e.to_string(),
        })?;
    let resp = client.get(url).send().await.map_err(|e| DeskError::NetworkProbe {
        host: parsed.host_str().unwrap_or("unknown").to_string(),
        reason: e.to_string(),
    })?;
    if !resp.status().is_success() {
        return Err(DeskError::NetworkProbe {
            host: parsed.host_str().unwrap_or("unknown").to_string(),
            reason: format!("HTTP {}", resp.status()),
        });
    }
    let bytes = resp.bytes().await.map_err(|e| DeskError::Storage {
        reason: format!("read audio bytes: {e}"),
    })?;
    if bytes.starts_with(b"RIFF") {
        return transcribe_wav_bytes(&bytes, language).await;
    }
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let ext = parsed
        .path()
        .rsplit_once('.')
        .map(|(_, e)| e.to_string())
        .unwrap_or_else(|| "mp3".to_string());
    transcribe_wav_base64(&encoded, language, Some(&format!("audio.{ext}"))).await
}

// ────────────────────────────────────────────────────────────────────────────
// ZONOS3 sidecar controls (kept for backward compatibility)
// ────────────────────────────────────────────────────────────────────────────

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
                "未检测到 ZONOS3-Mini GGML 产物（期望：{} 与 {}），本机已默认启用进程内 Kokoro-82M 中文 TTS，可参考 docs/COLIBRI-TTS-ARCHITECTURE.md 构建 ZONOS3",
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

/// Check the dlopen runtime, model folders, and compiled text normalizer facts for diagnostics.
pub fn sherpa_diagnostics() -> serde_json::Value {
    serde_json::json!({
        "runtime_available": runtime_available(),
        "kokoro_installed": kokoro_installed(),
        "kokoro_dir": kokoro_dir().to_string_lossy(),
        "zipvoice_installed": zipvoice_installed(),
        "zipvoice_dir": zipvoice_dir().to_string_lossy(),
        "sensevoice_installed": sensevoice_installed(),
        "sensevoice_dir": sensevoice_dir().to_string_lossy(),
        "api_loaded": api().is_ok(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sherpa::int_to_zh;

    #[test]
    fn normalizes_dates_times_decimals_and_phones() {
        let out = normalize_zh_text(
            "博士，现在是2026年12月15日凌晨2点30分，外面气温3.5度，价格是123元。",
        );
        assert!(out.contains("二零二六年十二月十五日"), "got: {out}");
        assert!(out.contains("二点三十分"), "got: {out}");
        assert!(out.contains("三点五度"), "got: {out}");
        assert!(out.contains("一百二十三元"), "got: {out}");

        let iso = normalize_zh_text("时间2025-06-18，电话18601200909，进度12.5%。");
        assert!(iso.contains("二零二五年六月十八日"), "got: {iso}");
        assert!(iso.contains("一八六零一二零零九零九"), "got: {iso}");
        assert!(iso.contains("百分之十二点五"), "got: {iso}");
    }

    #[test]
    fn int_to_zh_handles_units_and_zero_gaps() {
        assert_eq!(int_to_zh(0), "零");
        assert_eq!(int_to_zh(10), "十");
        assert_eq!(int_to_zh(15), "十五");
        assert_eq!(int_to_zh(105), "一百零五");
        assert_eq!(int_to_zh(2026), "二千零二十六");
        assert_eq!(int_to_zh(10000), "一万");
        assert_eq!(int_to_zh(10086), "一万零八十六");
    }

    #[test]
    fn split_chunks_respects_sentence_boundaries() {
        let chunks = split_chunks("第一句话。第二句话！第三句话？", 6);
        assert_eq!(chunks, vec!["第一句话。", "第二句话！", "第三句话？"]);
        let chunks = split_chunks("第一句话。第二句话！第三句话？", 12);
        assert_eq!(chunks, vec!["第一句话。第二句话！", "第三句话？"]);
    }

    #[test]
    fn voice_url_matches_prts_template() {
        assert_eq!(
            voice_url("char_002_amiya", "cn", 1),
            "https://torappu.prts.wiki/assets/audio/voice_cn/char_002_amiya/cn_001.mp3"
        );
        assert_eq!(
            voice_url("char_103_angel", "jp", 19),
            "https://torappu.prts.wiki/assets/audio/voice_jp/char_103_angel/jp_019.mp3"
        );
    }

    #[test]
    fn resolve_sid_supports_names_and_numeric() {
        assert_eq!(resolve_kokoro_sid(Some("zf_001")), 3);
        assert_eq!(resolve_kokoro_sid(Some("amiya")), 50);
        assert_eq!(resolve_kokoro_sid(Some("zm_009")), 58);
        assert_eq!(resolve_kokoro_sid(Some("12")), 12);
        assert_eq!(resolve_kokoro_sid(Some("unknown")), 50);
    }

    #[test]
    fn reference_status_roundtrip_on_temp_cache() {
        // Pure serialization shape check without touching disk cache.
        let status = empty_reference_status(Some("char_002_amiya".to_string()));
        let json = serde_json::to_string(&status).expect("serialize");
        let back: ReferenceStatus = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.char_id.as_deref(), Some("char_002_amiya"));
        assert!(back.clips.is_empty());
    }
}
