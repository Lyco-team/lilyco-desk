use crate::arknights::cache_root as ark_cache_root;
use crate::sherpa::{
    api, decode_wav, encode_wav, kokoro_engine, normalize_zh_text, resample_linear,
    runtime_available, sensevoice_engine, split_chunks, zipvoice_engine, AsrEngine, AsrRawResult,
    TtsEngine, ZipGenInput,
};
use desk_core::config::VoiceConfig;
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

fn voice_cfg() -> &'static VoiceConfig {
    VoiceConfig::runtime()
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = user_home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

fn candidates_from(raw: &[String]) -> Vec<PathBuf> {
    if let Some(home) = user_home_dir() {
        return raw
            .iter()
            .map(|p| {
                if let Some(rest) = p.strip_prefix("~/") {
                    home.join(rest)
                } else {
                    PathBuf::from(p)
                }
            })
            .collect();
    }
    raw.iter().map(|p| expand_tilde(p)).collect()
}

/// `~/work/lilyco-tts/models` (preferred) or `~/tts-lab/models` (lab on this machine).
pub fn model_root() -> PathBuf {
    let cfg = &voice_cfg().paths;
    if let Ok(custom) = std::env::var(&cfg.model_env) {
        return PathBuf::from(custom);
    }
    let candidates = candidates_from(&cfg.model_roots);
    let subdir = &cfg.kokoro_subdir;
    if let Some(found) = candidates.iter().find(|dir| dir.join(subdir).is_dir()) {
        return found.clone();
    }
    candidates
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn kokoro_dir() -> PathBuf {
    model_root().join(&voice_cfg().paths.kokoro_subdir)
}

pub fn zipvoice_dir() -> PathBuf {
    let root = model_root();
    let cfg = &voice_cfg();
    let subdirs = &cfg.paths.zipvoice_subdirs;
    let vocoder = &cfg.zipvoice.vocoder_file;
    if let Some(found) = subdirs
        .iter()
        .map(|sub| root.join(sub))
        .find(|dir| dir.join(vocoder).is_file())
    {
        return found;
    }
    subdirs
        .first()
        .map(|sub| root.join(sub))
        .unwrap_or_else(|| root.join("sherpa-onnx-zipvoice-distill-int8-zh-en-emilia"))
}

pub fn sensevoice_dir() -> PathBuf {
    let cfg = &voice_cfg();
    if let Ok(custom) = std::env::var(&cfg.paths.sensevoice_env) {
        return PathBuf::from(custom);
    }
    let candidates = candidates_from(&cfg.paths.sensevoice_roots);
    let model_file = &cfg.sensevoice.model_file;
    if let Some(found) = candidates.iter().find(|dir| dir.join(model_file).is_file()) {
        return found.clone();
    }
    candidates
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn kokoro_installed() -> bool {
    let d = kokoro_dir();
    let k = &voice_cfg().kokoro;
    d.join(&k.model_file).is_file() && d.join(&k.voices_file).is_file()
}

pub fn zipvoice_installed() -> bool {
    let d = zipvoice_dir();
    let z = &voice_cfg().zipvoice;
    d.join(&z.encoder_file).is_file()
        && d.join(&z.decoder_file).is_file()
        && d.join(&z.vocoder_file).is_file()
}

pub fn sensevoice_installed() -> bool {
    let d = sensevoice_dir();
    let a = &voice_cfg().sensevoice;
    d.join(&a.model_file).is_file() && d.join(&a.tokens_file).is_file()
}

pub fn zonos_ggml_dir() -> PathBuf {
    let cfg = &voice_cfg();
    if let Ok(custom) = std::env::var(&cfg.paths.zonos3_env) {
        return PathBuf::from(custom);
    }
    if let Some(home) = user_home_dir() {
        if let Some(rest) = cfg.paths.zonos3_rel.strip_prefix("~/") {
            return home.join(rest);
        }
    }
    let fallback = &cfg.paths.zonos3_fallback_rel;
    if let Some(rest) = fallback.strip_prefix("~/") {
        if let Some(home) = user_home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(fallback)
}

pub fn default_tts_endpoint() -> String {
    let cfg = voice_cfg();
    std::env::var(&cfg.paths.tts_url_env).unwrap_or_else(|_| cfg.paths.default_tts_endpoint.clone())
}

async fn probe_tts_server(endpoint: &str) -> bool {
    let base = endpoint
        .split("/v1/")
        .next()
        .unwrap_or("http://127.0.0.1:8001")
        .trim_end_matches('/');
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_millis(voice_cfg().zonos3.probe_timeout_ms))
        .build()
    else {
        return false;
    };
    for path in &voice_cfg().zonos3.probe_paths {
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

// rule-of-4 例外：API 状态 DTO 镜像（字段由前端状态条与运维诊断契约决定）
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

// rule-of-4 例外：API 响应 DTO 镜像（对应缓存的 reference_*.json 片段契约）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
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

// rule-of-4 例外：API 响应/缓存 DTO 镜像（reference_*.json 契约）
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

// rule-of-4 例外：API 响应 DTO 镜像（学习结果与片段列表）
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

// rule-of-4 例外：API 响应 DTO 镜像（语音合成遥测元数据）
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

// rule-of-4 例外：API 响应 DTO 镜像（ASR 转写结果与遥测）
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

// rule-of-4 例外：API 诊断 DTO 镜像（dlopen 运行时与模型路径检查结果）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TtsDiagnostics {
    pub runtime_available: bool,
    pub kokoro_installed: bool,
    pub kokoro_dir: String,
    pub zipvoice_installed: bool,
    pub zipvoice_dir: String,
    pub sensevoice_installed: bool,
    pub sensevoice_dir: String,
    pub api_loaded: bool,
}

// rule-of-4 例外：API 状态 DTO 镜像（SenseVoice ASR 可用性）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AsrStatus {
    pub installed: bool,
    pub runtime_available: bool,
    pub model: String,
    pub engine: String,
}

/// Outgoing OpenAI-compatible speech request body (external protocol DTO).
// rule-of-4 例外：外部 `/v1/audio/speech` 协议请求镜像
#[derive(Debug, Serialize)]
struct HttpSpeechPayload<'a> {
    model: &'a str,
    input: &'a str,
    voice: &'a str,
    language: &'a str,
    speed: f32,
    response_format: &'a str,
}

// ────────────────────────────────────────────────────────────────────────────
// Arknights CN voice reference cache & auto-learn (ASR auto-transcription)
// ────────────────────────────────────────────────────────────────────────────

fn prts_voice_template() -> &'static str {
    &voice_cfg().arknights_voice.url_template
}

