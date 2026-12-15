//! Lilyco Desk 本机服务的装配层（库 + 薄 CLI 入口）。
//!
//! 桌面（`lilyco-desk` 原生 WebView 壳）与开发/服务器模式共用同一条启动路径：
//! 区别只是谁提供端口、静态目录与配置目录。这里不碰任何宿主特定 UI。

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, Request, State,
    },
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, post},
    Json, Router,
};
use desk_core::{
    config::{AccelSection, AccelTarget, AppSection, DeskConfig, PetSection},
    error::DeskError,
    pet::{PetMood, PetProgress, PetState},
    soundpack::{builtin_switch_profiles, KeyPhase, SwitchProfile},
};
use desk_tools::{
    accel::{probe_all_with_hosts, AccelReport, ProbeResult},
    arknights::{
        curated_catalog, download_operator, is_valid_char_id, safe_asset_path, search_operators,
        ArknightsOperatorInfo, DownloadOperatorReq, DownloadOperatorResp,
    },
    brain::{
        check_minicpm_online, default_gguf_path, discover_ecosystem_tools, download_minicpm_gguf,
        execute_registered_tool, install_market_tool, market_catalog, open_kuake_login_browser,
        run_ambient_companion, run_brain_agent, run_brain_agent_stream, AmbientCheckRequest,
        AmbientCheckResponse, AmbientContext, BrainChatRequest, BrainChatResponse, BrainMemory,
        BrainSchedule, BrainStatus, BrainStore, BrainToolStep, CreateScheduleRequest,
        EcosystemTool, InstallMarketToolRequest, MarketToolSpec, RegisterToolRequest,
        SaveSecretsRequest, SecretsStatus,
    },
    chsrc::{run_chsrc, ChsrcOutput},
    clipboard::{read_os_clipboard, write_os_clipboard, ClipEntry, ClipboardStore},
    provider::{
        build_unified_ai_manifest, launch_colibri_bonsai, load_all_providers,
        register_provider_toml, stop_colibri_server, ProviderManifest, ProviderToolDef,
        RegisterProviderRequest, UnifiedAiManifest,
    },
    screenshot::{capture_monitor, list_monitors, MonitorSummary, ScreenshotResult},
    tts::{
        asr_status, check_tts_status, launch_zonos3_low_priority, learn_voice_reference,
        reference_status, sherpa_diagnostics, stop_zonos3_server, synthesize_tts_audio,
        synthesize_tts_with_meta, transcribe_url, transcribe_wav_base64, AsrStatus,
        AsrTranscribeRequest, AsrTranscript, AsrUrlRequest, LearnVoiceRequest, LearnVoiceResp,
        ReferenceSampleInfo, ReferenceStatus, TtsDiagnostics, TtsSpeakMeta, TtsSpeakRequest,
        TtsStatus,
    },
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;
use tower_http::cors::{AllowOrigin, CorsLayer};
use utoipa::{OpenApi, ToSchema};

pub mod home;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
struct PetBehaviorHooks {
    idle: String,
    walk: String,
    keystroke: String,
    click: String,
    sleep: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
struct PetBehaviorConfig {
    auto_walk: bool,
    walk_speed: f32,
    sleep_after_secs: u32,
    global_sound: bool,
    hooks: PetBehaviorHooks,
}

impl Default for PetBehaviorConfig {
    fn default() -> Self {
        Self {
            auto_walk: true,
            walk_speed: 1.4,
            sleep_after_secs: 45,
            global_sound: true,
            hooks: PetBehaviorHooks {
                idle: "Relax".to_string(),
                walk: "Move".to_string(),
                keystroke: "Interact".to_string(),
                click: "Special".to_string(),
                sleep: "Sleep".to_string(),
            },
        }
    }
}

// rule-of-4 例外：Axum 共享状态聚合（各子域无状态耦合，统一注入 Router）
#[derive(Clone)]
struct AppState {
    config: Arc<DeskConfig>,
    pet: Arc<Mutex<PetState>>,
    behavior: Arc<Mutex<PetBehaviorConfig>>,
    clipboard: ClipboardStore,
    brain: BrainStore,
    events_tx: broadcast::Sender<String>,
    dist: Arc<PathBuf>,
}

/// 启动参数：桌面原生壳与开发服务器共用。
#[derive(Debug, Clone)]
pub struct Options {
    /// 0 表示由操作系统挑选空闲回环端口（桌面壳默认）。
    pub port: u16,
    /// 前端静态目录（`web/dist`）。
    pub dist: PathBuf,
    /// 可选配置文件路径；`None` 时按 `DESK_CONFIG` → cwd → 内嵌回退顺序加载。
    pub config_path: Option<PathBuf>,
    /// 可选 SQLite 路径；`None` 时按 `DESK_DB` → 开发目录 → XDG data 回退。
    pub db_path: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
struct ApiErrorBody {
    code: String,
    message: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct BootResponse {
    name: String,
    version: String,
    platform: String,
    data_dir: String,
}

fn error_response(err: DeskError) -> impl IntoResponse {
    let status = match err {
        DeskError::InvalidInput { .. } => StatusCode::BAD_REQUEST,
        DeskError::SidecarUnavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        status,
        Json(ApiErrorBody {
            code: err.code().to_string(),
            message: err.to_string(),
        }),
    )
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct KeystrokeRequest {
    key_label: String,
    phase: KeyPhase,
    switch_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct KeystrokeResponse {
    pet: PetState,
    leveled_up: bool,
    key_label: String,
    phase: KeyPhase,
}

#[derive(Debug, Deserialize)]
struct ClipQuery {
    q: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PushClipboardRequest {
    content: String,
    source_os: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CaptureRequest {
    monitor_index: usize,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ChsrcRequest {
    action: String,
    target: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct ConfigResponse {
    config: DeskConfig,
    switches: Vec<SwitchProfile>,
    platform_os: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct OkResponse {
    ok: bool,
}

#[derive(OpenApi)]
#[openapi(
    paths(
        get_boot,
        get_config,
        get_pet,
        post_keystroke,
        get_clipboard,
        post_clipboard,
        post_clipboard_sync_os,
        post_clipboard_pin,
        post_clipboard_copy,
        delete_clipboard,
        get_screenshot_monitors,
        post_screenshot_capture,
        get_accel_probe,
        post_chsrc,
        get_arknights_operators,
        get_arknights_search,
        post_arknights_download,
        post_overlay_launch,
        get_pet_behavior,
        put_pet_behavior,
        get_brain_status,
        post_brain_chat,
        get_brain_memories,
        get_brain_profile,
        get_brain_schedules,
        post_brain_schedule,
        post_brain_schedule_toggle,
        get_brain_secrets_status,
        post_brain_secrets,
        post_brain_llm_download,
        post_brain_llm_launch,
        post_brain_ambient,
        get_brain_market,
        post_brain_market_install,
        post_brain_market_register,
        post_brain_colibri_launch,
        post_brain_colibri_stop,
        get_ai_manifest,
        get_ai_providers,
        post_ai_provider_register,
        post_ai_tool_run,
        get_tts_status,
        post_tts_speak,
        post_tts_zonos_launch,
        post_tts_zonos_stop,
        get_tts_diagnostics,
        post_tts_speak_meta,
        get_tts_reference,
        post_tts_reference_learn,
        get_asr_status,
        post_asr_transcribe,
        post_asr_transcribe_url,
        post_kuake_login
    ),
    components(schemas(
        DeskConfig,
        AppSection,
        PetSection,
        AccelSection,
        AccelTarget,
        PetState,
        PetProgress,
        PetMood,
        KeyPhase,
        SwitchProfile,
        BootResponse,
        KeystrokeRequest,
        KeystrokeResponse,
        ClipEntry,
        PushClipboardRequest,
        MonitorSummary,
        ScreenshotResult,
        CaptureRequest,
        ProbeResult,
        AccelReport,
        ChsrcRequest,
        ChsrcOutput,
        ArknightsOperatorInfo,
        DownloadOperatorReq,
        DownloadOperatorResp,
        OverlayLaunchRequest,
        PetBehaviorConfig,
        PetBehaviorHooks,
        BrainMemory,
        BrainSchedule,
        EcosystemTool,
        BrainToolStep,
        BrainStatus,
        BrainChatRequest,
        BrainChatResponse,
        CreateScheduleRequest,
        SaveSecretsRequest,
        SecretsStatus,
        AmbientContext,
        AmbientCheckRequest,
        AmbientCheckResponse,
        MarketToolSpec,
        RegisterToolRequest,
        InstallMarketToolRequest,
        ProviderManifest,
        ProviderToolDef,
        RegisterProviderRequest,
        RunAiToolRequest,
        ProfileEntry,
        UnifiedAiManifest,
        TtsStatus,
        TtsSpeakRequest,
        TtsSpeakMeta,
        TtsDiagnostics,
        AsrStatus,
        ReferenceStatus,
        ReferenceSampleInfo,
        LearnVoiceRequest,
        LearnVoiceResp,
        AsrTranscribeRequest,
        AsrUrlRequest,
        AsrTranscript,
        ConfigResponse,
        OkResponse,
        ApiErrorBody
    )),
    info(
        title = "Lilyco Desk OpenAPI 3.1",
        version = "0.2.0",
        description = "Full 1:1 cross-platform Rust backend (MechVibes++, Keyviz, SnowShot xcap, arboard Clipboard, chsrc Sidecar, Watt Direct-IP)"
    )
)]
struct ApiDoc;

async fn get_openapi() -> impl IntoResponse {
    Json(ApiDoc::openapi())
}

#[utoipa::path(get, path = "/api/boot", responses((status = 200, body = BootResponse)))]
async fn get_boot(State(state): State<AppState>) -> impl IntoResponse {
    let data_dir = state
        .dist
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Json(BootResponse {
        name: "lilyco-desk".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
        data_dir,
    })
}

#[utoipa::path(get, path = "/api/config", responses((status = 200, body = ConfigResponse)))]
async fn get_config(State(state): State<AppState>) -> impl IntoResponse {
    Json(ConfigResponse {
        config: (*state.config).clone(),
        switches: builtin_switch_profiles(),
        platform_os: std::env::consts::OS.to_string(),
    })
}

#[utoipa::path(get, path = "/api/pet", responses((status = 200, body = PetState)))]
async fn get_pet(State(state): State<AppState>) -> impl IntoResponse {
    match state.pet.lock() {
        Ok(guard) => Json(guard.clone()).into_response(),
        Err(_) => error_response(DeskError::Storage {
            reason: "pet lock poisoned".to_string(),
        })
        .into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/pet/keystroke",
    request_body = KeystrokeRequest,
    responses((status = 200, body = KeystrokeResponse), (status = 400, body = ApiErrorBody))
)]
async fn post_keystroke(
    State(state): State<AppState>,
    Json(req): Json<KeystrokeRequest>,
) -> impl IntoResponse {
    let label = req.key_label.trim();
    if label.is_empty() || label.len() > 32 {
        return error_response(DeskError::InvalidInput {
            field: "key_label".to_string(),
            reason: "key_label must be 1..=32 chars".to_string(),
        })
        .into_response();
    }

    let mut guard = match state.pet.lock() {
        Ok(g) => g,
        Err(_) => {
            return error_response(DeskError::Storage {
                reason: "pet lock poisoned".to_string(),
            })
            .into_response();
        }
    };

    let leveled_up = if req.phase == KeyPhase::Down {
        guard.record_keystroke(&state.config.pet)
    } else {
        false
    };
    let pet_snapshot = guard.clone();
    drop(guard);

    if let Ok(event_json) = serde_json::to_string(&serde_json::json!({
        "type": "keystroke",
        "key_label": label,
        "phase": req.phase,
        "switch_id": req.switch_id,
        "leveled_up": leveled_up
    })) {
        let _ = state.events_tx.send(event_json);
    }

    Json(KeystrokeResponse {
        pet: pet_snapshot,
        leveled_up,
        key_label: label.to_string(),
        phase: req.phase,
    })
    .into_response()
}

#[utoipa::path(get, path = "/api/clipboard", responses((status = 200, body = [ClipEntry])))]
async fn get_clipboard(
    State(state): State<AppState>,
    Query(q): Query<ClipQuery>,
) -> impl IntoResponse {
    match state.clipboard.list(q.q.as_deref()) {
        Ok(items) => Json(items).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/clipboard",
    request_body = PushClipboardRequest,
    responses((status = 201, body = ClipEntry), (status = 400, body = ApiErrorBody))
)]
async fn post_clipboard(
    State(state): State<AppState>,
    Json(req): Json<PushClipboardRequest>,
) -> impl IntoResponse {
    match state.clipboard.push(&req.content, &req.source_os) {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/clipboard/sync-os",
    responses((status = 201, body = ClipEntry), (status = 503, body = ApiErrorBody))
)]
async fn post_clipboard_sync_os(State(state): State<AppState>) -> impl IntoResponse {
    let text = match read_os_clipboard() {
        Ok(t) => t,
        Err(e) => return error_response(e).into_response(),
    };
    match state.clipboard.push(&text, std::env::consts::OS) {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/clipboard/{id}/pin",
    responses((status = 200, body = OkResponse))
)]
async fn post_clipboard_pin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state.clipboard.toggle_pin(id) {
        Ok(ok) => Json(OkResponse { ok }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/clipboard/{id}/copy",
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_clipboard_copy(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let items = match state.clipboard.list(None) {
        Ok(list) => list,
        Err(e) => return error_response(e).into_response(),
    };
    let Some(found) = items.into_iter().find(|c| c.id == id) else {
        return error_response(DeskError::InvalidInput {
            field: "id".to_string(),
            reason: "clip entry not found".to_string(),
        })
        .into_response();
    };
    match write_os_clipboard(&found.content) {
        Ok(()) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    delete,
    path = "/api/clipboard/{id}",
    responses((status = 200, body = OkResponse))
)]
async fn delete_clipboard(State(state): State<AppState>, Path(id): Path<i64>) -> impl IntoResponse {
    match state.clipboard.delete(id) {
        Ok(ok) => Json(OkResponse { ok }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/tools/screenshot/monitors",
    responses((status = 200, body = [MonitorSummary]), (status = 503, body = ApiErrorBody))
)]
async fn get_screenshot_monitors() -> impl IntoResponse {
    match list_monitors() {
        Ok(list) => Json(list).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/tools/screenshot/capture",
    request_body = CaptureRequest,
    responses((status = 200, body = ScreenshotResult), (status = 503, body = ApiErrorBody))
)]
async fn post_screenshot_capture(Json(req): Json<CaptureRequest>) -> impl IntoResponse {
    let idx = req.monitor_index;
    match tokio::task::spawn_blocking(move || capture_monitor(idx)).await {
        Ok(Ok(shot)) => Json(shot).into_response(),
        Ok(Err(e)) => error_response(e).into_response(),
        Err(e) => error_response(DeskError::Storage {
            reason: format!("capture task join failed: {e}"),
        })
        .into_response(),
    }
}

#[utoipa::path(get, path = "/api/tools/accel/probe", responses((status = 200, body = AccelReport)))]
async fn get_accel_probe(State(state): State<AppState>) -> impl IntoResponse {
    let report =
        probe_all_with_hosts(&state.config.accel.targets, state.config.accel.timeout_ms).await;
    Json(report)
}

#[utoipa::path(
    post,
    path = "/api/tools/chsrc/run",
    request_body = ChsrcRequest,
    responses((status = 200, body = ChsrcOutput), (status = 503, body = ApiErrorBody))
)]
async fn post_chsrc(Json(req): Json<ChsrcRequest>) -> impl IntoResponse {
    match run_chsrc(&req.action, &req.target).await {
        Ok(out) => Json(out).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

async fn ws_events(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    let tx = state.events_tx.clone();
    ws.on_upgrade(move |socket| handle_ws(socket, tx))
}

async fn handle_ws(socket: WebSocket, tx: broadcast::Sender<String>) {
    let mut rx = tx.subscribe();
    let (mut sender, mut receiver) = socket.split();

    let mut send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    let mut recv_task =
        tokio::spawn(async move { while let Some(Ok(_)) = receiver.next().await {} });

    tokio::select! {
        _ = (&mut send_task) => recv_task.abort(),
        _ = (&mut recv_task) => send_task.abort(),
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct OverlayLaunchRequest {
    operator_id: Option<String>,
    ui_url: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/arknights/operators",
    responses((status = 200, body = [ArknightsOperatorInfo]))
)]
async fn get_arknights_operators() -> impl IntoResponse {
    Json(curated_catalog())
}

#[derive(Debug, Deserialize)]
struct ArkSearchQuery {
    q: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/arknights/search",
    responses((status = 200, body = [ArknightsOperatorInfo]))
)]
async fn get_arknights_search(Query(query): Query<ArkSearchQuery>) -> impl IntoResponse {
    let q = query.q.unwrap_or_default();
    Json(search_operators(&q).await)
}

#[utoipa::path(
    post,
    path = "/api/arknights/download",
    request_body = DownloadOperatorReq,
    responses((status = 200, body = DownloadOperatorResp), (status = 400, body = ApiErrorBody))
)]
async fn post_arknights_download(Json(req): Json<DownloadOperatorReq>) -> impl IntoResponse {
    match download_operator(&req.char_id).await {
        Ok((resolved_id, name_zh, _)) => Json(DownloadOperatorResp {
            ok: true,
            resolved_id,
            name_zh,
        })
        .into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

async fn get_arknights_asset(
    Path((char_id, filename)): Path<(String, String)>,
) -> impl IntoResponse {
    let Some(path) = safe_asset_path(&char_id, &filename) else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "read failed").into_response();
    };
    let mime = if filename.ends_with(".png") {
        "image/png"
    } else if filename.ends_with(".atlas") {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    ([(header::CONTENT_TYPE, mime)], bytes).into_response()
}

/// 定位随主程序分发的 sidecar：`DESK_<NAME>_BIN` → exe 同目录（安装版）→ 源码树 target。
fn sidecar_candidates(name: &str, env_key: &str) -> Vec<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let mut out = Vec::new();
    if let Ok(custom) = std::env::var(env_key) {
        if !custom.trim().is_empty() {
            out.push(PathBuf::from(custom));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            out.push(parent.join(&exe_name));
        }
    }
    out.push(PathBuf::from("target").join("release").join(&exe_name));
    out.push(PathBuf::from("target").join("debug").join(&exe_name));
    out.push(PathBuf::from(&exe_name));
    out
}

fn spawn_first_sidecar(
    name: &str,
    env_key: &str,
    configure: impl Fn(&mut std::process::Command),
) -> bool {
    for candidate in sidecar_candidates(name, env_key) {
        let mut cmd = std::process::Command::new(&candidate);
        configure(&mut cmd);
        if cmd.spawn().is_ok() {
            return true;
        }
    }
    false
}

/// 校验 overlay 启动参数：干员 ID 合法、`ui_url` 只能是本机回环 origin。
fn overlay_target(
    op: Option<String>,
    ui_url: Option<String>,
) -> Result<(String, String), DeskError> {
    let op = op.unwrap_or_else(|| "char_002_amiya".to_string());
    if !is_valid_char_id(&op) {
        return Err(DeskError::InvalidInput {
            field: "operator_id".into(),
            reason: "operator_id 含非法字符".into(),
        });
    }
    let base = ui_url.unwrap_or_else(|| "http://127.0.0.1:4896".to_string());
    let base = base.trim().trim_end_matches('/').to_string();
    if !is_loopback_origin(&base)
        || base.contains('?')
        || base.contains('#')
        || base.chars().any(char::is_whitespace)
    {
        return Err(DeskError::InvalidInput {
            field: "ui_url".into(),
            reason: "ui_url 必须是本机回环地址".into(),
        });
    }
    Ok((op, base))
}

#[utoipa::path(
    post,
    path = "/api/pet/overlay/launch",
    request_body = OverlayLaunchRequest,
    responses((status = 200, body = OkResponse), (status = 400, body = ApiErrorBody), (status = 503, body = ApiErrorBody))
)]
async fn post_overlay_launch(Json(req): Json<OverlayLaunchRequest>) -> impl IntoResponse {
    let (op, base) = match overlay_target(req.operator_id, req.ui_url) {
        Ok(v) => v,
        Err(e) => return error_response(e).into_response(),
    };
    let target_url = format!("{base}/?mode=overlay&op={op}");
    if spawn_first_sidecar("desk-overlay", "DESK_OVERLAY_BIN", |cmd| {
        cmd.env("DESK_OVERLAY_URL", &target_url);
    }) {
        return Json(OkResponse { ok: true }).into_response();
    }
    error_response(DeskError::SidecarUnavailable {
        tool: "desk-overlay".to_string(),
        hint: "Run `cargo build -p desk-overlay` to enable native always-on-top transparent pet window"
            .to_string(),
    })
    .into_response()
}

#[utoipa::path(
    get,
    path = "/api/pet/behavior",
    responses((status = 200, body = PetBehaviorConfig))
)]
async fn get_pet_behavior(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = match state.behavior.lock() {
        Ok(g) => g.clone(),
        Err(e) => e.into_inner().clone(),
    };
    Json(cfg)
}

#[utoipa::path(
    put,
    path = "/api/pet/behavior",
    request_body = PetBehaviorConfig,
    responses((status = 200, body = PetBehaviorConfig))
)]
async fn put_pet_behavior(
    State(state): State<AppState>,
    Json(req): Json<PetBehaviorConfig>,
) -> impl IntoResponse {
    let updated = {
        let mut guard = match state.behavior.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        *guard = req;
        guard.clone()
    };
    if let Ok(payload) = serde_json::to_string(&serde_json::json!({
        "type": "behavior_updated",
        "behavior": updated,
    })) {
        let _ = state.events_tx.send(payload);
    }
    Json(updated)
}

#[cfg(not(target_os = "android"))]
fn spawn_global_input_hook(
    config: Arc<DeskConfig>,
    pet: Arc<Mutex<PetState>>,
    events_tx: broadcast::Sender<String>,
) {
    std::thread::spawn(move || {
        let held_keys: Mutex<std::collections::HashSet<String>> =
            Mutex::new(std::collections::HashSet::new());

        let callback = move |event: rdev::Event| {
            let (kind, label) = match event.event_type {
                rdev::EventType::KeyPress(key) => ("key_down", format!("{key:?}")),
                rdev::EventType::KeyRelease(key) => ("key_up", format!("{key:?}")),
                rdev::EventType::ButtonPress(btn) => ("mouse_down", format!("{btn:?}")),
                rdev::EventType::ButtonRelease(btn) => ("mouse_up", format!("{btn:?}")),
                _ => return,
            };

            // Filter OS auto-repeat while a key is held down (prevents Backspace noise flood!)
            if kind == "key_down" {
                let mut held = match held_keys.lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                if !held.insert(label.clone()) {
                    return;
                }
            } else if kind == "key_up" {
                let mut held = match held_keys.lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                held.remove(&label);
            }

            let pet_snapshot = if kind == "key_down" || kind == "mouse_down" {
                let mut guard = match pet.lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                guard.record_keystroke(&config.pet);
                Some(guard.clone())
            } else {
                None
            };

            if let Ok(payload) = serde_json::to_string(&serde_json::json!({
                "type": "global_input",
                "kind": kind,
                "label": label,
                "pet": pet_snapshot,
            })) {
                let _ = events_tx.send(payload);
            }
        };

        if let Err(err) = rdev::listen(callback) {
            eprintln!("global input hook inactive (non-fatal): {err:?}");
        }
    });
}

#[derive(Debug, Deserialize)]
struct MemoryQuery {
    q: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/brain/status",
    responses((status = 200, body = BrainStatus))
)]
async fn get_brain_status(State(state): State<AppState>) -> impl IntoResponse {
    let colibri_ep = "http://127.0.0.1:8000/v1/chat/completions".to_string();
    let embedded_ep = std::env::var("MINICPM_API_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:4897/v1/chat/completions".to_string());
    let colibri_online = check_minicpm_online(&colibri_ep).await;
    let embedded_online = check_minicpm_online(&embedded_ep).await;
    let (endpoint, model, active_engine) = if colibri_online {
        (
            colibri_ep,
            "bonsai-4b".to_string(),
            "colibri:bonsai-4b".to_string(),
        )
    } else if embedded_online {
        (
            embedded_ep,
            std::env::var("MINICPM_MODEL").unwrap_or_else(|_| "MiniCPM4-0.5B-Q4_K_M".to_string()),
            "embedded-llama:MiniCPM4-0.5B".to_string(),
        )
    } else {
        (
            embedded_ep,
            std::env::var("MINICPM_MODEL").unwrap_or_else(|_| "MiniCPM4-0.5B-Q4_K_M".to_string()),
            "offline".to_string(),
        )
    };
    let turso_synced = state.brain.get_secret("TURSO_DATABASE_URL").is_some()
        && state.brain.get_secret("TURSO_AUTH_TOKEN").is_some();
    Json(BrainStatus {
        minicpm_endpoint: endpoint,
        minicpm_model: model,
        minicpm_online: colibri_online || embedded_online,
        colibri_online,
        active_engine,
        turso_synced,
        memory_count: state.brain.memory_count(),
        tools: discover_ecosystem_tools(),
    })
}

#[utoipa::path(
    get,
    path = "/api/brain/secrets/status",
    responses((status = 200, body = SecretsStatus))
)]
async fn get_brain_secrets_status(State(state): State<AppState>) -> impl IntoResponse {
    let gguf = default_gguf_path();
    Json(SecretsStatus {
        kuake_cookie_set: state.brain.get_secret("KUAKE_COOKIE").is_some(),
        turso_configured: state.brain.get_secret("TURSO_DATABASE_URL").is_some()
            && state.brain.get_secret("TURSO_AUTH_TOKEN").is_some(),
        gguf_downloaded: gguf.is_file(),
        gguf_path: gguf.to_string_lossy().to_string(),
    })
}

#[utoipa::path(
    post,
    path = "/api/brain/secrets",
    request_body = SaveSecretsRequest,
    responses((status = 200, body = OkResponse))
)]
async fn post_brain_secrets(
    State(state): State<AppState>,
    Json(req): Json<SaveSecretsRequest>,
) -> impl IntoResponse {
    if let Some(c) = req.kuake_cookie {
        if let Err(e) = state.brain.set_secret("KUAKE_COOKIE", &c) {
            return error_response(e).into_response();
        }
    }
    if let Some(u) = req.turso_url {
        if let Err(e) = state.brain.set_secret("TURSO_DATABASE_URL", &u) {
            return error_response(e).into_response();
        }
    }
    if let Some(t) = req.turso_token {
        if let Err(e) = state.brain.set_secret("TURSO_AUTH_TOKEN", &t) {
            return error_response(e).into_response();
        }
    }
    Json(OkResponse { ok: true }).into_response()
}

