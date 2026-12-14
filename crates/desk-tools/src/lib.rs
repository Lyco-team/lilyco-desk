pub mod accel;
pub mod chsrc;
pub mod clipboard;

#[cfg(test)]
mod tests {
    use crate::chsrc::run_chsrc;
    use crate::clipboard::ClipboardStore;

    #[test]
    fn clipboard_store_persists_and_rejects_empty() {
        let store = ClipboardStore::open(":memory:", 20).expect("open memory clipboard");
        assert!(store.push("   ", "linux").is_err());

        let saved = store.push("cargo test --workspace", "linux").expect("push ok");
        assert_eq!(saved.content, "cargo test --workspace");
        let list = store.list().expect("list ok");
        assert_eq!(list.len(), 1);
    }

    #[tokio::test]
    async fn chsrc_rejects_disallowed_target() {
        let err = run_chsrc("rm -rf /", true).await;
        assert!(err.is_err());
    }
}
