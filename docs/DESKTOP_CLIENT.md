# Lilyco Desk 桌面客户端（对标 Moji 交付形态）

> 目标：把 Lilyco Desk 从「浏览器里的开发工具」升级成一个**可安装、可离线启动、有原生窗口的系统桌面应用**，并在 Windows / Linux / macOS / Android 四端共用同一套 Rust 服务与同一份前端 `dist/`。

## 1. 架构总览

```text
┌──────────────────────────── 同一份 Rust 服务 ────────────────────────────┐
│  desk-core (配置 / 领域模型 / i18n)                                        │
│  desk-tools (剪贴板 / 大脑 / Arknights / 语音 / chsrc / 截图 ...)          │
│  desk-server (lib: Axum 路由 + OpenAPI + 静态托管 + 回环安全闸)            │
└───────────────┬───────────────────────────────┬──────────────────────────┘
                │ Options + serve_ready(port)   │
      ┌─────────┴──────────┐          ┌─────────┴──────────────┐
      │ crates/desk-app    │          │ android/ (JNI cdylib)  │
      │ bin: lilyco-desk   │          │ libdesk_android.so     │
      │ ┌ desktop (wry)    │          │ WebView -> 127.0.0.1   │
      │ └ --headless       │          │ assets/dist.zip 解包   │
      └─────────┬──────────┘          └─────────┬──────────────┘
                │                               │
        web/dist（同一份前端构建产物，由 desk-server 静态托管）
```

- **单一服务装配**：`desk_server::serve_ready(Options, on_ready)` 同时被桌面壳、Android JNI、`desk-server` 开发二进制调用。
- **运行时数据目录**（`crates/desk-server/src/home.rs`）：
  - 开发模式（cwd 有 `config/desk.toml`）→ 沿用仓库目录，不改 cwd；
  - 安装版 → `DESK_HOME` → `$XDG_CONFIG_HOME/lilyco-desk` → `~/.config/lilyco-desk`，自动播种内嵌 `config/desk.toml`、`config/voice.toml`、`config/providers/*.toml`（已存在不覆盖）与 `local_models/`、`local_ark_cache/`；
  - 相对路径（dist / config / db）在切 cwd 前统一转绝对路径。
- **首启桌宠兜底**：尚未下载任何明日方舟干员 Spine 资源时，`SpinePetCanvas` 自动改用随包的 Spine 4.2 示例角色（`web/public/spine/hero`）渲染，下载后再切回 Arknights Spine 3.8；空白画布 + 报错不再出现在第一屏。
- **回环安全闸**：`Host` 必须是 `localhost` / `127.0.0.1` / `[::1]`，否则 403；非 GET/HEAD/OPTIONS 且带跨站 `Origin` 也拒绝（`/api/ws` 例外）。静态托管对 `/api/*` 未命中返回 JSON 404，其余走 SPA 兜底，`..` 路径 403。

## 2. 桌面壳 `crates/desk-app`

| 项 | 说明 |
| --- | --- |
| 二进制 | `lilyco-desk`（`desk-app`） |
| 特性 | `default = []`；`webview = ["dep:tao", "dep:wry", "dep:image", "dep:tray-icon", ...平台自启/消息泵依赖]`（无特性时自动退化为纯服务，便于服务器/CI 检查） |
| CLI | `--headless`、`--minimized`、`--port <N>`、`--dist <DIR>`、`--config <FILE>`、`--db <PATH>`、`--version`、`--help` |
| 端口 | 窗口模式默认 `0`（系统挑空闲回环端口，日志打印 `Lilyco Desk server listening on http://127.0.0.1:<port>`）；`--headless` 默认 `4895` |
| 窗口 | `tao` 窗口标题 `Lilyco Desk`，默认 1200×820，最小 360×560，标题栏/任务栏窗口图标来自内嵌的 `packaging/lilyco-desk-256.png` |
| 导航白名单 | 仅同端口回环 origin；外链 `http(s)` 交给系统浏览器（`xdg-open` / `open` / `rundll32.exe url.dll,FileProtocolHandler`），不把主窗口带走 |
| 系统托盘 | `crates/desk-app/src/tray.rs`：`tray-icon 0.25.1`（`ksni` 纯 Rust D-Bus StatusNotifierItem，无 GTK3/libappindicator），菜单文案来自 `config/desk.toml` 的 `tray_*` i18n；左键显示主窗口，菜单「打开主界面 / 弹出置顶桌宠 / 开机自启 / 退出」；有托盘时关闭按钮隐藏到托盘，托盘不可用自动降级普通窗口 |
| 开机自启 | 三平台唯一真源：Linux `${XDG_CONFIG_HOME:-~/.config}/autostart/top.lilyco42.desk.desktop`（与包内安装器共用同一文件）；Windows `HKCU\...\Run` 的 `LilycoDesk`；macOS `~/Library/LaunchAgents/top.lilyco42.desk.plist`；登录参数 `--port 4895 --minimized`（AppImage 记录 `$APPIMAGE` 原路径并加 `--appimage-extract-and-run`） |
| 图标 | 窗口图标内嵌 `packaging/lilyco-desk-256.png`；托盘内嵌 `packaging/tray-icon-64.rgba`；Windows exe 由 `build.rs` + `packaging/lilyco-desk.ico` 嵌入图标与版本资源；macOS `.icns` 来自 `packaging/lilyco-desk-1024.png`；前端 favicon 为 `web/public/favicon.svg` |