#[utoipa::path(
    post,
    path = "/api/brain/llm/download",
    responses((status = 200, body = OkResponse), (status = 500, body = ApiErrorBody))
)]
async fn post_brain_llm_download() -> impl IntoResponse {
    match download_minicpm_gguf().await {
        Ok(_) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/llm/launch",
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_brain_llm_launch() -> impl IntoResponse {
    if spawn_first_sidecar("desk-llm", "DESK_LLM_BIN", |_| {}) {
        return Json(OkResponse { ok: true }).into_response();
    }
    error_response(DeskError::SidecarUnavailable {
        tool: "desk-llm".to_string(),
        hint: "Run `cargo build -p desk-llm --release --features embedded-llama` to compile native llama.cpp inference".to_string(),
    })
    .into_response()
}

#[utoipa::path(
    post,
    path = "/api/brain/chat",
    request_body = BrainChatRequest,
    responses((status = 200, body = BrainChatResponse), (status = 400, body = ApiErrorBody))
)]
async fn post_brain_chat(
    State(state): State<AppState>,
    Json(req): Json<BrainChatRequest>,
) -> impl IntoResponse {
    match run_brain_agent(&state.brain, &req).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

async fn post_brain_chat_stream(
    State(state): State<AppState>,
    Json(req): Json<BrainChatRequest>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let (tx, rx) = tokio::sync::mpsc::channel::<serde_json::Value>(64);
    let brain = state.brain.clone();
    tokio::spawn(async move {
        run_brain_agent_stream(brain, req, tx).await;
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|v| {
            (
                Ok::<Event, std::convert::Infallible>(Event::default().data(v.to_string())),
                rx,
            )
        })
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

#[derive(Debug, Serialize, ToSchema)]
struct ProfileEntry {
    key: String,
    value: String,
}

#[utoipa::path(
    get,
    path = "/api/brain/profile",
    responses((status = 200, body = [ProfileEntry]))
)]
async fn get_brain_profile(State(state): State<AppState>) -> impl IntoResponse {
    let list: Vec<ProfileEntry> = state
        .brain
        .list_profile()
        .into_iter()
        .map(|(key, value)| ProfileEntry { key, value })
        .collect();
    Json(list)
}

#[utoipa::path(
    get,
    path = "/api/brain/memories",
    responses((status = 200, body = [BrainMemory]))
)]
async fn get_brain_memories(
    State(state): State<AppState>,
    Query(query): Query<MemoryQuery>,
) -> impl IntoResponse {
    match state.brain.recall(query.q.as_deref(), 30) {
        Ok(list) => Json(list).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/brain/schedules",
    responses((status = 200, body = [BrainSchedule]))
)]
async fn get_brain_schedules(State(state): State<AppState>) -> impl IntoResponse {
    match state.brain.list_schedules() {
        Ok(list) => Json(list).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/schedules",
    request_body = CreateScheduleRequest,
    responses((status = 201, body = BrainSchedule))
)]
async fn post_brain_schedule(
    State(state): State<AppState>,
    Json(req): Json<CreateScheduleRequest>,
) -> impl IntoResponse {
    match state.brain.add_schedule(&req.time_slot, &req.title) {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/schedules/{id}/toggle",
    responses((status = 200, body = OkResponse))
)]
async fn post_brain_schedule_toggle(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    match state.brain.toggle_schedule(id) {
        Ok(ok) => Json(OkResponse { ok }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/ambient",
    request_body = AmbientCheckRequest,
    responses((status = 200, body = AmbientCheckResponse))
)]
async fn post_brain_ambient(
    State(state): State<AppState>,
    Json(req): Json<AmbientCheckRequest>,
) -> impl IntoResponse {
    let keystrokes = match state.pet.lock() {
        Ok(g) => g.keystrokes,
        Err(e) => e.into_inner().keystrokes,
    };
    Json(run_ambient_companion(keystrokes, &req).await)
}

#[utoipa::path(
    get,
    path = "/api/brain/market",
    responses((status = 200, body = [MarketToolSpec]))
)]
async fn get_brain_market(State(state): State<AppState>) -> impl IntoResponse {
    Json(market_catalog(&state.brain))
}

