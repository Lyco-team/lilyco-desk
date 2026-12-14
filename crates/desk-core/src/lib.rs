pub mod config;
pub mod error;
pub mod pet;
pub mod soundpack;

#[cfg(test)]
mod tests {
    use crate::config::DeskConfig;
    use crate::pet::{PetMood, PetState};
    use crate::soundpack::{builtin_switch_profiles, KeyPhase, MechVibesConfig, SoundDefine};

    #[test]
    fn embedded_toml_loads_bilingual_i18n_and_pet_levels_up() {
        let cfg = DeskConfig::load_default_embedded().expect("embedded config must parse");
        assert!(cfg.i18n.contains_key("zh-CN"));
        assert!(cfg.i18n.contains_key("en-US"));
        assert!(!cfg.accel.targets.is_empty());

        let mut pet = PetState::new(&cfg.pet);
        let mut leveled = false;
        for _ in 0..30 {
            if pet.record_keystroke(&cfg.pet) {
                leveled = true;
            }
        }
        assert!(leveled);
        assert!(pet.progress.level >= 2);
        assert!(matches!(pet.mood, PetMood::Typing | PetMood::Excited));
        assert_eq!(builtin_switch_profiles().len(), 4);
    }

    #[test]
    fn mechvibes_plus_plus_config_resolves_down_and_up() {
        let raw = r#"{
            "id": "logi-g502",
            "name": "Logitech G502",
            "key_define_type": "multi",
            "sound": "sound.ogg",
            "defines": {
                "1": "left-down.m4a",
                "01": "left-up.m4a"
            }
        }"#;
        let parsed: MechVibesConfig = serde_json::from_str(raw).expect("parse mechvibes++ json");
        assert!(matches!(
            parsed.resolve("1", KeyPhase::Down),
            Some(SoundDefine::File(f)) if f == "left-down.m4a"
        ));
        assert!(matches!(
            parsed.resolve("1", KeyPhase::Up),
            Some(SoundDefine::File(f)) if f == "left-up.m4a"
        ));
    }
}
