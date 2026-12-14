use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
#[cfg(feature = "embedded-llama")]
use serde::Serialize;
use std::{net::SocketAddr, path::PathBuf};
#[cfg(feature = "embedded-llama")]
use std::sync::Arc;
use tower_http::cors::CorsLayer;

#[derive(Clone)]
struct LlmState {
    model_path: PathBuf,
    model_name: String,
    #[cfg(feature = "embedded-llama")]
    backend: Arc<llama_cpp_2::llama_backend::LlamaBackend>,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionsReq {
    #[serde(default)]
    model: Option<String>,
    messages: Vec<ChatMessage>,
    #[serde(default = "default_max_tokens")]
    max_tokens: u32,
}

fn default_max_tokens() -> u32 {
    256
}

#[cfg(feature = "embedded-llama")]
#[derive(Debug, Serialize)]
struct ChatCompletionsResp {
    id: String,
    object: String,
    model: String,
    choices: Vec<ChatChoice>,
}

#[cfg(feature = "embedded-llama")]
#[derive(Debug, Serialize)]
struct ChatChoice {
    index: usize,
    message: ChatReplyMessage,
    finish_reason: String,
}

#[cfg(feature = "embedded-llama")]
#[derive(Debug, Serialize)]
struct ChatReplyMessage {
    role: String,
    content: String,
}

async fn get_models(State(state): State<LlmState>) -> impl IntoResponse {
    Json(serde_json::json!({
        "object": "list",
        "data": [{
            "id": state.model_name,
            "object": "model",
            "owned_by": "openbmb-embedded-llama-cpp",
            "model_path": state.model_path.to_string_lossy(),
            "embedded_llama_enabled": cfg!(feature = "embedded-llama"),
        }]
    }))
}

#[cfg(feature = "embedded-llama")]
fn run_embedded_llama_inference(
    backend: &llama_cpp_2::llama_backend::LlamaBackend,
    model_path: &std::path::Path,
    prompt: &str,
    max_tokens: u32,
) -> Result<String, String> {
    use llama_cpp_2::{
        context::params::LlamaContextParams,
        llama_batch::LlamaBatch,
        model::{params::LlamaModelParams, AddBos, LlamaModel},
        sampling::LlamaSampler,
    };
    use std::num::NonZeroU32;

    if !model_path.is_file() {
        return Err(format!(
            "GGUF model file not found at {}",
            model_path.display()
        ));
    }

    let model_params = LlamaModelParams::default();
    let model = LlamaModel::load_from_file(backend, model_path, &model_params)
        .map_err(|e| format!("load gguf failed: {e}"))?;

    let ctx_params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(2048));
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| format!("create llama context failed: {e}"))?;

    let tokens = model
        .str_to_token(prompt, AddBos::Always)
        .map_err(|e| format!("tokenize failed: {e}"))?;

    let mut batch = LlamaBatch::new(2048, 1);
    let last_idx = tokens.len().saturating_sub(1) as i32;
    for (i, token) in tokens.iter().enumerate() {
        let is_last = i as i32 == last_idx;
        batch
            .add(*token, i as i32, &[0], is_last)
            .map_err(|e| format!("batch add: {e}"))?;
    }
    ctx.decode(&mut batch)
        .map_err(|e| format!("prompt decode failed: {e}"))?;

    let mut sampler = LlamaSampler::chain_simple([
        LlamaSampler::temp(0.45),
        LlamaSampler::dist(42),
    ]);
    let mut output = String::new();
    let mut n_cur = tokens.len() as i32;
    let max_gen = max_tokens.clamp(32, 512) as i32;

    for _ in 0..max_gen {
        let token = sampler.sample(&ctx, batch.n_tokens() - 1);
        sampler.accept(token);
        if model.is_eog_token(token) {
            break;
        }
        if let Ok(piece) = model.token_to_str(token, llama_cpp_2::model::Special::Tokenize) {
            if piece.contains("<|im_end|>") || piece.contains("</s>") {
                break;
            }
            output.push_str(&piece);
        }
        batch.clear();
        batch
            .add(token, n_cur, &[0], true)
            .map_err(|e| format!("gen batch add: {e}"))?;
        ctx.decode(&mut batch)
            .map_err(|e| format!("gen decode failed: {e}"))?;
        n_cur += 1;
    }

    Ok(output.trim().to_string())
}

async fn post_chat_completions(
    State(state): State<LlmState>,
    Json(req): Json<ChatCompletionsReq>,
) -> impl IntoResponse {
    // Format ChatML prompt (native format for OpenBMB MiniCPM4-0.5B)
    let mut prompt = String::new();
    for m in &req.messages {
        prompt.push_str(&format!("<|im_start|>{}\n{}<|im_end|>\n", m.role, m.content));
    }
    prompt.push_str("<|im_start|>assistant\n");

    #[cfg(feature = "embedded-llama")]
    {
        let backend = Arc::clone(&state.backend);
        let model_path = state.model_path.clone();
        let max_tokens = req.max_tokens;
        let res = tokio::task::spawn_blocking(move || {
            run_embedded_llama_inference(&backend, &model_path, &prompt, max_tokens)
        })
        .await;

        match res {
            Ok(Ok(text)) => {
                return Json(ChatCompletionsResp {
                    id: "desk-llama-embedded".to_string(),
                    object: "chat.completion".to_string(),
                    model: req.model.unwrap_or_else(|| state.model_name.clone()),
                    choices: vec![ChatChoice {
                        index: 0,
                        message: ChatReplyMessage {
                            role: "assistant".to_string(),
                            content: text,
                        },
                        finish_reason: "stop".to_string(),
                    }],
                })
                .into_response();
            }
            Ok(Err(e)) => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(serde_json::json!({ "error": e })),
                )
                    .into_response();
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": format!("inference join error: {e}") })),
                )
                    .into_response();
            }
        }
    }

    #[cfg(not(feature = "embedded-llama"))]
    {
        let _ = (prompt, req.max_tokens, &req.model, &state.model_path);
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "error": "desk-llm built without `--features embedded-llama`. Rebuild with `cargo build -p desk-llm --release --features embedded-llama`"
            })),
        )
            .into_response()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let model_path = PathBuf::from(
        std::env::var("DESK_GGUF_PATH")
            .unwrap_or_else(|_| "local_models/MiniCPM4-0.5B-Q4_K_M.gguf".to_string()),
    );
    let model_name = std::env::var("DESK_LLM_MODEL")
        .unwrap_or_else(|_| "MiniCPM4-0.5B-Q4_K_M".to_string());
    let port: u16 = std::env::var("DESK_LLM_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4897);

    #[cfg(feature = "embedded-llama")]
    let backend = Arc::new(
        llama_cpp_2::llama_backend::LlamaBackend::init()
            .map_err(|e| format!("init llama.cpp backend: {e}"))?,
    );

    let state = LlmState {
        model_path,
        model_name,
        #[cfg(feature = "embedded-llama")]
        backend,
    };

    let app = Router::new()
        .route("/v1/models", get(get_models))
        .route("/v1/chat/completions", post(post_chat_completions))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    println!("Lilyco Desk Embedded llama.cpp server listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