#[utoipa::path(
    post,
    path = "/api/brain/market/install",
    request_body = InstallMarketToolRequest,
    responses((status = 200, body = MarketToolSpec), (status = 400, body = ApiErrorBody))
)]
async fn post_brain_market_install(
    State(state): State<AppState>,
    Json(req): Json<InstallMarketToolRequest>,
) -> impl IntoResponse {
    match install_market_tool(&state.brain, &req.name) {
        Ok(spec) => Json(spec).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/market/register",
    request_body = RegisterToolRequest,
    responses((status = 201, body = MarketToolSpec), (status = 400, body = ApiErrorBody))
)]
async fn post_brain_market_register(
    State(state): State<AppState>,
    Json(req): Json<RegisterToolRequest>,
) -> impl IntoResponse {
    let kind = req.kind.trim().to_ascii_lowercase();
    if kind != "http" && kind != "cli" {
        return error_response(DeskError::InvalidInput {
            field: "kind".to_string(),
            reason: "kind 仅支持 http 或 cli".to_string(),
        })
        .into_response();
    }
    let endpoint = req.endpoint_or_cmd.trim();
    if endpoint.is_empty() {
        return error_response(DeskError::InvalidInput {
            field: "endpoint_or_cmd".to_string(),
            reason: "endpoint_or_cmd 不能为空".to_string(),
        })
        .into_response();
    }
    let spec = MarketToolSpec {
        name: req.name.trim().to_string(),
        provider: req
            .provider
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("custom-user")
            .to_string(),
        kind,
        description: req.description.trim().to_string(),
        endpoint_or_cmd: endpoint.to_string(),
        installed: true,
    };
    match state.brain.upsert_tool(&spec) {
        Ok(()) => (StatusCode::CREATED, Json(spec)).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct RunAiToolRequest {
    arg: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/brain/colibri/launch",
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_brain_colibri_launch() -> impl IntoResponse {
    match launch_colibri_bonsai() {
        Ok(_) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/brain/colibri/stop",
    responses((status = 200, body = OkResponse))
)]
async fn post_brain_colibri_stop() -> impl IntoResponse {
    match stop_colibri_server() {
        Ok(()) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/ai/manifest",
    responses((status = 200, body = UnifiedAiManifest))
)]
async fn get_ai_manifest(State(state): State<AppState>) -> impl IntoResponse {
    Json(build_unified_ai_manifest(&state.brain).await)
}

#[utoipa::path(
    get,
    path = "/api/ai/providers",
    responses((status = 200, body = [ProviderManifest]))
)]
async fn get_ai_providers() -> impl IntoResponse {
    Json(load_all_providers())
}

#[utoipa::path(
    post,
    path = "/api/ai/providers/register",
    request_body = RegisterProviderRequest,
    responses((status = 201, body = ProviderManifest), (status = 400, body = ApiErrorBody))
)]
async fn post_ai_provider_register(Json(req): Json<RegisterProviderRequest>) -> impl IntoResponse {
    match register_provider_toml(&req) {
        Ok(manifest) => (StatusCode::CREATED, Json(manifest)).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/ai/tools/{name}/run",
    request_body = RunAiToolRequest,
    responses((status = 200, body = BrainToolStep))
)]
async fn post_ai_tool_run(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<RunAiToolRequest>,
) -> impl IntoResponse {
    let arg = req.arg.unwrap_or_default();
    let (step, _) = execute_registered_tool(&state.brain, &name, &arg).await;
    Json(step)
}

