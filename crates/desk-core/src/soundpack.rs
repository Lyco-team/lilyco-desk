use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeyPhase {
    Down,
    Up,
}

/// MechVibes++ compatible dual-phase (Key-Down + Key-Up) switch & mouse profile.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SwitchProfile {
    pub id: String,
    pub name: String,
    pub down_freq_hz: u32,
    pub up_freq_hz: u32,
    pub pack_url: Option<String>,
    pub kind: String, // "keyboard" | "mouse"
}

/// 1:1 MechVibes / MechVibes++ `config.json` entry (slice `[start_ms, dur_ms]` or multi filename).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SoundDefine {
    Slice([u32; 2]),
    File(String),
}

/// 1:1 MechVibes / MechVibes++ `config.json` schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MechVibesConfig {
    pub id: String,
    pub name: String,
    pub key_define_type: String,
    pub sound: Option<String>,
    pub defines: BTreeMap<String, Option<SoundDefine>>,
}

impl MechVibesConfig {
    /// Resolve MechVibes++ Key-Down (`code`) or Key-Up (`"0" + code`) sound definition.
    pub fn resolve(&self, key_code: &str, phase: KeyPhase) -> Option<&SoundDefine> {
        if phase == KeyPhase::Up {
            let up_key = format!("0{key_code}");
            if let Some(Some(def)) = self.defines.get(&up_key) {
                return Some(def);
            }
        }
        self.defines.get(key_code).and_then(|v| v.as_ref())
    }
}

pub fn builtin_switch_profiles() -> Vec<SwitchProfile> {
    vec![
        SwitchProfile {
            id: "eg-oreo".to_string(),
            name: "EG Oreo 麻将音 (MechVibes v3.5 双段 OGG)".to_string(),
            down_freq_hz: 720,
            up_freq_hz: 1080,
            pack_url: Some("/soundpacks/eg-oreo".to_string()),
            kind: "keyboard".to_string(),
        },
        SwitchProfile {
            id: "cherrymx-blue-pbt".to_string(),
            name: "Cherry MX Blue PBT (Real MechVibes OGG)".to_string(),
            down_freq_hz: 1950,
            up_freq_hz: 2650,
            pack_url: Some("/soundpacks/cherrymx-blue-pbt".to_string()),
            kind: "keyboard".to_string(),
        },
        SwitchProfile {
            id: "logi-g502".to_string(),
            name: "Logitech G502 Lightspeed (Real Mouse M4A)".to_string(),
            down_freq_hz: 1450,
            up_freq_hz: 2100,
            pack_url: Some("/soundpacks/logi-g502".to_string()),
            kind: "mouse".to_string(),
        },
        SwitchProfile {
            id: "holy-panda-thock".to_string(),
            name: "Holy Panda Thock (Synth Dual-Phase)".to_string(),
            down_freq_hz: 620,
            up_freq_hz: 980,
            pack_url: None,
            kind: "keyboard".to_string(),
        },
        SwitchProfile {
            id: "cherry-red-linear".to_string(),
            name: "Cherry MX Red Linear (Synth Quiet)".to_string(),
            down_freq_hz: 480,
            up_freq_hz: 720,
            pack_url: None,
            kind: "keyboard".to_string(),
        },
    ]
}
