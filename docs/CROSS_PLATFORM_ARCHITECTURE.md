# Lilyco Desk — 跨平台架构与 `lib.rs` / `awesome-rust` 生态选型

> **目标平台**：Windows (x86_64) · Linux (x86_64 / Wayland & X11) · Android (aarch64 via Tauri v2 Mobile / Responsive WebView)  
> **工程规范**：严格遵守 `lyco_dev` 六大铁律（零 `.unwrap()`、四原则、TOML 外置配置与双语、OpenAPI 3.1 前后端解耦、纯 Rust TLS、GitHub Actions 全端 CI）。

---

## 1. `lib.rs` & `crates.io` 跨平台 Crate 选型矩阵（2026-12 实测核验）

| 能力域 | 选定 Crate | 版本 | 下载量 (crates.io) | 许可证 | Win | Linux | Android | 说明与降级策略 |
| :--- | :--- | :--- | ---: | :--- | :---: | :---: | :---: | :--- |
| **跨端宿主壳** | [`tauri`](https://lib.rs/crates/tauri) | `2.13.1` | 54.2M | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 单一套代码支持 Windows/Linux 透明穿透桌宠 + Android 原生 Mobile App |
| **低延迟音频** | [`rodio`](https://lib.rs/crates/rodio) (`cpal`) | `0.23.0` | 15.8M | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 底层 WASAPI / ALSA-PipeWire / Android Oboe；前端同步提供 Web Audio 零依赖兜底 |
| **跨平台剪贴板** | [`arboard`](https://lib.rs/crates/arboard) + `tauri-plugin-clipboard-manager` | `3.7.0` | 81.9M | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 桌面走 `arboard`，Android 走 Tauri Mobile 插件 + SQLite 跨端同步历史 |
| **跨平台截图** | [`xcap`](https://lib.rs/crates/xcap) | `0.10.1` | 3.5M | Apache-2.0 | ✅ | ✅ | ⏳ | 原生支持 Windows + Linux (X11 & Wayland)；Android 通过 `#[cfg(target_os = "android")]` 降级到系统相册/剪贴板导入 |
| **网络与直连探测** | [`reqwest`](https://lib.rs/crates/reqwest) (`rustls-tls`) + [`hickory-resolver`](https://lib.rs/crates/hickory-resolver) | `0.12` / `0.26.4` | 115.6M | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 100% 纯 Rust TLS 与 DNS 解析，零 OpenSSL C 依赖，无痛交叉编译 |
| **无头 REST & 契约** | [`axum`](https://lib.rs/crates/axum) + [`utoipa`](https://lib.rs/crates/utoipa) | `0.8` / `5.x` | — | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 自动生成 `GET /openapi.json`（OpenAPI 3.1），前后端零信任强类型解耦 |
| **持久化与错误** | [`rusqlite`](https://lib.rs/crates/rusqlite) (`bundled`) + [`thiserror`](https://lib.rs/crates/thiserror) + [`toml`](https://lib.rs/crates/toml) | `0.32` / `2.x` | — | MIT / Apache-2.0 | ✅ | ✅ | ✅ | 内置 SQLite WAL 断电安全 + 结构化错误码 + 外置 TOML 配置与双语 |

---

## 2. ≤ 4×4 模块化目录结构（Cargo Workspace）

```text
lilyco-desk/
├── config/          # 外置业务配置与中英双语 i18n（desk.toml）
├── crates/
│   ├── desk-core/   # 纯领域内核（Pet 状态机、MechVibes++ 双段音效模型、TOML/i18n、DeskError）
│   ├── desk-tools/  # 跨平台工具适配器（SQLite 剪贴板、chsrc 外部 Sidecar、GitHub/Steam 测速）
│   ├── desk-server/ # lib: Axum REST + OpenAPI 3.1 + 静态托管 + 回环安全闸；bin: 开发服务
│   └── desk-app/    # bin `lilyco-desk`：tao/wry 原生 WebView 窗口壳 + --headless 模式
├── android/         # 独立 workspace：JNI cdylib + 纯 Framework WebView 壳 + 命令行 APK 打包
├── packaging/       # AppImage / MSI / DMG 打包脚本与 Linux GUI 冒烟测试
├── config/          # 外置业务配置与中英双语 i18n（desk.toml / voice.toml / providers）
├── docs/            # 立案书、参考来源防火墙、架构与桌面交付文档
└── web/             # React + TS + Tailwind 四断点响应式前端（PC 桌面 / Android 手机通吃）
```

---

## 3. 跨端交付 7 条硬线落实

1. **禁止隐式横向滚动导航**：移动端使用底部固定 TabBar + 网格布局，四断点（`320px / 390px / 768px / 1440px`）零横向溢出。
2. **触控与安全区**：移动端输入字号 `≥ 16px`、按钮热区 `≥ 44px`（`min-h-11`）、底部预留 `env(safe-area-inset-bottom)`。
3. **完整中英双语（零残留）**：所有文案由 `config/desk.toml` 下发，支持一键切换 `zh-CN / en-US` 并保留当前状态。
4. **严格许可边界**：核心 Workspace 100% MIT/Apache-2.0；`chsrc` 仅以白名单外部子进程调用，绝不静态链接 GPL 源码。

---

## 4. 桌面客户端落地形态（m20，2026-12-15）

- **宿主壳最终实现**：不是直接依赖 Tauri v2 全家桶，而是与 Moji 对齐的轻量 `tao` + `wry`（`crates/desk-app`，`webview` feature 可选），同一份 `desk_server::serve_ready` 同时服务桌面窗口、Android JNI WebView 与 `--headless` 自动化。
- **静态托管与安全**：`desk-server` 内置前端 `dist/` 托管、SPA 兜底、`/api/*` JSON 404；回环 Host 校验与跨站 Origin 写操作拦截组成本机服务安全闸。
- **运行时数据目录**：安装版自动播种配置与模型目录到 `DESK_HOME` / XDG 配置目录，已存在文件不覆盖；开发模式保持仓库目录。
- **四端交付**：Linux AppImage（CI 真实窗口冒烟）、Windows MSI（CI `windows-latest` 安装/启动/卸载）、macOS DMG（CI `macos-latest`）、Android ARM64 APK（NDK 交叉编译 + `apksigner verify`）。详见 [DESKTOP_CLIENT.md](DESKTOP_CLIENT.md)。