#[utoipa::path(
    get,
    path = "/api/tts/status",
    responses((status = 200, body = TtsStatus))
)]
async fn get_tts_status() -> impl IntoResponse {
    Json(check_tts_status().await)
}

#[utoipa::path(
    post,
    path = "/api/tts/speak",
    request_body = TtsSpeakRequest,
    responses((status = 200, description = "Synthesized WAV/MP3 audio stream"), (status = 503, body = ApiErrorBody))
)]
async fn post_tts_speak(Json(req): Json<TtsSpeakRequest>) -> impl IntoResponse {
    match synthesize_tts_audio(&req).await {
        Ok((ct, bytes)) => ([(header::CONTENT_TYPE, ct)], bytes).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/tts/zonos/launch",
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_tts_zonos_launch() -> impl IntoResponse {
    match launch_zonos3_low_priority() {
        Ok(_) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/tts/zonos/stop",
    responses((status = 200, body = OkResponse))
)]
async fn post_tts_zonos_stop() -> impl IntoResponse {
    match stop_zonos3_server() {
        Ok(()) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/tts/diagnostics",
    responses((status = 200, body = TtsDiagnostics))
)]
async fn get_tts_diagnostics() -> impl IntoResponse {
    Json(sherpa_diagnostics())
}

#[utoipa::path(
    post,
    path = "/api/tts/speak/meta",
    request_body = TtsSpeakRequest,
    responses((status = 200, body = TtsSpeakMeta), (status = 400, body = ApiErrorBody), (status = 503, body = ApiErrorBody))
)]
async fn post_tts_speak_meta(Json(req): Json<TtsSpeakRequest>) -> impl IntoResponse {
    match synthesize_tts_with_meta(&req).await {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/tts/reference",
    params(("char_id" = Option<String>, Query, description = "明日方舟干员 ID，如 char_002_amiya")),
    responses((status = 200, body = ReferenceStatus))
)]
async fn get_tts_reference(Query(q): Query<TtsReferenceQuery>) -> impl IntoResponse {
    Json(reference_status(q.char_id.as_deref()))
}

