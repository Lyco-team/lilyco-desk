//! Android JNI 入口：在 App 进程内起 Lilyco Desk 的本机服务。
//!
//! 与桌面 `lilyco-desk` 完全同一条装配路径（`desk_server::serve_ready`），只是
//! 不打开原生窗口 —— WebView 由 Java 层指向 127.0.0.1 动态端口。
//!
//! Java 层在 `System.loadLibrary()` 之前用 `android.system.Os.setenv` 设置：
//!   HOME      应用私有 filesDir
//!   TMPDIR    应用私有 cacheDir / 外部私有下载目录（std::env::temp_dir）
//!   DESK_HOME 应用私有 filesDir/.config/lilyco-desk（配置、SQLite、模型缓存都落这里）
//!   DESK_DIST 从 assets 解出的 dist/ 绝对路径
//!
//! 因此 JNI 函数不解析任何 jstring，前两个参数只是签名占位。

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

static STARTED: OnceLock<u16> = OnceLock::new();

/// Java_dev_lilyco_desk_MainActivity_nativeStart()
/// static native int nativeStart(); —— 幂等，可重复调用。
#[no_mangle]
pub extern "C" fn Java_dev_lilyco_desk_MainActivity_nativeStart(
    _env: *mut c_void,
    _thiz: *mut c_void,
) -> i32 {
    i32::from(*STARTED.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .name("desk-server".into())
            .spawn(move || run_server(tx))
            .is_err()
        {
            return 0;
        }
        rx.recv_timeout(std::time::Duration::from_secs(15))
            .unwrap_or(0)
    }))
}

fn env_path(name: &str) -> Option<PathBuf> {
    let value = std::env::var(name).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn run_server(tx: std::sync::mpsc::Sender<u16>) {
    let port = 0u16;
    let dist = env_path("DESK_DIST")
        .or_else(desk_server::default_dist)
        .unwrap_or_else(|| PathBuf::from("dist"));
    eprintln!(
        "[desk/android] port={port} dist={}",
        dist.display()
    );

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("[desk/android] 无法创建 tokio runtime: {err}");
            return;
        }
    };

    if let Err(err) = runtime.block_on(desk_server::serve_ready(
        desk_server::Options {
            port,
            dist,
            config_path: None,
            db_path: None,
        },
        |port| {
            let _ = tx.send(port);
        },
    )) {
        eprintln!("[desk/android] 本机服务退出: {err}");
    }
}
