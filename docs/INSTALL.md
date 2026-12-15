# Lilyco Desk 安装与使用教程

本文覆盖 **一键安装 / 手动安装 / 图标与托盘 / 快捷方式 / 首次使用 / 升级 / 卸载 / 常见问题**。
所有命令都可以直接复制执行。

---

## 1. 一键安装（最快）

脚本会：识别系统 → 下载对应 Release 资产 → 用 `SHA256SUMS` 校验 → 调用包内安装器 →
创建菜单/桌面快捷方式与开机自启。安装到用户目录，不需要 `sudo`。

### Linux / macOS

```bash
curl -fsSL https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.sh | bash
```

指定版本：

```bash
curl -fsSL https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.sh | bash -s -- v0.1.0
```

卸载（不动 `~/.config/lilyco-desk` 里的数据与配置）：

```bash
curl -fsSL https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.sh | bash -s -- --uninstall
```

### Windows（PowerShell）

```powershell
irm https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.ps1 | iex
```

指定版本 / 卸载：

```powershell
irm https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.ps1 -OutFile install.ps1
.\install.ps1 -Version v0.1.0
.\install.ps1 -Uninstall
```

安装位置：`%ProgramFiles%\Lilyco Desk`，并创建开始菜单 + 桌面「Lilyco Desk」快捷方式。

### Android

到 [Releases](https://github.com/Lyco-team/lilyco-desk/releases) 下载 `*-android-arm64.apk`，
传到手机点安装（首次需允许「安装未知来源应用」）。

---

## 2. 手动安装

| 平台 | 资产 | 步骤 |
| --- | --- | --- |
| Linux | `Lilyco-Desk-<ver>-linux-x86_64.AppImage` | 加执行权限运行（`--appimage-extract-and-run` 可免 FUSE）；或 `--appimage-extract` 后进入 `squashfs-root` 跑 `./install.sh` |
| macOS | `Lilyco-Desk-<ver>-macos-arm64.dmg` | 打开 DMG，把 `Lilyco Desk` 拖入「应用程序」；或执行卷内 `install-macos.sh` |
| Windows | `Lilyco-Desk-<ver>-windows-x86_64.msi` | 双击安装（需 WebView2） |
| Android | `Lilyco-Desk-<ver>-android-arm64.apk` | 传到手机安装 |

---

## 3. 图标、托盘与快捷方式

- **应用图标**：Linux AppImage 内置 `top.lilyco42.desk` 多尺寸 hicolor 图标（48–512px）与 AppStream 元数据；
  Windows exe 通过 `build.rs` + `packaging/lilyco-desk.ico` 内嵌图标与版本资源，MSI 安装器带 ARP 图标；
  macOS `.icns` 由 `sips`/`iconutil` 从 1024px PNG 生成；前端 favicon 使用同一份 `favicon.svg`。
- **系统托盘**（`tray-icon` 0.25，Linux 纯 Rust D-Bus StatusNotifierItem，无 GTK3/libappindicator）：
  - 左键：显示并聚焦主窗口；
  - 右键菜单：**打开主界面** / **弹出置顶桌宠**（拉起 `desk-overlay` sidecar）/ **开机自启**（勾选）/ **退出**；
  - 有托盘时点击窗口关闭按钮只隐藏到托盘，托盘「退出」才结束进程；
  - 托盘不可用（无桌面会话 / 无 StatusNotifierWatcher）时自动降级为普通窗口模式，日志打印一行提示。
- **开机自启唯一真源**：
  - Linux：`${XDG_CONFIG_HOME:-~/.config}/autostart/top.lilyco42.desk.desktop`（包内 `install.sh` 与托盘菜单读写同一文件）；
  - Windows：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `LilycoDesk` 值；
  - macOS：`~/Library/LaunchAgents/top.lilyco42.desk.plist`。
  登录启动带 `--minimized`（只驻留托盘，不自动弹主窗口）；AppImage 运行时记录 `$APPIMAGE` 原路径，避免临时挂载点失效。
- **Linux 快捷方式**：包内 `install.sh` 装到 `~/.local/opt/lilyco-desk`，创建
  `~/.local/share/applications/top.lilyco42.desk.desktop` 与桌面 `Lilyco Desk.desktop`（`gio set metadata::trusted true`），
  附带 `open.sh`（探活 4895 → 未启动则拉起原生客户端）。
- **Windows 快捷方式**：MSI 创建开始菜单 + 桌面快捷方式；`install.ps1` 额外确保桌面快捷方式存在（中文系统名失败回退 `LilycoDesk.lnk`）。

---

## 4. 首次使用

- 启动后本机服务只监听 `127.0.0.1`（窗口模式默认挑空闲端口；安装版固定 `4895`，便于桌面入口/自启复用同一实例）。
- 数据目录：`~/.config/lilyco-desk`（`DESK_HOME` 可覆盖），首次启动自动播种 `config/desk.toml`、`config/voice.toml` 与 providers。
- 主窗口默认 1200×820；`--headless` 只跑服务，`--minimized` 启动后隐藏到托盘。

---

## 5. 常见问题

- **Linux 双击 AppImage 没反应**：确认已安装 GTK3 与 WebKitGTK 4.1；无 FUSE 时在终端加 `--appimage-extract-and-run`，或直接用包内 `install.sh` 安装到用户目录。
- **托盘图标不显示**：桌面需要支持 StatusNotifierItem（KDE / GNOME 需 AppIndicator 扩展）；无托盘时程序仍会打开普通窗口，功能不受影响。
- **macOS 提示未验证开发者**：DMG 为 ad-hoc 签名未公证；`install-macos.sh` 会移除隔离属性，或右键「打开」。
- **Windows SmartScreen 拦截**：MSI 未签名，选择「仍要运行」。
- **如何彻底卸载**：Linux/macOS 用 `install.sh --uninstall`；Windows 用 `install.ps1 -Uninstall`；再手动删除 `~/.config/lilyco-desk`（Windows 为 `%APPDATA%\lilyco-desk`）即可清除数据。