#[derive(Debug, Deserialize)]
struct TtsReferenceQuery {
    char_id: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/tts/reference/learn",
    request_body = LearnVoiceRequest,
    responses((status = 200, body = LearnVoiceResp), (status = 400, body = ApiErrorBody), (status = 503, body = ApiErrorBody))
)]
async fn post_tts_reference_learn(Json(req): Json<LearnVoiceRequest>) -> impl IntoResponse {
    match learn_voice_reference(&req).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/asr/status",
    responses((status = 200, body = AsrStatus))
)]
async fn get_asr_status() -> impl IntoResponse {
    Json(asr_status())
}

#[utoipa::path(
    post,
    path = "/api/asr/transcribe",
    request_body = AsrTranscribeRequest,
    responses((status = 200, body = AsrTranscript), (status = 400, body = ApiErrorBody), (status = 503, body = ApiErrorBody))
)]
async fn post_asr_transcribe(Json(req): Json<AsrTranscribeRequest>) -> impl IntoResponse {
    match transcribe_wav_base64(
        &req.wav_base64,
        req.language.as_deref(),
        req.filename.as_deref(),
    )
    .await
    {
        Ok(t) => Json(t).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/asr/transcribe-url",
    request_body = AsrUrlRequest,
    responses((status = 200, body = AsrTranscript), (status = 400, body = ApiErrorBody), (status = 503, body = ApiErrorBody))
)]
async fn post_asr_transcribe_url(Json(req): Json<AsrUrlRequest>) -> impl IntoResponse {
    match transcribe_url(&req.url, req.language.as_deref()).await {
        Ok(t) => Json(t).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/tools/kuake/login",
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_kuake_login() -> impl IntoResponse {
    match open_kuake_login_browser() {
        Ok(_) => Json(OkResponse { ok: true }).into_response(),
        Err(e) => error_response(e).into_response(),
    }
}

fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            origin.to_str().map(is_loopback_origin).unwrap_or(false)
        }))
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    Router::new()
        .route("/openapi.json", get(get_openapi))
        .route("/api/boot", get(get_boot))
        .route("/api/config", get(get_config))
        .route("/api/pet", get(get_pet))
        .route(
            "/api/pet/behavior",
            get(get_pet_behavior).put(put_pet_behavior),
        )
        .route("/api/pet/keystroke", post(post_keystroke))
        .route("/api/pet/overlay/launch", post(post_overlay_launch))
        .route("/api/arknights/operators", get(get_arknights_operators))
        .route("/api/arknights/search", get(get_arknights_search))
        .route("/api/arknights/download", post(post_arknights_download))
        .route(
            "/api/arknights/assets/{char_id}/{filename}",
            get(get_arknights_asset),
        )
        .route("/api/brain/status", get(get_brain_status))
        .route("/api/brain/chat", post(post_brain_chat))
        .route("/api/brain/chat/stream", post(post_brain_chat_stream))
        .route("/api/brain/memories", get(get_brain_memories))
        .route("/api/brain/profile", get(get_brain_profile))
        .route(
            "/api/brain/schedules",
            get(get_brain_schedules).post(post_brain_schedule),
        )
        .route(
            "/api/brain/schedules/{id}/toggle",
            post(post_brain_schedule_toggle),
        )
        .route("/api/brain/secrets/status", get(get_brain_secrets_status))
        .route("/api/brain/secrets", post(post_brain_secrets))
        .route("/api/brain/llm/download", post(post_brain_llm_download))
        .route("/api/brain/llm/launch", post(post_brain_llm_launch))
        .route("/api/brain/ambient", post(post_brain_ambient))
        .route("/api/brain/market", get(get_brain_market))
        .route("/api/brain/market/install", post(post_brain_market_install))
        .route(
            "/api/brain/market/register",
            post(post_brain_market_register),
        )
        .route("/api/brain/colibri/launch", post(post_brain_colibri_launch))
        .route("/api/brain/colibri/stop", post(post_brain_colibri_stop))
        .route("/api/ai/manifest", get(get_ai_manifest))
        .route("/api/ai/providers", get(get_ai_providers))
        .route(
            "/api/ai/providers/register",
            post(post_ai_provider_register),
        )
        .route("/api/ai/tools/{name}/run", post(post_ai_tool_run))
        .route("/api/tts/status", get(get_tts_status))
        .route("/api/tts/speak", post(post_tts_speak))
        .route("/api/tts/zonos/launch", post(post_tts_zonos_launch))
        .route("/api/tts/zonos/stop", post(post_tts_zonos_stop))
        .route("/api/tts/diagnostics", get(get_tts_diagnostics))
        .route("/api/tts/speak/meta", post(post_tts_speak_meta))
        .route("/api/tts/reference", get(get_tts_reference))
        .route("/api/tts/reference/learn", post(post_tts_reference_learn))
        .route("/api/asr/status", get(get_asr_status))
        .route("/api/asr/transcribe", post(post_asr_transcribe))
        .route("/api/asr/transcribe-url", post(post_asr_transcribe_url))
        .route("/api/tools/kuake/login", post(post_kuake_login))
        .route("/api/clipboard", get(get_clipboard).post(post_clipboard))
        .route("/api/clipboard/sync-os", post(post_clipboard_sync_os))
        .route("/api/clipboard/{id}/pin", post(post_clipboard_pin))
        .route("/api/clipboard/{id}/copy", post(post_clipboard_copy))
        .route("/api/clipboard/{id}", delete(delete_clipboard))
        .route(
            "/api/tools/screenshot/monitors",
            get(get_screenshot_monitors),
        )
        .route(
            "/api/tools/screenshot/capture",
            post(post_screenshot_capture),
        )
        .route("/api/tools/accel/probe", get(get_accel_probe))
        .route("/api/tools/chsrc/run", post(post_chsrc))
        .route("/api/ws/events", get(ws_events))
        .fallback(static_handler)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            loopback_guard,
        ))
        .layer(cors)
        .with_state(state)
}

