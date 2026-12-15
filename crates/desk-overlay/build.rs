fn main() {
    // Windows 上 WebView2LoaderStatic 依赖 advapi32 的事件/注册表符号；
    // wry -> webview2-com-sys 的 build script 只给它自己链接，独立 bin 需要显式补上。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=advapi32");
    }
}
