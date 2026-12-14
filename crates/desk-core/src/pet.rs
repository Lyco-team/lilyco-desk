use crate::config::PetSection;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PetMood {
    Chill,
    Typing,
    Excited,
}

/// Progress sub-value object (Rule of 4: <= 4 fields per domain struct).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PetProgress {
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub coins: u64,
}

/// Idle desktop pet domain state (Rule of 4: 4 fields).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PetState {
    pub name: String,
    pub mood: PetMood,
    pub keystrokes: u64,
    pub progress: PetProgress,
}

impl PetState {
    pub fn new(cfg: &PetSection) -> Self {
        Self {
            name: cfg.default_name.clone(),
            mood: PetMood::Chill,
            keystrokes: 0,
            progress: PetProgress {
                level: 1,
                xp: 0,
                xp_next: cfg.xp_base_level.max(20),
                coins: 0,
            },
        }
    }

    /// Apply a keystroke (Key-Down) to advance idle pet XP, coins, and mood.
    pub fn record_keystroke(&mut self, cfg: &PetSection) -> bool {
        self.keystrokes = self.keystrokes.saturating_add(1);
        self.progress.coins = self
            .progress
            .coins
            .saturating_add(u64::from(cfg.coins_per_keystroke));
        self.progress.xp = self.progress.xp.saturating_add(cfg.xp_per_keystroke);

        let mut leveled_up = false;
        while self.progress.xp >= self.progress.xp_next {
            self.progress.xp -= self.progress.xp_next;
            self.progress.level = self.progress.level.saturating_add(1);
            self.progress.xp_next = self.progress.xp_next.saturating_add(50);
            leveled_up = true;
        }
        self.mood = if leveled_up {
            PetMood::Excited
        } else {
            PetMood::Typing
        };
        leveled_up
    }
}
