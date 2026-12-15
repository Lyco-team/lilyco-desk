# Lilyco Desk

> **二次元 Spine 桌面挂机效率搭子 × MechVibes++ 双段机械键盘音效 × Keyviz 按键特效 × 剪贴板/贴图截图 × `chsrc` 换源 & GitHub 加速**

面向 **Steam 买断制 + 创意工坊 UGC** 打造的轻量级 Rust 跨平台桌面效率伴侣。

## 桌面客户端（对标 Moji 交付形态）

- 🖥️ **[桌面客户端交付文档（DESKTOP_CLIENT.md）](docs/DESKTOP_CLIENT.md)** — 原生 WebView 窗口壳（`crates/desk-app`，二进制 `lilyco-desk`）、`desk-server` 静态托管 + 回环安全闸、运行时数据目录播种、Linux AppImage / Windows MSI / macOS DMG / Android ARM64 APK 打包与 CI GUI 冒烟验证。
- 🚀 快速启动：`cd web && bun install && bun run build` → `cargo run -p desk-app --features webview`（开发窗口）；`--headless` 只跑本机服务（默认 `127.0.0.1:4895`）。
- 📦 本机打 AppImage：`cargo build --release -p desk-app --features webview && bash packaging/linux.sh && xvfb-run -a bash packaging/test-linux.sh`。
- 🧰 一键安装 / 系统托盘 / 快捷方式：`curl -fsSL https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.sh | bash`（Linux/macOS）或 `irm https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.ps1 | iex`（Windows）；详见 **[安装与使用教程（INSTALL.md）](docs/INSTALL.md)**。

## 核心文档

- 📋 **[项目立案书（PROJECT_CHARTER.md）](docs/PROJECT_CHARTER.md)** — 产品定位、ROI 模型、六合一功能架构与 M0–M4 里程碑。
- 📚 **[参考来源与开源许可防火墙（REFERENCES_AND_LICENSES.md）](docs/REFERENCES_AND_LICENSES.md)** — 9 个上游参考仓库矩阵（`BongoCat`、`mechvibes`、`MechVibesPlusPlus`、`keyviz`、`snow-shot`、`chsrc`、`SteamTools`、`VPet`、`Ark-Pets`）与商业合规隔离边界。
- 🧭 **[跨平台架构（CROSS_PLATFORM_ARCHITECTURE.md）](docs/CROSS_PLATFORM_ARCHITECTURE.md)** — 跨端 Crate 选型、模块化目录与交付硬线。

## 本地参考源码目录

所有参考项目浅克隆在 `.gitignore`d 的 `references/` 目录中，仅用于架构对照与研究，不纳入本仓库提交。
