use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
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
        curated_catalog, download_operator, safe_asset_path, search_operators,
        ArknightsOperatorInfo, DownloadOperatorReq, DownloadOperatorResp,
    },
    brain::{
        check_minicpm_online, default_gguf_path, discover_ecosystem_tools, download_minicpm_gguf,
        execute_registered_tool, install_market_tool, market_catalog, open_kuake_login_browser,
        run_ambient_companion, run_brain_agent, run_brain_agent_stream, AmbientCheckRequest, AmbientCheckResponse,
        AmbientContext, BrainChatRequest, BrainChatResponse, BrainMemory, BrainSchedule,
        BrainStatus, BrainStore, BrainToolStep, CreateScheduleRequest, EcosystemTool,
        InstallMarketToolRequest, MarketToolSpec, RegisterToolRequest, SaveSecretsRequest,
        SecretsStatus,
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
        check_tts_status, launch_zonos3_low_priority, learn_voice_reference, reference_status,
        sherpa_diagnostics, stop_zonos3_server, synthesize_tts_audio, synthesize_tts_with_meta,
        transcribe_url, transcribe_wav_base64, AsrTranscript, AsrTranscribeRequest, AsrUrlRequest,
        LearnVoiceRequest, LearnVoiceResp, ReferenceSampleInfo, ReferenceStatus, TtsSpeakMeta, TtsSpeakRequest,
        TtsStatus,
    },
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    path::Path as FsPath,
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use utoipa::{OpenApi, ToSchema};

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

#[derive(Clone)]
struct AppState {
    config: Arc<DeskConfig>,
    pet: Arc<Mutex<PetState>>,
    behavior: Arc<Mutex<PetBehaviorConfig>>,
    clipboard: ClipboardStore,
    brain: BrainStore,
    events_tx: broadcast::Sender<String>,
}

#[derive(Debug, Serialize, ToSchema)]
struct ApiErrorBody {
    code: String,
    message: String,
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
async fn delete_clipboard(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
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
    let report = probe_all_with_hosts(&state.config.accel.targets, state.config.accel.timeout_ms).await;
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

    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(_)) = receiver.next().await {}
    });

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

async fn get_arknights_asset(Path((char_id, filename)): Path<(String, String)>) -> impl IntoResponse {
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

#[utoipa::path(
    post,
    path = "/api/pet/overlay/launch",
    request_body = OverlayLaunchRequest,
    responses((status = 200, body = OkResponse), (status = 503, body = ApiErrorBody))
)]
async fn post_overlay_launch(Json(req): Json<OverlayLaunchRequest>) -> impl IntoResponse {
    let op = req
        .operator_id
        .unwrap_or_else(|| "char_002_amiya".to_string());
    let base = req
        .ui_url
        .unwrap_or_else(|| "http://127.0.0.1:4896".to_string());
    let target_url = format!("{}/?mode=overlay&op={}", base.trim_end_matches('/'), op);

    let candidates = [
        "target/release/desk-overlay",
        "target/debug/desk-overlay",
        "desk-overlay",
    ];
    for bin in candidates {
        let is_path = !bin.contains('/') || FsPath::new(bin).is_file();
        if !is_path {
            continue;
        }
        if std::process::Command::new(bin)
            .env("DESK_OVERLAY_URL", &target_url)
            .spawn()
            .is_ok()
        {
            return Json(OkResponse { ok: true }).into_response();
        }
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
    let candidates = [
        "target/release/desk-llm",
        "target/debug/desk-llm",
        "desk-llm",
    ];
    for bin in candidates {
        let is_path = !bin.contains('/') || FsPath::new(bin).is_file();
        if !is_path {
            continue;
        }
        if std::process::Command::new(bin).spawn().is_ok() {
            return Json(OkResponse { ok: true }).into_response();
        }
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
    responses((status = 200, description = "sherpa-onnx dlopen runtime, model folders & paths"))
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
    responses((status = 200, description = "SenseVoice ASR availability"))
)]
async fn get_asr_status() -> impl IntoResponse {
    let diag = sherpa_diagnostics();
    Json(serde_json::json!({
        "installed": diag["sensevoice_installed"],
        "runtime_available": diag["runtime_available"],
        "model": diag["sensevoice_dir"],
        "engine": "SenseVoiceSmall-int8 (sherpa-onnx in-process, zh/yue/en/ja/ko + ITN + emotion)"
    }))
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
    Router::new()
        .route("/openapi.json", get(get_openapi))
        .route("/api/config", get(get_config))
        .route("/api/pet", get(get_pet))
        .route("/api/pet/behavior", get(get_pet_behavior).put(put_pet_behavior))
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
        .route("/api/tools/screenshot/monitors", get(get_screenshot_monitors))
        .route("/api/tools/screenshot/capture", post(post_screenshot_capture))
        .route("/api/tools/accel/probe", get(get_accel_probe))
        .route("/api/tools/chsrc/run", post(post_chsrc))
        .route("/api/ws/events", get(ws_events))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg_path = FsPath::new("config/desk.toml");
    let config = if cfg_path.is_file() {
        DeskConfig::load_from_path(cfg_path)?
    } else {
        DeskConfig::load_default_embedded()?
    };

    let port = config.app.server_port;
    let db_path = std::env::var("DESK_DB").unwrap_or_else(|_| "lilyco_desk.db".to_string());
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
    };

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    println!("Lilyco Desk OpenAPI 3.1 server listening on http://{addr} (spec: /openapi.json)");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, build_router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}
