pub mod accel;
pub mod arknights;
pub mod brain;
pub mod chsrc;
pub mod clipboard;
pub mod provider;
pub mod screenshot;
pub mod sherpa;
pub mod tts;

#[cfg(test)]
mod tests {
    use crate::chsrc::run_chsrc;
    use crate::clipboard::ClipboardStore;

    #[test]
    fn clipboard_store_persists_pins_searches_and_deletes() {
        let store = ClipboardStore::open(":memory:", 20).expect("open memory clipboard");
        assert!(store.push("   ", "linux").is_err());

        let a = store
            .push("cargo test --workspace", "linux")
            .expect("push a");
        let b = store.push("git status", "windows").expect("push b");
        assert!(store.toggle_pin(b.id).expect("pin b"));

        let filtered = store.list(Some("cargo")).expect("search");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, a.id);

        assert!(store.delete(a.id).expect("delete a"));
        assert_eq!(store.list(None).expect("list").len(), 1);
    }

    #[tokio::test]
    async fn chsrc_rejects_disallowed_target_and_action() {
        assert!(run_chsrc("set", "rm -rf /").await.is_err());
        assert!(run_chsrc("exec", "cargo").await.is_err());
    }

    #[tokio::test]
    async fn provider_sqlite_ro_rejects_write_queries() {
        let def = crate::provider::ProviderToolDef {
            name: "bad_sql".to_string(),
            kind: "sqlite_ro".to_string(),
            description: "test".to_string(),
            endpoint: None,
            fallback_endpoint: None,
            command: None,
            sqlite_db: Some(":memory:".to_string()),
            sqlite_query: Some("DROP TABLE books".to_string()),
            image_dir: None,
            default_arg: None,
        };
        let step = crate::provider::execute_provider_tool(&def, "").await;
        assert!(!step.ok);
    }
}