## 3. 打包脚本 `packaging/`

| 平台 | 产物 | 脚本 | 验证 |
| --- | --- | --- | --- |
| Linux x86_64 | `Lilyco-Desk-<ver>-linux-x86_64.AppImage` | `packaging/linux.sh` | 包内含 `install.sh`（`packaging/linux-install.sh`，装到 `~/.local/opt/lilyco-desk`、多尺寸 hicolor 图标、菜单/桌面 `.desktop`、XDG 自启与 `open.sh`）、`start.sh`、`icons/`；`packaging/test-linux.sh`（`xvfb-run` 下真实启动 AppImage，`xdotool` 等 `Lilyco Desk` 窗口，日志取端口后 `curl /` 与 `/api/boot`，再 `POST /api/pet/overlay/launch` 验证 `Lilyco Desk Pet` 透明置顶窗口出现） |
| Windows x86_64 | `Lilyco-Desk-<ver>-windows-x86_64.msi` | `packaging/windows.ps1` + `packaging/windows.wxs`（WiX 5） | 脚本校验 exe 版本资源与 `install.ps1` 语法 → `msiexec /i` 安装 → 校验 `dist/index.html`、`desk-overlay.exe`、开始菜单与桌面快捷方式 → 启动 exe 等主窗口句柄 → 通过 API 拉起并确认 `desk-overlay` 进程存活 → 卸载；release workflow 再用本地 `BaseUrl` 实测 `install/install.ps1` 安装/快捷方式/卸载 |
| macOS arm64 | `Lilyco-Desk-<ver>-macos-arm64.dmg` | `packaging/macos.sh` | 卷内含 `install-macos.sh`；`plutil -lint` + 临时签名 + `hdiutil verify`（App 图标由 `sips`/`iconutil` 从 `packaging/lilyco-desk-1024.png` 生成 `.icns`） |
| Android arm64 | `pkg/Lilyco-Desk-<ver>-android-arm64.apk` | `android/tools/build-jni.sh` + `android/tools/build-apk.sh` | `apksigner verify` |

- 三端安装包都会把置顶桌宠 sidecar `desk-overlay` 放到主程序同目录：`desk-server` 的 `spawn_first_sidecar` 按 `DESK_OVERLAY_BIN`/`DESK_LLM_BIN` → exe 同目录（安装版）→ `target/{release,debug}` → `PATH` 顺序定位，因此主窗口点击「弹出置顶透明桌宠」在安装版里也能直接用。
- AppImage 带 AppStream 元数据（`packaging/top.lilyco42.desk.appdata.xml`，`appstreamcli validate` 通过）与 `top.lilyco42.desk.desktop`，消除 appimagetool 的 AppStream 警告。
- AppImage 工具（`appimagetool` / `type2-runtime`）在 `packaging/linux.sh` 里带固定 SHA-256 校验；离线环境用 `APPIMAGE_TOOLS=~/.cache/moji-offline/tools` 复用缓存。
- AppImage 不内嵌 GTK/WebKitGTK，依赖系统 GTK3 + WebKitGTK 4.1（与 Moji 一致）。
- MSI 要求系统有 WebView2；DMG 为 ad-hoc 签名未公证；APK 为 debug 签名，均属测试/预览级分发。

## 4. Android 壳 `android/`

- 独立 workspace（不并入根 workspace，避免影响根依赖解析）：`android/Cargo.toml` 产出 `cdylib libdesk_android.so`，导出 `Java_dev_lilyco_desk_MainActivity_nativeStart`，内部起 `desk_server::serve_ready`（端口 0）。
- `MainActivity.java` 是纯 Android Framework API（无 AndroidX / 无 lambda / 无 R.java），因而可只用 `aapt2 + javac + d8 + zipalign + apksigner` 命令行打包：
  1. `System.loadLibrary` 前用 `Os.setenv` 设置 `HOME` / `TMPDIR` / `DESK_HOME` / `DESK_DIST`（应用私有目录）；
  2. 冷启动把 `assets/dist.zip` 解到 `filesDir/dist`；
  3. 后台线程轮询 `/api/boot` 成功后 `WebView.loadUrl("http://127.0.0.1:<port>/")`；
  4. 外链丢系统浏览器，`<input type=file>` 通过 `WebChromeClient.onShowFileChooser` 支持，返回键优先 `web.goBack()`。
- 图标由 `packaging/lilyco-desk.svg` 用 `rsvg-convert` 生成五档 mipmap。

## 5. CI / Release

