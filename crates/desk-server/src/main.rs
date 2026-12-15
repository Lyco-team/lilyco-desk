//! `desk-server`：Lilyco Desk 无头 OpenAPI 3.1 本机服务（开发/服务器模式）。
//!
//! 逻辑全部在 `desk_server` 库里，原生桌面壳 `lilyco-desk` 复用同一条启动路径。

#[tokio::main]
async fn main() {
    if let Err(err) = desk_server::run_cli().await {
        eprintln!("[lilyco-desk] 服务启动失败: {err}");
        std::process::exit(1);
    }
}
