use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use utoipa::ToSchema;

const ALLOWED_TARGETS: &[&str] = &[
    "pip", "npm", "cargo", "rustup", "go", "brew", "apt", "docker", "ubuntu", "arch",
];

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChsrcOutput {
    pub target: String,
    pub dry_run: bool,
    pub exit_code: i32,
    pub stdout: String,
}

/// External GPL-isolated Sidecar runner for `chsrc` (never statically linked!).
pub async fn run_chsrc(target: &str, dry_run: bool) -> Result<ChsrcOutput, DeskError> {
    let clean = target.trim().to_ascii_lowercase();
    if !ALLOWED_TARGETS.contains(&clean.as_str()) {
        return Err(DeskError::InvalidInput {
            field: "target".to_string(),
            reason: format!("unsupported mirror target '{clean}'"),
        });
    }

    let action = if dry_run { "measure" } else { "set" };
    let output = Command::new("chsrc")
        .arg(action)
        .arg(&clean)
        .output()
        .await
        .map_err(|_| DeskError::SidecarUnavailable {
            tool: "chsrc".to_string(),
            hint: "Install chsrc CLI (https://github.com/RubyMetric/chsrc) into PATH to enable 1-click mirror switching.".to_string(),
        })?;

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if text.is_empty() { err_text } else { text };

    Ok(ChsrcOutput {
        target: clean,
        dry_run,
        exit_code: output.status.code().unwrap_or(-1),
        stdout: combined,
    })
}