- `.github/workflows/ci.yml`：
  - `rust`：`cargo fmt --all --check` → `cargo test --workspace` → `cargo clippy --workspace --all-targets -- -D warnings` → `cargo build --release -p desk-app --features webview`；
  - `web`：`bun install` → `bun run build`（`tsc --noEmit` + `vite build`）；
  - `android`：`aarch64-linux-android` 目标 `cargo check`（JNI 壳类型检查）；
  - `desktop-linux-smoke`：装 WebKitGTK 运行时 + `xvfb` + `xdotool`，构建前端与桌面壳，跑 `packaging/linux.sh` + `xvfb-run -a bash packaging/test-linux.sh`。
- 一键安装脚本：顶层 `install/install.sh`（`curl | bash`，Linux x86_64 / macOS arm64，`v*` 指定版本或 `--uninstall`，下载资产 + `SHA256SUMS` 校验后解出 AppImage / 挂载 DMG 并调用包内安装器；`LILYCO_DESK_RELEASE_BASE` 可指向镜像或本地目录）与 `install/install.ps1`（`irm | iex`，`-Version` / `-Uninstall` / `-BaseUrl`，下载 MSI + `SHA256SUMS` 校验，`msiexec /qn` 安装到 `%ProgramFiles%\Lilyco Desk`，确保开始菜单与桌面快捷方式）。CI 校验脚本语法并在假 HOME 下实测 Linux 安装/幂等/卸载。
- `.github/workflows/release.yml`：`v*` tag 或手动触发 → 前端 artifact → 三端桌面矩阵（Windows MSI 安装/启动/卸载 + `install.ps1` 端到端；Linux AppImage + GUI smoke；macOS DMG）→ Android arm64 APK → 放入 `install.sh`/`install.ps1`/`INSTALL.md` → `SHA256SUMS`（及 `SHA256SUMS.txt`）汇总发布。

## 6. 本地已验证 / 未验证清单

**本机（Linux x86_64，2026-12-15）已验证**

- `cargo fmt --all --check`、`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- `cargo build --release -p desk-app --features webview` 通过。
- `cd web && bun run build` 通过；`tsc --noEmit` 通过。
- headless 实测：`/` 200 HTML、`/api/boot` 返回 `{"name":"lilyco-desk",...}`、未知 `/api/nope` 404 JSON、SPA 兜底 200、`Host: evil.example.com` 403、跨站 `Origin` POST 403；`DESK_HOME` 正确播种 `config/{desk.toml,voice.toml,providers/*.toml}` 与 SQLite。
- 真实浏览器四断点（320 / 390 / 768 / 1440 px）× 中英（zh-CN / en-US）× 明暗（dark / light）× 5 个页签：`scrollWidth == clientWidth`，无越界元素，无 `< 16px` 输入框（移动端），所有按钮/链接/行内标签热区 ≥ 44px，英文界面无中文残留（语言切换按钮「中文」与品牌徽标「墨」除外）。
- 原生窗口 GUI 冒烟（xvfb + xdotool）：`lilyco-desk` 与打包后的 AppImage 均在数秒内出现标题为 `Lilyco Desk` 的可见窗口，日志端口可达且 `/` 返回 `<html`；通过 `/api/pet/overlay/launch` 拉起 AppImage 内的 `desk-overlay` 后，`Lilyco Desk Pet` 窗口在 `xvfb` 中出现（`[gui-smoke] window=Lilyco Desk port=... overlay=Lilyco Desk Pet ok`）。
- 主窗口首屏实测：未下载干员时渲染随包 `hero` Spine 4.2 角色（12 个动画），无 `Spine Error`。
- `appstreamcli validate packaging/top.lilyco42.desk.appdata.xml` 通过。
- Android：`./android/tools/build-jni.sh aarch64-linux-android` 在 NDK 下编译出 `libdesk_android.so`；`ANDROID_SDK_ROOT=~/Android/Sdk ./android/tools/build-apk.sh` 打出 `pkg/lilyco-desk-0.1.0-android.apk` 并通过 `apksigner verify`。

**本机未验证（仅能在对应平台 / CI 验证）**

- Windows MSI 的实际安装/启动/卸载（本机无 `dotnet` / `pwsh`，需 GitHub Actions `windows-latest`）。
- macOS DMG 的 `hdiutil` / `plutil` / `codesign` 实际执行（本机非 macOS，需 `macos-latest`）。
- Android APK 在真机 / 模拟器上的冷启动与 WebView 渲染（本机无运行中的 emulator / adb 设备）。
- macOS 上 `wry` 窗口与 `dist` 资源符号链接的最终集成测试。

## 7. 快速开始

```bash
# 前端
cd web && bun install && bun run build

# 桌面窗口（开发）
cargo run -p desk-app --features webview

# 仅本机服务（开发/自动化）
cargo run -p desk-server -- --port 4895

# Linux AppImage
cargo build --release -p desk-app --features webview
APPIMAGE_TOOLS=$HOME/.cache/moji-offline/tools bash packaging/linux.sh
xvfb-run -a bash packaging/test-linux.sh

# Android APK
./android/tools/build-jni.sh aarch64-linux-android
./android/tools/build-apk.sh
```