/// 回环安全闸：Host 必须是回环地址（防 DNS rebinding），写操作拒绝跨站来源。
async fn loopback_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !is_loopback_host(host) {
        return (StatusCode::FORBIDDEN, "Forbidden: non-loopback Host").into_response();
    }
    let path = request.uri().path().to_string();
    let is_mutation = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if is_mutation && !path.starts_with("/api/ws") {
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            if !is_loopback_origin(origin) {
                return (StatusCode::FORBIDDEN, "Forbidden: cross-origin").into_response();
            }
        }
    }
    let _ = &state;
    next.run(request).await
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    let host = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

fn is_loopback_origin(origin: &str) -> bool {
    let rest = match origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    {
        Some(r) => r,
        None => return false,
    };
    is_loopback_host(rest.split('/').next().unwrap_or(""))
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}

const FALLBACK_HTML: &str = "<!doctype html><meta charset=\"utf-8\"><title>Lilyco Desk</title>\
<body style=\"font-family:system-ui;padding:2rem;background:#171717;color:#ececec\">\
<h1>前端还没构建</h1><p>在 <code>web/</code> 里跑 <code>bun install &amp;&amp; bun run build</code>，\
或用 <code>--dist</code> 指到打好的目录。</p></body>";

async fn static_handler(State(state): State<AppState>, uri: axum::http::Uri) -> Response {
    // 未知的 /api/* 不能回 SPA 的 index.html：前端会把一段 HTML 当 JSON 解析。
    if uri.path().starts_with("/api/") {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"code":"NOT_FOUND","message":"no such endpoint"}"#,
        )
            .into_response();
    }
    let raw = uri.path().trim_start_matches('/');
    let rel = if raw.is_empty() { "index.html" } else { raw };
    if rel.contains("..") {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }
    let candidate = state.dist.join(rel);
    let (bytes, served) = if candidate.is_file() {
        match tokio::fs::read(&candidate).await {
            Ok(b) => (b, rel.to_string()),
            Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "read failed").into_response(),
        }
    } else {
        match tokio::fs::read(state.dist.join("index.html")).await {
            Ok(b) => (b, "index.html".to_string()),
            Err(_) => {
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    FALLBACK_HTML,
                )
                    .into_response()
            }
        }
    };
    let mut resp = (StatusCode::OK, bytes).into_response();
    let headers = resp.headers_mut();
    if let Ok(v) = header::HeaderValue::from_str(content_type(&served)) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    let cache = if served.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache, must-revalidate"
    };
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static(cache),
    );
    resp
}

