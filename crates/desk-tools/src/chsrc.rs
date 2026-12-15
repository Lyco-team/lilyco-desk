use desk_core::error::DeskError;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::process::Command;
use utoipa::ToSchema;

const ALLOWED_ACTIONS: &[&str] = &["ls", "measure", "get", "set", "reset"];

const ALLOWED_TARGETS: &[&str] = &[
    "pip", "npm", "yarn", "pnpm", "cargo", "rustup", "go", "brew", "apt", "docker", "ubuntu",
    "debian", "arch", "fedora", "conda", "flutter", "maven", "nuget", "ruby", "composer",
];

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChsrcOutput {
    pub action: String,
    pub target: String,
    pub exit_code: i32,
    pub stdout: String,
}

fn resolve_chsrc_bin() -> PathBuf {
    let local_sidecar = PathBuf::from("references/chsrc/chsrc");
    if local_sidecar.is_file() {
        return local_sidecar;
    }
    PathBuf::from("chsrc")
}

/// Full 1:1 external GPL-isolated Sidecar runner for `chsrc` (`ls`, `measure`, `get`, `set`, `reset`).
pub async fn run_chsrc(action: &str, target: &str) -> Result<ChsrcOutput, DeskError> {
    let act = action.trim().to_ascii_lowercase();
    if !ALLOWED_ACTIONS.contains(&act.as_str()) {
        return Err(DeskError::InvalidInput {
            field: "action".to_string(),
            reason: format!("unsupported chsrc action '{act}'"),
        });
    }

    let clean_target = target.trim().to_ascii_lowercase();
    if !clean_target.is_empty() && !ALLOWED_TARGETS.contains(&clean_target.as_str()) {
        return Err(DeskError::InvalidInput {
            field: "target".to_string(),
            reason: format!("unsupported mirror target '{clean_target}'"),
        });
    }
    if act != "ls" && clean_target.is_empty() {
        return Err(DeskError::InvalidInput {
            field: "target".to_string(),
            reason: "target is required for this action".to_string(),
        });
    }

    let bin = resolve_chsrc_bin();
    let mut cmd = Command::new(&bin);
    cmd.arg(&act);
    if !clean_target.is_empty() {
        cmd.arg(&clean_target);
    }

    let output = cmd
        .output()
        .await
        .map_err(|_| DeskError::SidecarUnavailable {
            tool: "chsrc".to_string(),
            hint: "Install chsrc CLI into PATH or compile references/chsrc/chsrc".to_string(),
        })?;

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err_text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if text.is_empty() { err_text } else { text };

    Ok(ChsrcOutput {
        action: act,
        target: clean_target,
        exit_code: output.status.code().unwrap_or(-1),
        stdout: combined,
    })
}
