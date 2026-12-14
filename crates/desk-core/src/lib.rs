pub mod config;
pub mod error;
pub mod pet;
pub mod soundpack;

#[cfg(test)]
mod tests {
    use crate::config::DeskConfig;
    use crate::pet::{PetMood, PetState};
    use crate::soundpack::builtin_switch_profiles;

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
        assert_eq!(builtin_switch_profiles().len(), 3);
    }
}
