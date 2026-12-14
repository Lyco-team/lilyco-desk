use desk_core::config::AccelTarget;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::net::{lookup_host, TcpStream};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProbeResult {
    pub id: String,
    pub label: String,
    pub host: String,
    pub resolved_ip: Option<String>,
    pub latency_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccelReport {
    pub results: Vec<ProbeResult>,
    pub hosts_block: String,
}

/// Watt Toolkit-style multi-IP DNS lookup + latency race (Windows, Linux, Android).
pub async fn probe_target(target: &AccelTarget, timeout_ms: u64) -> ProbeResult {
    let addr = format!("{}:{}", target.host, target.port);
    let timeout = Duration::from_millis(timeout_ms.max(300));

    let addrs: Vec<_> = match tokio::time::timeout(timeout, lookup_host(&addr)).await {
        Ok(Ok(iter)) => iter.take(4).collect(),
        _ => Vec::new(),
    };

    let mut best_ip: Option<String> = None;
    let mut best_ms: Option<u64> = None;

    for sock in addrs {
        let started = Instant::now();
        if let Ok(Ok(_)) = tokio::time::timeout(timeout, TcpStream::connect(sock)).await {
            let ms = started.elapsed().as_millis() as u64;
            if best_ms.is_none_or(|prev| ms < prev) {
                best_ms = Some(ms);
                best_ip = Some(sock.ip().to_string());
            }
        }
    }

    ProbeResult {
        id: target.id.clone(),
        label: target.label.clone(),
        host: target.host.clone(),
        resolved_ip: best_ip,
        latency_ms: best_ms,
    }
}

pub async fn probe_all_with_hosts(targets: &[AccelTarget], timeout_ms: u64) -> AccelReport {
    let mut results = Vec::with_capacity(targets.len());
    let mut hosts_lines = vec!["# Lilyco Desk Direct-IP Acceleration Block".to_string()];

    for t in targets {
        let r = probe_target(t, timeout_ms).await;
        if let Some(ip) = &r.resolved_ip {
            hosts_lines.push(format!("{ip:<18} {}", r.host));
        }
        results.push(r);
    }

    AccelReport {
        results,
        hosts_block: hosts_lines.join("\n"),
    }
}
