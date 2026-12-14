use desk_core::config::AccelTarget;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProbeResult {
    pub id: String,
    pub label: String,
    pub resolved_ip: Option<String>,
    pub latency_ms: Option<u64>,
}

/// Pure-Rust cross-platform TCP direct-IP probe (works identically on Windows, Linux, Android).
pub async fn probe_target(target: &AccelTarget, timeout_ms: u64) -> ProbeResult {
    let addr = format!("{}:{}", target.host, target.port);
    let started = Instant::now();
    let timeout = Duration::from_millis(timeout_ms.max(300));

    match tokio::time::timeout(timeout, TcpStream::connect(&addr)).await {
        Ok(Ok(stream)) => {
            let ip = stream.peer_addr().ok().map(|a| a.ip().to_string());
            let ms = started.elapsed().as_millis() as u64;
            ProbeResult {
                id: target.id.clone(),
                label: target.label.clone(),
                resolved_ip: ip,
                latency_ms: Some(ms),
            }
        }
        _ => ProbeResult {
            id: target.id.clone(),
            label: target.label.clone(),
            resolved_ip: None,
            latency_ms: None,
        },
    }
}
