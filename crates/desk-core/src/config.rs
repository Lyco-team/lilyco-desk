use crate::error::DeskError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AppSection {
    pub default_locale: String,
    pub server_port: u16,
    pub max_clipboard_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PetSection {
    pub default_name: String,
    pub xp_per_keystroke: u32,
    pub coins_per_keystroke: u32,
    pub xp_base_level: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccelTarget {
    pub id: String,
    pub label: String,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccelSection {
    pub timeout_ms: u64,
    pub targets: Vec<AccelTarget>,
}

/// Root externalized TOML config (exception to Rule-of-4 field limit: root config mirror).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeskConfig {
    pub app: AppSection,
    pub pet: PetSection,
    pub accel: AccelSection,
    pub i18n: BTreeMap<String, BTreeMap<String, String>>,
}

impl DeskConfig {
    pub fn load_from_path(path: &Path) -> Result<Self, DeskError> {
        let raw = std::fs::read_to_string(path).map_err(|e| DeskError::ConfigLoad {
            reason: format!("cannot read {}: {e}", path.display()),
        })?;
        toml::from_str(&raw).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid TOML in {}: {e}", path.display()),
        })
    }

    pub fn load_default_embedded() -> Result<Self, DeskError> {
        let embedded = include_str!("../../../config/desk.toml");
        toml::from_str(embedded).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid embedded desk.toml: {e}"),
        })
    }
}
