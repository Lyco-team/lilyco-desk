pub mod accel;
pub mod arknights;
pub mod brain;
pub mod chsrc;
pub mod clipboard;
pub mod screenshot;

#[cfg(test)]
mod tests {
    use crate::chsrc::run_chsrc;
    use crate::clipboard::ClipboardStore;

    #[test]
    fn clipboard_store_persists_pins_searches_and_deletes() {
        let store = ClipboardStore::open(":memory:", 20).expect("open memory clipboard");
        assert!(store.push("   ", "linux").is_err());

        let a = store.push("cargo test --workspace", "linux").expect("push a");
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
}
