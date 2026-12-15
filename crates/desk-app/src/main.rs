//! `lilyco-desk`：Lilyco Desk 桌面主程序（对标 Moji 客户端交付形态）。
//!
//! 同一条 Rust 服务路径同时服务两种宿主：
//! - `--headless` / 无 WebView 特性：只跑本机 HTTP 服务（开发、服务器、自动化验证）。
//! - 默认桌面模式（`webview` 特性）：起本机服务后打开系统原生 WebView 窗口。

#![cfg_attr(
    all(target_os = "windows", feature = "webview"),
    windows_subsystem = "windows"
)]

use desk_core::error::DeskError;
use desk_server::{default_dist, serve_ready, Options};
use std::path::PathBuf;

/// 极简命令行参数（不引入额外解析依赖）。
#[derive(Debug, Clone)]
struct Cli {
    headless: bool,
    port: Option<u16>,
    dist: Option<PathBuf>,
    config: Option<PathBuf>,
    db: Option<String>,
}

fn parse_cli() -> Result<Cli, DeskError> {
    let mut cli = Cli {
        headless: false,
        port: None,
        dist: None,
        config: None,
        db: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--headless" => cli.headless = true,
            "--version" | "-V" => {
                println!("lilyco-desk {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--port" | "-p" => {
                let raw = args.next().ok_or_else(|| DeskError::InvalidInput {
                    field: "port".into(),
                    reason: "--port 需要一个端口号".into(),
                })?;
                let port = raw.parse::<u16>().map_err(|_| DeskError::InvalidInput {
                    field: "port".into(),
                    reason: format!("非法端口: {raw}"),
                })?;
                cli.port = Some(port);
            }
            "--dist" => {
                let raw = args.next().ok_or_else(|| DeskError::InvalidInput {
                    field: "dist".into(),
                    reason: "--dist 需要一个目录".into(),
                })?;
                cli.dist = Some(PathBuf::from(raw));
            }
            "--config" => {
                let raw = args.next().ok_or_else(|| DeskError::InvalidInput {
                    field: "config".into(),
                    reason: "--config 需要一个文件".into(),
                })?;
                cli.config = Some(PathBuf::from(raw));
            }
            "--db" => {
                let raw = args.next().ok_or_else(|| DeskError::InvalidInput {
                    field: "db".into(),
                    reason: "--db 需要一个路径".into(),
                })?;
                cli.db = Some(raw);
            }
            other => {
                return Err(DeskError::InvalidInput {
                    field: "args".into(),
                    reason: format!("未知参数 {other}，用 --help 查看用法"),
                });
            }
        }
    }
    Ok(cli)
}

fn print_help() {
    println!(
        "lilyco-desk {} —— Lilyco Desk 桌面客户端\n\n  \
         --headless       只跑本机服务，不弹出窗口\n  \
         --port <N>       监听回环端口（0=自动挑空闲端口，默认 0 窗口模式 / 4895 headless）\n  \
         --dist <DIR>     前端静态目录（默认找 exe 旁 dist/ 或源码树 web/dist）\n  \
         --config <FILE>  外置配置（默认 DESK_HOME/config/desk.toml → DESK_CONFIG → config/desk.toml → 内嵌）\n  \
         --db <PATH>      SQLite 路径（默认 DESK_DB → 开发目录或 XDG data）",
        env!("CARGO_PKG_VERSION")
    );
}

fn resolve_dist(cli: &Cli) -> PathBuf {
    cli.dist
        .clone()
        .or_else(default_dist)
        .unwrap_or_else(|| PathBuf::from("web/dist"))
}

fn build_options(cli: &Cli, windowed: bool) -> Options {
    let port = cli.port.unwrap_or(if windowed { 0 } else { 4895 });
    Options {
        port,
        dist: resolve_dist(cli),
        config_path: cli.config.clone(),
        db_path: cli.db.clone(),
    }
}

#[cfg(feature = "webview")]
mod desktop {
    use super::{build_options, Cli};
    use desk_core::error::DeskError;
    use desk_server::serve_ready;
    use std::time::Duration;
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    use wry::WebViewBuilder;

    fn failure(msg: impl std::fmt::Display) -> DeskError {
        DeskError::Storage {
            reason: msg.to_string(),
        }
    }

    const ICON_PNG: &[u8] = include_bytes!("../../../packaging/lilyco-desk-256.png");

    fn window_icon() -> Option<tao::window::Icon> {
        let img = image::load_from_memory(ICON_PNG).ok()?;
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        tao::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
    }

    fn open_external(url: &str) {
        #[cfg(target_os = "linux")]
        let mut opener = std::process::Command::new("xdg-open");
        #[cfg(target_os = "macos")]
        let mut opener = std::process::Command::new("open");
        #[cfg(target_os = "windows")]
        let mut opener = {
            let mut cmd = std::process::Command::new("rundll32.exe");
            cmd.arg("url.dll,FileProtocolHandler");
            cmd
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        let mut opener = {
            let _ = url;
            return;
        };
        let target = url.to_string();
        std::thread::spawn(move || {
            let _ = opener.arg(target).status();
        });
    }

    pub fn run(cli: &Cli) -> Result<(), DeskError> {
        let (tx, rx) = std::sync::mpsc::channel::<Result<u16, DeskError>>();
        let opts = build_options(cli, true);
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send(Err(failure(format!("tokio runtime: {e}"))));
                    return;
                }
            };
            runtime.block_on(async {
                let result = serve_ready(opts, |port| {
                    let _ = tx.send(Ok(port));
                })
                .await;
                if let Err(e) = result {
                    let _ = tx.send(Err(e));
                }
            });
        });

        let port = rx
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| failure("本机服务启动超时"))?
            .map_err(|e| failure(format!("本机服务启动失败: {e}")))?;

        let entry = format!("http://127.0.0.1:{port}/");
        let allowed_prefix = entry.clone();
        let event_loop = EventLoop::new();
        let window = WindowBuilder::new()
            .with_title("Lilyco Desk")
            .with_window_icon(window_icon())
            .with_inner_size(LogicalSize::new(1200.0, 820.0))
            .with_min_inner_size(LogicalSize::new(360.0, 560.0))
            .build(&event_loop)
            .map_err(|e| failure(format!("创建窗口失败: {e}")))?;

        let builder = WebViewBuilder::new()
            .with_url(&entry)
            .with_navigation_handler(move |url| {
                if url == "about:blank" || url.starts_with(&allowed_prefix) {
                    return true;
                }
                // 外部 http(s) 链接交给系统浏览器，不把应用主窗口导航走。
                if url.starts_with("http://") || url.starts_with("https://") {
                    open_external(&url);
                }
                false
            })
            .with_new_window_req_handler(|url| {
                if url.starts_with("http://") || url.starts_with("https://") {
                    open_external(&url);
                }
                false
            });

        #[cfg(target_os = "linux")]
        let _webview = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            let vbox = window
                .default_vbox()
                .ok_or_else(|| failure("缺少 GTK 容器"))?;
            builder
                .build_gtk(vbox)
                .map_err(|e| failure(format!("创建 WebView 失败: {e}")))?
        };

        #[cfg(not(target_os = "linux"))]
        let _webview = builder
            .build(&window)
            .map_err(|e| failure(format!("创建 WebView 失败: {e}")))?;

        event_loop.run(move |event, _, flow| {
            *flow = ControlFlow::Wait;
            if let Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } = event
            {
                *flow = ControlFlow::Exit;
            }
        });
    }
}

fn run_headless(cli: &Cli) -> Result<(), DeskError> {
    let opts = build_options(cli, false);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| DeskError::Storage {
            reason: format!("tokio runtime: {e}"),
        })?;
    runtime.block_on(serve_ready(opts, |_| {}))
}

fn main() {
    let cli = match parse_cli() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[lilyco-desk] {e}");
            std::process::exit(2);
        }
    };

    #[cfg(feature = "webview")]
    if !cli.headless {
        if let Err(e) = desktop::run(&cli) {
            eprintln!("[lilyco-desk] 桌面窗口退出: {e}");
            std::process::exit(1);
        }
        return;
    }

    let _ = &cli.headless;
    if let Err(e) = run_headless(&cli) {
        eprintln!("[lilyco-desk] 服务退出: {e}");
        std::process::exit(1);
    }
}