fn ark_voice_langs() -> &'static Vec<String> {
    &voice_cfg().arknights_voice.langs
}

pub fn voices_cache_root(char_id: &str) -> PathBuf {
    ark_cache_root().join(char_id).join("voices")
}

pub fn normalize_lang(lang: &str) -> String {
    let cfg = &voice_cfg().arknights_voice;
    let needle = lang.trim().to_ascii_lowercase();
    for (canonical, aliases) in &cfg.lang_aliases {
        if aliases.iter().any(|a| a.eq_ignore_ascii_case(&needle)) {
            return canonical.clone();
        }
    }
    cfg.default_lang.clone()
}

pub fn voice_url(char_id: &str, lang: &str, clip_num: u32) -> String {
    prts_voice_template()
        .replace("{lang}", lang)
        .replace("{char_id}", char_id)
        .replace("{num:03}", &format!("{clip_num:03}"))
}

fn safe_char_id(char_id: &str) -> bool {
    let max_len = voice_cfg().arknights_voice.max_char_id_len;
    !char_id.is_empty()
        && char_id.len() <= max_len
        && char_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Learn (= download + ASR transcribe) Arknights voice clips for one operator into
/// `local_ark_cache/<char_id>/voices/<lang>/` and persist `reference.json`.
pub async fn learn_voice_reference(req: &LearnVoiceRequest) -> Result<LearnVoiceResp, DeskError> {
    let cfg = &voice_cfg().arknights_voice;
    let plan = build_learn_plan(req, cfg)?;
    ensure_voice_learn_prereqs(plan.skip_asr)?;

    let client = reqwest::Client::builder()
        .user_agent(&cfg.user_agent)
        .timeout(Duration::from_secs(cfg.http_timeout_secs))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: "torappu.prts.wiki".to_string(),
            reason: e.to_string(),
        })?;

    let base_dir = voices_cache_root(&plan.char_id).join(&plan.lang);
    std::fs::create_dir_all(&base_dir).map_err(|e| DeskError::Storage {
        reason: format!("create voice cache dir: {e}"),
    })?;

    let mut stats = LearnStats::default();
    let mut infos: Vec<ReferenceSampleInfo> = Vec::new();
    let mut first_manual_transcript: Option<String> = None;

    for num in &plan.clips {
        if infos.len() >= plan.limit {
            break;
        }
        let ctx = ClipLearnCtx {
            plan: &plan,
            base_dir: &base_dir,
            client: &client,
        };
        match learn_single_clip(&ctx, *num).await? {
            ClipOutcome::Learned(learned) => {
                if let Some(manual) = &plan.manual_transcript {
                    first_manual_transcript.get_or_insert_with(|| manual.clone());
                }
                if !plan.skip_asr
                    && plan.manual_transcript.is_none()
                    && !learned.sample.transcript.trim().is_empty()
                {
                    stats.transcribed += 1;
                }
                if learned.was_downloaded {
                    stats.downloaded += 1;
                }
                infos.push(learned.sample);
            }
            ClipOutcome::Skipped => stats.skipped += 1,
        }
    }

    if infos.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: format!(
                "未能获取 {} 的 {} 语音样本（请确认角色 ID，如 char_002_amiya）",
                plan.char_id, plan.lang
            ),
        });
    }

    let status = build_reference_status(&plan.char_id, infos.clone(), first_manual_transcript);
    let json_path = voices_cache_root(&plan.char_id).join(format!("reference_{}.json", plan.lang));
    let json = serde_json::to_string_pretty(&status).map_err(|e| DeskError::Storage {
        reason: format!("serialize reference: {e}"),
    })?;
    std::fs::write(&json_path, json).map_err(|e| DeskError::Storage {
        reason: format!("write {}: {e}", json_path.display()),
    })?;

    Ok(LearnVoiceResp {
        ok: true,
        char_id: plan.char_id,
        lang: plan.lang,
        downloaded: stats.downloaded,
        transcribed: stats.transcribed,
        skipped: stats.skipped,
        active_reference: status.active_reference,
        reference_text: status.reference_text,
        clips: infos,
    })
}

