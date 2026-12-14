use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeyPhase {
    Down,
    Up,
}

/// MechVibes++ compatible dual-phase (Key-Down + Key-Up) mechanical switch profile.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SwitchProfile {
    pub id: String,
    pub name: String,
    pub down_freq_hz: u32,
    pub up_freq_hz: u32,
}

pub fn builtin_switch_profiles() -> Vec<SwitchProfile> {
    vec![
        SwitchProfile {
            id: "cherry-blue-pp".to_string(),
            name: "Cherry MX Blue (Key-Down + Key-Up)".to_string(),
            down_freq_hz: 1950,
            up_freq_hz: 2650,
        },
        SwitchProfile {
            id: "holy-panda-thock".to_string(),
            name: "Holy Panda Thock (麻将音双段)".to_string(),
            down_freq_hz: 620,
            up_freq_hz: 980,
        },
        SwitchProfile {
            id: "cherry-red-linear".to_string(),
            name: "Cherry MX Red Linear (静音红轴)".to_string(),
            down_freq_hz: 480,
            up_freq_hz: 720,
        },
    ]
}
