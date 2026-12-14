use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use desk_core::{
    config::{AccelSection, AccelTarget, AppSection, DeskConfig, PetSection},
    error::DeskError,
    pet::{PetMood, PetProgress, PetState},
    soundpack::{builtin_switch_profiles, KeyPhase, SwitchProfile},
};
use desk_tools::{
    accel::{probe_target, ProbeResult},
    chsrc::{run_chsrc, ChsrcOutput},
    clipboard::{ClipEntry, ClipboardStore},
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use utoipa::{OpenApi, ToSchema};

#[derive(Clone)]
struct AppState {
    config: Arc<DeskConfig>,
    pet: Arc<Mutex<PetState>>,
    clipboard: ClipboardStore,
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
    let body = ApiErrorBody {
        code: err.code().to_string(),
        message: err.to_string(),
    };
    (status, Json(body))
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

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PushClipboardRequest {
    content: String,
    source_os: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ChsrcRequest {
    target: String,
    dry_run: bool,
}

#[derive(Debug, Serialize, ToSchema)]
struct ConfigResponse {
    config: DeskConfig,
    switches: Vec<SwitchProfile>,
    platform_os: String,
}

#[derive(OpenApi)]
#[openapi(
    paths(
        get_config,
        get_pet,
        post_keystroke,
        get_clipboard,
        post_clipboard,
        get_accel_probe,
        post_chsrc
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
        ProbeResult,
        ChsrcRequest,
        ChsrcOutput,
        ConfigResponse,
        ApiErrorBody
    )),
    info(
        title = "Lilyco Desk OpenAPI 3.1",
        version = "0.1.0",
        description = "Cross-platform (Windows/Linux/Android) headless Rust backend for Lilyco Desk"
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
            reason: "pet state lock poisoned".to_string(),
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
    if label.is_empty() || label.len() > 24 {
        return error_response(DeskError::InvalidInput {
            field: "key_label".to_string(),
            reason: "key_label must be 1..=24 chars".to_string(),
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
async fn get_clipboard(State(state): State<AppState>) -> impl IntoResponse {
    match state.clipboard.list() {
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

#[utoipa::path(get, path = "/api/tools/accel/probe", responses((status = 200, body = [ProbeResult])))]
async fn get_accel_probe(State(state): State<AppState>) -> impl IntoResponse {
    let timeout = state.config.accel.timeout_ms;
    let mut results = Vec::with_capacity(state.config.accel.targets.len());
    for target in &state.config.accel.targets {
        results.push(probe_target(target, timeout).await);
    }
    Json(results)
}

#[utoipa::path(
    post,
    path = "/api/tools/chsrc/run",
    request_body = ChsrcRequest,
    responses((status = 200, body = ChsrcOutput), (status = 503, body = ApiErrorBody))
)]
async fn post_chsrc(Json(req): Json<ChsrcRequest>) -> impl IntoResponse {
    match run_chsrc(&req.target, req.dry_run).await {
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

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/openapi.json", get(get_openapi))
        .route("/api/config", get(get_config))
        .route("/api/pet", get(get_pet))
        .route("/api/pet/keystroke", post(post_keystroke))
        .route("/api/clipboard", get(get_clipboard).post(post_clipboard))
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
    let cfg_path = Path::new("config/desk.toml");
    let config = if cfg_path.is_file() {
        DeskConfig::load_from_path(cfg_path)?
    } else {
        DeskConfig::load_default_embedded()?
    };

    let port = config.app.server_port;
    let db_path = std::env::var("DESK_DB").unwrap_or_else(|_| "lilyco_desk.db".to_string());
    let clipboard = ClipboardStore::open(&db_path, config.app.max_clipboard_items)?;
    let pet = PetState::new(&config.pet);
    let (events_tx, _) = broadcast::channel(128);

    let state = AppState {
        config: Arc::new(config),
        pet: Arc::new(Mutex::new(pet)),
        clipboard,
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