/// Validated learn inputs (encapsulates all user-supplied request fields).
struct LearnPlan {
    char_id: String,
    lang: String,
    limit: usize,
    skip_asr: bool,
    clips: Vec<u32>,
    manual_transcript: Option<String>,
}

#[derive(Default)]
struct LearnStats {
    downloaded: usize,
    transcribed: usize,
    skipped: usize,
}

struct ClipLearnCtx<'a> {
    plan: &'a LearnPlan,
    base_dir: &'a Path,
    client: &'a reqwest::Client,
}

struct LearnedClip {
    sample: ReferenceSampleInfo,
    was_downloaded: bool,
}

enum ClipOutcome {
    Learned(Box<LearnedClip>),
    Skipped,
}

fn build_learn_plan(
    req: &LearnVoiceRequest,
    cfg: &desk_core::config::ArkVoiceConfig,
) -> Result<LearnPlan, DeskError> {
    let char_id = req.char_id.trim();
    if !safe_char_id(char_id) {
        return Err(DeskError::InvalidInput {
            field: "char_id".to_string(),
            reason: "char_id 仅允许字母、数字、下划线、连字符".to_string(),
        });
    }
    let lang = normalize_lang(req.lang.as_deref().unwrap_or(&cfg.default_lang));
    if !ark_voice_langs().contains(&lang) {
        return Err(DeskError::InvalidInput {
            field: "lang".to_string(),
            reason: format!("lang 仅支持 {}", ark_voice_langs().join("/")),
        });
    }
    let limit = req
        .limit
        .unwrap_or(cfg.limit_default)
        .clamp(1, cfg.limit_max) as usize;
    let clips = match req.clips.as_ref().filter(|c| !c.is_empty()) {
        Some(list) => list.iter().copied().take(limit).collect(),
        None => (1..=cfg.discover_count).collect(),
    };
    Ok(LearnPlan {
        char_id: char_id.to_string(),
        lang,
        limit,
        skip_asr: req.skip_asr.unwrap_or(false),
        clips,
        manual_transcript: req.transcript.clone().filter(|t| !t.trim().is_empty()),
    })
}

fn ensure_voice_learn_prereqs(skip_asr: bool) -> Result<(), DeskError> {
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
    Ok(())
}

