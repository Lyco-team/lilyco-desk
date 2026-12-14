use thiserror::Error;

/// Structured domain error with explicit code and recovery hint (zero panics / zero unwraps).
#[derive(Debug, Error)]
pub enum DeskError {
    #[error("CONFIG_LOAD_FAILED: {reason} (hint: check config/desk.toml)")]
    ConfigLoad { reason: String },

    #[error("INVALID_INPUT: {field} — {reason}")]
    InvalidInput { field: String, reason: String },

    #[error("STORAGE_FAILED: {reason}")]
    Storage { reason: String },

    #[error("SIDECAR_UNAVAILABLE: {tool} — {hint}")]
    SidecarUnavailable { tool: String, hint: String },

    #[error("NETWORK_PROBE_FAILED: {host} — {reason}")]
    NetworkProbe { host: String, reason: String },
}

impl DeskError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::ConfigLoad { .. } => "CONFIG_LOAD_FAILED",
            Self::InvalidInput { .. } => "INVALID_INPUT",
            Self::Storage { .. } => "STORAGE_FAILED",
            Self::SidecarUnavailable { .. } => "SIDECAR_UNAVAILABLE",
            Self::NetworkProbe { .. } => "NETWORK_PROBE_FAILED",
        }
    }
}