/// 解析前端目录：显式参数 → `DESK_DIST` → exe 旁 `dist/` → 源码树 `web/dist`。
pub fn default_dist() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("DESK_DIST") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let near = dir.join("dist");
            if near.join("index.html").is_file() {
                return Some(near);
            }
        }
    }
    let cwd = std::env::current_dir().ok()?;
    let front = cwd.join("web/dist");
    front.join("index.html").is_file().then_some(front)
}

/// 启动服务并阻塞到进程结束；`ready` 在实际绑定端口后回调（桌面壳据此导航）。
pub async fn serve_ready(mut opts: Options, ready: impl FnOnce(u16)) -> Result<(), DeskError> {
    let _desk_home = home::prepare_runtime_dir(&mut opts)?;
    let config = match opts.config_path.as_deref() {
        Some(p) => DeskConfig::load_from_path(p)?,
        None => DeskConfig::load_runtime()?,
    };
    let db_path = match opts.db_path {
        Some(p) => p,
        None => default_db_path(),
    };
    if db_path != ":memory:" {
        if let Some(parent) = FsPath::new(&db_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
    }
    let clipboard = ClipboardStore::open(&db_path, config.app.max_clipboard_items)?;
    let brain = BrainStore::open(&db_path)?;
    let pet = Arc::new(Mutex::new(PetState::new(&config.pet)));
    let behavior = Arc::new(Mutex::new(PetBehaviorConfig::default()));
    let (events_tx, _) = broadcast::channel(256);
    let config = Arc::new(config);

    #[cfg(not(target_os = "android"))]
    spawn_global_input_hook(Arc::clone(&config), Arc::clone(&pet), events_tx.clone());

    let state = AppState {
        config,
        pet,
        behavior,
        clipboard,
        brain,
        events_tx,
        dist: Arc::new(opts.dist),
    };

    let addr = SocketAddr::from(([127, 0, 0, 1], opts.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| DeskError::Storage {
            reason: format!("bind {addr} failed: {e}"),
        })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(opts.port);
    ready(port);
    println!("Lilyco Desk server listening on http://127.0.0.1:{port} (OpenAPI: /openapi.json)");
    axum::serve(listener, build_router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| DeskError::Storage {
            reason: format!("server exited: {e}"),
        })
}

/// 服务端入口（`desk-server` 二进制的薄封装，保留原命令行行为）。
pub async fn run_cli() -> Result<(), DeskError> {
    let port = std::env::var("DESK_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or_else(|| {
            DeskConfig::load_runtime()
                .map(|c| c.app.server_port)
                .unwrap_or(4895)
        });
    let dist = default_dist().unwrap_or_else(|| PathBuf::from("web/dist"));
    serve_ready(
        Options {
            port,
            dist,
            config_path: None,
            db_path: None,
        },
        |_| {},
    )
    .await
}

/// SQLite 路径：`DESK_DB` → cwd `config/desk.toml` 存在（开发模式）→ XDG data。
pub fn default_db_path() -> String {
    if let Ok(p) = std::env::var("DESK_DB") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    let dev_mode = FsPath::new("config/desk.toml").is_file();
    if dev_mode {
        return "lilyco_desk.db".to_string();
    }
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".local/share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("lilyco-desk");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("lilyco_desk.db").to_string_lossy().to_string()
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_hosts_only() {
        assert!(is_loopback_host("127.0.0.1:4895"));
        assert!(is_loopback_host("localhost:5173"));
        assert!(is_loopback_host("[::1]:4895"));
        assert!(!is_loopback_host("evil.example.com"));
        assert!(!is_loopback_host("192.168.1.10:4895"));
    }

    #[test]
    fn loopback_origins_only() {
        assert!(is_loopback_origin("http://127.0.0.1:4895"));
        assert!(is_loopback_origin("http://localhost:5173"));
        assert!(!is_loopback_origin("https://evil.example.com"));
        assert!(!is_loopback_origin("null"));
    }

    #[test]
    fn content_types_cover_frontend_assets() {
        assert_eq!(content_type("index.html"), "text/html; charset=utf-8");
        assert_eq!(
            content_type("assets/app.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type("logo.webp"), "image/webp");
        assert_eq!(content_type("x.unknown"), "application/octet-stream");
    }

    #[test]
    fn api_doc_registers_boot_and_tools() {
        let doc = ApiDoc::openapi();
        let json = serde_json::to_string(&doc).unwrap_or_default();
        assert!(json.contains("/api/boot"));
        assert!(json.contains("/api/tts/speak"));
    }

    #[test]
    fn overlay_target_accepts_only_loopback_and_valid_ids() {
        let (op, base) = overlay_target(
            Some("char_350_surtr".into()),
            Some("http://127.0.0.1:4895/".into()),
        )
        .expect("loopback overlay target");
        assert_eq!(op, "char_350_surtr");
        assert_eq!(base, "http://127.0.0.1:4895");
        assert!(overlay_target(Some("../etc".into()), None).is_err());
        assert!(overlay_target(None, Some("https://evil.example.com".into())).is_err());
        assert!(overlay_target(None, Some("http://127.0.0.1:4895/?x=1".into())).is_err());
    }
}