async fn learn_single_clip(ctx: &ClipLearnCtx<'_>, num: u32) -> Result<ClipOutcome, DeskError> {
    let clip_id = format!("{}_{num:03}", ctx.plan.lang);
    let url = voice_url(&ctx.plan.char_id, &ctx.plan.lang, num);
    let mp3_path = ctx.base_dir.join(format!("{clip_id}.mp3"));
    let wav_path = ctx.base_dir.join(format!("{clip_id}.wav"));

    let (bytes, was_downloaded) = match load_or_download_clip(ctx.client, &url, &mp3_path).await? {
        Some(pair) => pair,
        None => return Ok(ClipOutcome::Skipped),
    };

    let Ok((samples, _sample_rate, duration_secs)) = ensure_16k_wav(&mp3_path, &wav_path).await
    else {
        let _ = std::fs::remove_file(&mp3_path);
        return Ok(ClipOutcome::Skipped);
    };
    if samples.is_empty() || duration_secs < voice_cfg().normalize.min_clip_seconds {
        return Ok(ClipOutcome::Skipped);
    }

    let transcript = resolve_clip_transcript(ctx, samples, &ctx.plan.lang).await?;
    let learned_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(ClipOutcome::Learned(Box::new(LearnedClip {
        was_downloaded,
        sample: ReferenceSampleInfo {
            char_id: ctx.plan.char_id.clone(),
            clip: clip_id,
            url,
            local_path: wav_path.to_string_lossy().to_string(),
            size_bytes: bytes.len() as u64,
            duration_secs,
            transcript,
            language: ctx.plan.lang.clone(),
            learned_at_unix: learned_at,
        },
    })))
}

async fn load_or_download_clip(
    client: &reqwest::Client,
    url: &str,
    mp3_path: &Path,
) -> Result<Option<(Vec<u8>, bool)>, DeskError> {
    if mp3_path.is_file() {
        return Ok(match std::fs::read(mp3_path) {
            Ok(bytes) if !bytes.is_empty() => Some((bytes, false)),
            _ => None,
        });
    }
    let Ok(resp) = client.get(url).send().await else {
        return Ok(None);
    };
    if !resp.status().is_success() {
        return Ok(None);
    }
    let Ok(bytes) = resp.bytes().await else {
        return Ok(None);
    };
    // Reject HTML error pages masquerading as 200.
    if bytes.is_empty() || bytes.starts_with(b"<") {
        return Ok(None);
    }
    std::fs::write(mp3_path, &bytes).map_err(|e| DeskError::Storage {
        reason: format!("write {}: {e}", mp3_path.display()),
    })?;
    Ok(Some((bytes.to_vec(), true)))
}

async fn resolve_clip_transcript(
    ctx: &ClipLearnCtx<'_>,
    samples: Vec<f32>,
    lang: &str,
) -> Result<String, DeskError> {
    if let Some(manual) = &ctx.plan.manual_transcript {
        return Ok(manual.clone());
    }
    if ctx.plan.skip_asr {
        return Ok(String::new());
    }
    let lang_hint = if lang == "cn" { "zh" } else { "auto" };
    run_asr_text(samples, lang_hint.to_string()).await
}

fn build_reference_status(
    char_id: &str,
    infos: Vec<ReferenceSampleInfo>,
    manual_transcript: Option<String>,
) -> ReferenceStatus {
    let cfg = &voice_cfg().arknights_voice;
    // Prefer the first usable reference within the configured duration window.
    let active = infos
        .iter()
        .find(|c| {
            (cfg.preferred_min_secs..=cfg.preferred_max_secs).contains(&c.duration_secs)
                && !c.transcript.trim().is_empty()
        })
        .or_else(|| infos.iter().find(|c| !c.transcript.trim().is_empty()))
        .or_else(|| infos.first())
        .cloned();

    ReferenceStatus {
        char_id: Some(char_id.to_string()),
        clips: infos,
        active_reference: active.as_ref().map(|c| c.local_path.clone()),
        reference_text: active
            .as_ref()
            .map(|c| c.transcript.clone())
            .or(manual_transcript)
            .unwrap_or_default(),
        source: cfg.source_note.clone(),
        source_url_template: cfg.url_template.clone(),
        supported_languages: cfg.langs.clone(),
    }
}

async fn ensure_16k_wav(mp3_path: &Path, wav_path: &Path) -> Result<(Vec<f32>, u32, f32), String> {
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
    let cfg = &voice_cfg().arknights_voice;
    let cid = char_id
        .map(|s| s.to_string())
        .or_else(|| std::env::var(&voice_cfg().paths.default_char_env).ok())
        .unwrap_or_else(|| cfg.default_char_id.clone());
    if !safe_char_id(&cid) {
        return empty_reference_status(None);
    }
    let root = voices_cache_root(&cid);
    for lang in ark_voice_langs() {
        let path = root.join(format!("reference_{lang}.json"));
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut st) = serde_json::from_str::<ReferenceStatus>(&text) else {
            continue;
        };
        st.char_id = Some(cid.clone());
        return st;
    }
    empty_reference_status(Some(cid))
}

fn empty_reference_status(char_id: Option<String>) -> ReferenceStatus {
    let cfg = &voice_cfg().arknights_voice;
    ReferenceStatus {
        char_id,
        clips: Vec::new(),
        active_reference: None,
        reference_text: String::new(),
        source: cfg.source_note.clone(),
        source_url_template: cfg.url_template.clone(),
        supported_languages: cfg.langs.clone(),
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Status
// ────────────────────────────────────────────────────────────────────────────

pub async fn check_tts_status() -> TtsStatus {
    let endpoint = default_tts_endpoint();
    let zcfg = &voice_cfg().zonos3;
    let dir = zonos_ggml_dir();
    let bin = dir.join(&zcfg.server_bin_rel);
    let model = dir.join(&zcfg.model_rel);
    let zonos_installed = bin.is_file() && model.is_file();
    let zonos_online = probe_tts_server(&endpoint).await;

    let local_runtime_available = runtime_available();
    let local_tts_installed = kokoro_installed();
    let zip_installed = zipvoice_installed();
    let asr_installed = sensevoice_installed();
    let ref_status = reference_status(None);
    let kokoro_voices = kokoro_engine(&kokoro_dir())
        .map(|e| e.num_speakers.max(0))
        .unwrap_or(0);

    let active_backend = if zonos_online {
        "zonos3-mini:0.1B-MoE-ggml"
    } else if local_runtime_available && local_tts_installed {
        "sherpa-kokoro-82m-v1.1-zh(in-process)"
    } else if local_runtime_available && zip_installed {
        "sherpa-zipvoice-distill-int8(in-process)"
    } else {
        "web-speech-fallback"
    }
    .to_string();

    let tcfg = &voice_cfg().tts;
    TtsStatus {
        zonos_online,
        zonos_installed,
        tts_endpoint: endpoint,
        active_backend,
        architecture_note: tcfg
            .architecture_note
            .replace("{voices}", &kokoro_voices.to_string()),
        local_runtime_available,
        local_tts_installed,
        local_tts_model: kokoro_dir().to_string_lossy().to_string(),
        local_tts_voices: kokoro_voices,
        zipvoice_installed: zip_installed,
        zipvoice_model: zipvoice_dir().to_string_lossy().to_string(),
        asr_installed,
        asr_model: sensevoice_dir().to_string_lossy().to_string(),
        reference_char_id: ref_status.char_id.clone(),
        reference_clips: ref_status.clips.len(),
        reference_source: ref_status.active_reference.clone(),
        norm_rules: tcfg.norm_rules.clone(),
    }
}

/// Pick a Kokoro sid from a name (or Chinese voice label). Default: zf_002 (sid 50).
pub fn resolve_kokoro_sid(voice: Option<&str>) -> i32 {
    let cfg = &voice_cfg().kokoro_sid;
    let raw = voice
        .unwrap_or(&cfg.default_voice)
        .trim()
        .to_ascii_lowercase();
    if let Ok(v) = raw.parse::<i32>() {
        return v.clamp(0, cfg.max_sid);
    }
    cfg.map.get(&raw).copied().unwrap_or(cfg.default_sid)
}

// ────────────────────────────────────────────────────────────────────────────
// Synthesis: local in-process Kokoro/ZipVoice → ZONOS3 HTTP → error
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
    let tcfg = &voice_cfg().tts;
    let clean = req.text.trim();
    if clean.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "text".to_string(),
            reason: "朗读文本不能为空".to_string(),
        });
    }
    let truncated: String = clean.chars().take(tcfg.max_input_chars).collect();
    let backend = req
        .backend
        .as_deref()
        .unwrap_or(&tcfg.default_backend)
        .trim()
        .to_ascii_lowercase();

    if matches!(backend.as_str(), "auto" | "local" | "kokoro" | "zipvoice") {
        if let Some(found) = synthesize_local(&truncated, req, &backend).await? {
            return Ok(found);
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

/// Local synthesis attempt; `Ok(None)` means fall through to the next backend.
async fn synthesize_local(
    text: &str,
    req: &TtsSpeakRequest,
    backend: &str,
) -> Result<Option<(String, Vec<u8>)>, DeskError> {
    let tcfg = &voice_cfg().tts;
    let lang = req.language.as_deref().unwrap_or(&tcfg.default_language);
    let norm = normalize_zh_text(text);
    let speed = req
        .speed
        .unwrap_or(tcfg.default_speed)
        .clamp(tcfg.min_speed, tcfg.max_speed);

    if backend == "zipvoice" {
        let char_id = req.char_id.clone().unwrap_or_default();
        let result = synthesize_zipvoice(&norm, &char_id, req.voice.clone(), speed).await?;
        return Ok(Some(result));
    }
    let want_kokoro = backend == "kokoro" || !zipvoice_installed() || req.char_id.is_none();
    if want_kokoro {
        let local_ready = runtime_available() && kokoro_installed() && lang.starts_with("zh");
        if local_ready {
            match synthesize_kokoro(&norm, req.voice.as_deref(), speed).await {
                Ok(wav) => return Ok(Some(("audio/wav".to_string(), wav))),
                Err(e) if backend == "kokoro" => return Err(e),
                Err(_) => {}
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
            let has_ref =
                zipvoice_installed() && reference_status(Some(char_id)).active_reference.is_some();
            if has_ref {
                if let Ok(result) =
                    synthesize_zipvoice(&norm, char_id, req.voice.clone(), speed).await
                {
                    return Ok(Some(result));
                }
            }
        }
    }
    Ok(None)
}

async fn synthesize_kokoro(
    norm: &str,
    voice: Option<&str>,
    speed: f32,
) -> Result<Vec<u8>, DeskError> {
    let tcfg = &voice_cfg().tts;
    let dir = kokoro_dir();
    let sid = resolve_kokoro_sid(voice);
    let norm_for_worker = norm.to_string();
    let chunk_chars = tcfg.kokoro_chunk_chars;
    let (wav, _sr, _dur) = run_blocking(move || {
        let engine: Arc<TtsEngine> = kokoro_engine(&dir)?;
        // Kokoro with rule_fsts (number-zh.fst) already handles digits; pass the
        // normalized text because the FST also covers dates and phone numbers.
        let chunks = split_chunks(&norm_for_worker, chunk_chars);
        let mut all_samples: Vec<f32> = Vec::new();
        let mut sr = engine.sample_rate;
        for chunk in chunks {
            let (mut s, chunk_sr) = engine.generate_simple(&chunk, sid, speed)?;
            sr = chunk_sr;
            all_samples.append(&mut s);
        }
        Ok((
            encode_wav(&all_samples, sr),
            sr,
            all_samples.len() as f32 / sr as f32,
        ))
    })
    .await?;
    Ok(wav)
}

async fn synthesize_via_http(
    text: &str,
    req: &TtsSpeakRequest,
) -> Result<(String, Vec<u8>), DeskError> {
    let endpoint = default_tts_endpoint();
    let zcfg = &voice_cfg().zonos3;
    let tcfg = &voice_cfg().tts;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(zcfg.http_timeout_secs))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: endpoint.clone(),
            reason: e.to_string(),
        })?;

    let body = HttpSpeechPayload {
        model: &zcfg.model_name,
        input: text,
        voice: req.voice.as_deref().unwrap_or(&tcfg.default_voice),
        language: req.language.as_deref().unwrap_or(&tcfg.default_language),
        speed: req.speed.unwrap_or(tcfg.default_speed),
        response_format: "wav",
    };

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
            reason: format!(
                "干员 {char_id} 尚无已学习的语音参考，请先 POST /api/tts/reference/learn"
            ),
        });
    };
    let wav_bytes = std::fs::read(&active).map_err(|e| DeskError::Storage {
        reason: format!("read reference wav {}: {e}", active),
    })?;
    let (mut ref_samples, ref_sr) =
        decode_wav(&wav_bytes).map_err(|reason| DeskError::Storage {
            reason: format!("decode reference wav {}: {reason}", active),
        })?;
    if ref_sr != 16000 {
        ref_samples = resample_linear(&ref_samples, ref_sr, 16000);
    }
    let tcfg = &voice_cfg().tts;
    let dir = zipvoice_dir();
    let chunks = split_chunks(norm_text, tcfg.zipvoice_chunk_chars);
    let steps = tcfg.zipvoice_steps;
    let gap_ms = tcfg.zipvoice_gap_ms;
    let (wav, _sr, _dur) = run_blocking(move || {
        let engine: Arc<TtsEngine> = zipvoice_engine(&dir)?;
        let mut all: Vec<f32> = Vec::new();
        let mut sr = engine.sample_rate;
        for chunk in chunks {
            let (mut samples, c_sr) = engine.generate_zip(&ZipGenInput {
                text: &chunk,
                reference_text: &ref_text,
                reference_audio: &ref_samples,
                reference_sr: 16000,
                speed,
                num_steps: steps,
            })?;
            sr = c_sr;
            all.append(&mut samples);
            let gap = (sr as f32 * gap_ms as f32 / 1000.0) as usize;
            all.extend(std::iter::repeat_n(0.0f32, gap));
        }
        Ok((encode_wav(&all, sr), sr, all.len() as f32 / sr as f32))
    })
    .await?;
    Ok(("audio/wav".to_string(), wav))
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
    let (sample_rate, duration_secs) = decode_wav_meta(&ct, &bytes);
    let rtf = if duration_secs > 0.0 {
        wall / duration_secs
    } else {
        0.0
    };
    use base64::Engine as _;
    Ok(TtsSpeakMeta {
        backend: req
            .backend
            .clone()
            .unwrap_or_else(|| voice_cfg().tts.default_backend.clone()),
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

fn decode_wav_meta(content_type: &str, bytes: &[u8]) -> (u32, f32) {
    if !content_type.contains("wav") {
        return (0, 0.0);
    }
    match decode_wav(bytes) {
        Ok((samples, sr)) => (sr, samples.len() as f32 / sr.max(1) as f32),
        Err(_) => (0, 0.0),
    }
}

// ────────────────────────────────────────────────────────────────────────────
// ASR (SenseVoice int8, in-process) — "Hearing" for AI / voice reference auto-learn
// ────────────────────────────────────────────────────────────────────────────

async fn run_asr_text(samples_16k: Vec<f32>, lang: String) -> Result<String, DeskError> {
    let result = run_blocking(move || {
        let engine: Arc<AsrEngine> = sensevoice_engine(&sensevoice_dir(), &lang)?;
        let raw: AsrRawResult = engine.transcribe_16k(&samples_16k)?;
        Ok(raw.text)
    })
    .await?;
    Ok(result)
}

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
    let samples_16k = if sr == 16000 {
        samples
    } else {
        resample_linear(&samples, sr, 16000)
    };
    let duration_secs = samples_16k.len() as f32 / 16000.0;
    let scfg = &voice_cfg().sensevoice;
    let lang = language.unwrap_or(&scfg.default_language).to_string();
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
    let raw = run_blocking(move || {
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
        text: raw.text,
        language: if raw.language.is_empty() {
            lang
        } else {
            raw.language
        },
        emotion: raw.emotion,
        event: raw.event,
        duration_secs,
        wall_secs,
        rtf,
        model: scfg.model_label.clone(),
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
    if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" {
        return transcribe_wav_bytes(&bytes, language).await;
    }
    transcode_via_ffmpeg(&bytes, filename, language).await
}

async fn transcode_via_ffmpeg(
    bytes: &[u8],
    filename: Option<&str>,
    language: Option<&str>,
) -> Result<AsrTranscript, DeskError> {
    let ext = filename
        .and_then(|f| f.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()))
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5)
        .unwrap_or_else(|| "mp3".to_string());
    let tmp_dir = std::env::temp_dir().join(&voice_cfg().sensevoice.temp_dir);
    std::fs::create_dir_all(&tmp_dir).map_err(|e| DeskError::Storage {
        reason: format!("create temp audio dir: {e}"),
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let input = tmp_dir.join(format!("in_{stamp}.{ext}"));
    let output = tmp_dir.join(format!("in_{stamp}.wav"));
    std::fs::write(&input, bytes).map_err(|e| DeskError::Storage {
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
    let host = parsed.host_str().unwrap_or("unknown").to_string();
    let client = reqwest::Client::builder()
        .user_agent("LilycoDesk-ASR/1.0")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| DeskError::NetworkProbe {
            host: host.clone(),
            reason: e.to_string(),
        })?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| DeskError::NetworkProbe {
            host: host.clone(),
            reason: e.to_string(),
        })?;
    if !resp.status().is_success() {
        return Err(DeskError::NetworkProbe {
            host,
            reason: format!("HTTP {}", resp.status()),
        });
    }
    let bytes = resp.bytes().await.map_err(|e| DeskError::Storage {
        reason: format!("read audio bytes: {e}"),
    })?;
    if bytes.starts_with(b"RIFF") {
        return transcribe_wav_bytes(&bytes, language).await;
    }
    let ext = parsed
        .path()
        .rsplit_once('.')
        .map(|(_, e)| e.to_string())
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5)
        .unwrap_or_else(|| "mp3".to_string());
    transcode_via_ffmpeg(&bytes, Some(&format!("audio.{ext}")), language).await
}

// ────────────────────────────────────────────────────────────────────────────
// ZONOS3 sidecar controls (kept for backward compatibility)
// ────────────────────────────────────────────────────────────────────────────

/// Launch `zonos3-server` with Colibri-style zero-interference scheduling
/// (`nice -n 19 ionice -c 3` + GGUF mmap on 127.0.0.1:8001).
pub fn launch_zonos3_low_priority() -> Result<String, DeskError> {
    let zcfg = &voice_cfg().zonos3;
    let dir = zonos_ggml_dir();
    let bin = dir.join(&zcfg.server_bin_rel);
    let model = dir.join(&zcfg.model_rel);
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

    let port = zcfg.port.to_string();
    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = std::process::Command::new("nice")
        .args(["-n", "19", "ionice", "-c", "3"])
        .arg(&bin)
        .args([
            model.to_string_lossy().as_ref(),
            "--host",
            &zcfg.host,
            "--port",
            &port,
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
            &zcfg.host,
            "--port",
            &port,
        ])
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();

    if spawned {
        Ok(format!(
            "http://{}:{}/v1/audio/speech",
            zcfg.host, zcfg.port
        ))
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
pub fn sherpa_diagnostics() -> TtsDiagnostics {
    TtsDiagnostics {
        runtime_available: runtime_available(),
        kokoro_installed: kokoro_installed(),
        kokoro_dir: kokoro_dir().to_string_lossy().to_string(),
        zipvoice_installed: zipvoice_installed(),
        zipvoice_dir: zipvoice_dir().to_string_lossy().to_string(),
        sensevoice_installed: sensevoice_installed(),
        sensevoice_dir: sensevoice_dir().to_string_lossy().to_string(),
        api_loaded: api().is_ok(),
    }
}

/// Typed status response for `/api/asr/status`.
pub fn asr_status() -> AsrStatus {
    let diag = sherpa_diagnostics();
    AsrStatus {
        installed: diag.sensevoice_installed,
        runtime_available: diag.runtime_available,
        model: diag.sensevoice_dir,
        engine: voice_cfg().sensevoice.engine_label.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let status = empty_reference_status(Some("char_002_amiya".to_string()));
        let json = serde_json::to_string(&status).expect("serialize");
        let back: ReferenceStatus = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.char_id.as_deref(), Some("char_002_amiya"));
        assert!(back.clips.is_empty());
    }

    #[test]
    fn asr_request_rejects_unknown_fields() {
        let parsed = serde_json::from_str::<AsrTranscribeRequest>(
            r#"{"wav_base64":"AAAA","language":"zh"}"#,
        );
        assert!(parsed.is_ok());
        let rejected =
            serde_json::from_str::<AsrTranscribeRequest>(r#"{"wav_base64":"AAAA","injected":"x"}"#);
        assert!(rejected.is_err());
    }

    #[test]
    fn diagnostics_are_typed_and_serializable() {
        let diag = sherpa_diagnostics();
        let json = serde_json::to_value(&diag).expect("serialize diagnostics");
        assert!(json.get("runtime_available").is_some());
        assert!(json.get("kokoro_dir").is_some());
    }
}
