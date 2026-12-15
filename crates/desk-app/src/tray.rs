//! 系统托盘：桌面三平台统一的交互入口（打开主界面 / 弹出置顶桌宠 / 开机自启 / 退出）。
//!
//! 使用 `tray-icon 0.25.1`：Linux 走 ksni（纯 Rust D-Bus StatusNotifierItem，
//! 不需要 GTK3 / libappindicator），Windows 走 Shell_NotifyIconW（tao 主循环泵
//! Win32 消息），macOS 走 NSStatusItem（主线程 NSApplication 事件循环驱动）。
//!
//! 托盘是「锦上添花」：无桌面 / 无 StatusNotifierWatcher / 非主线程等情况下，
//! 构建失败只打一行日志并降级为普通窗口模式，绝不让桌面客户端起不来。

use desk_core::config::DeskConfig;
use std::path::PathBuf;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_W: u32 = 64;
const ICON_H: u32 = 64;
const MENU_OPEN: &str = "open";
const MENU_OVERLAY: &str = "overlay";
const MENU_AUTOSTART: &str = "autostart";
const MENU_QUIT: &str = "quit";

/// 托盘 / 桌面快捷方式 / 开机自启共用的固定回环端口（与 config `server_port` 一致）。
pub const AUTOSTART_PORT: u16 = 4895;

#[cfg(target_os = "windows")]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(target_os = "windows")]
const RUN_VALUE: &str = "LilycoDesk";

/// 托盘菜单文案（来自外置 `config/desk.toml` 的 i18n，按默认语言选择）。
#[derive(Debug, Clone)]
pub struct Labels {
    open: String,
    overlay: String,
    autostart: String,
    quit: String,
    tooltip: String,
}

impl Labels {
    pub fn load() -> Self {
        let config = DeskConfig::load_runtime()
            .or_else(|_| DeskConfig::load_default_embedded())
            .ok();
        let locale = config
            .as_ref()
            .map(|c| c.app.default_locale.clone())
            .unwrap_or_else(|| "zh-CN".to_string());
        let zh = config
            .as_ref()
            .and_then(|c| c.i18n.get("zh-CN"))
            .cloned()
            .unwrap_or_default();
        let active = config
            .as_ref()
            .and_then(|c| c.i18n.get(&locale))
            .cloned()
            .unwrap_or_default();
        let tr = |key: &str, fallback: &str| {
            active
                .get(key)
                .or_else(|| zh.get(key))
                .cloned()
                .unwrap_or_else(|| fallback.to_string())
        };
        Self {
            open: tr("tray_open", "打开主界面"),
            overlay: tr("tray_overlay", "弹出置顶桌宠"),
            autostart: tr("tray_autostart", "开机自启"),
            quit: tr("tray_quit", "退出"),
            tooltip: tr("tray_tooltip", "Lilyco Desk — 桌面搭子"),
        }
    }
}

/// 托盘菜单动作（由主事件循环消费）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Overlay,
    ToggleAutostart,
    Quit,
}

/// 托盘线程内的全部状态。tray-icon 的 TrayIcon 与 muda 菜单项都不是 Send，
/// 必须留在创建它们的主线程（tao 事件循环所在线程）。
pub struct Session {
    _tray: TrayIcon,
    autostart: CheckMenuItem,
}

impl Session {
    /// 创建托盘图标与菜单；失败时调用方降级为普通窗口模式。
    pub fn build(labels: &Labels) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            // 普通 Rust bin 不是 NSApplication 宿主，先初始化 AppKit，
            // 否则 NSStatusBar / NSStatusItem 不会出现在菜单栏。
            let _ = objc2_app_kit::NSApplication::load();
        }

        let menu = Menu::new();
        let open = MenuItem::with_id(MENU_OPEN, &labels.open, true, None);
        let overlay = MenuItem::with_id(MENU_OVERLAY, &labels.overlay, true, None);
        let sep = PredefinedMenuItem::separator();
        let autostart = CheckMenuItem::with_id(
            MENU_AUTOSTART,
            &labels.autostart,
            true,
            autostart_enabled(),
            None,
        );
        let quit = MenuItem::with_id(MENU_QUIT, &labels.quit, true, None);
        menu.append_items(&[&open, &overlay, &sep, &autostart, &quit])
            .map_err(|e| format!("装配托盘菜单失败: {e}"))?;

        let icon = Icon::from_rgba(
            include_bytes!("../../../packaging/tray-icon-64.rgba").to_vec(),
            ICON_W,
            ICON_H,
        )
        .map_err(|e| format!("托盘图标数据异常: {e}"))?;

        // 三平台统一：左键打开主窗口，右键出菜单。
        let tray = TrayIconBuilder::new()
            .with_id("lilyco-desk")
            .with_icon(icon)
            .with_tooltip(&labels.tooltip)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("创建托盘图标失败: {e}"))?;

        Ok(Self {
            _tray: tray,
            autostart,
        })
    }

    /// 排空当前积压的托盘事件，返回需要主循环处理的动作。
    pub fn poll(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id.0.as_str() {
                MENU_OPEN => actions.push(TrayAction::Open),
                MENU_OVERLAY => actions.push(TrayAction::Overlay),
                MENU_AUTOSTART => actions.push(TrayAction::ToggleAutostart),
                MENU_QUIT => actions.push(TrayAction::Quit),
                _ => {}
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                actions.push(TrayAction::Open);
            }
        }
        actions
    }

    /// 切换开机自启：写入平台唯一真源，并按实际落盘结果回写勾选状态。
    pub fn toggle_autostart(&self) {
        // CheckMenuItem 被点击时框架会先翻转自身勾选状态再发菜单事件，
        // 所以这里以「点击后的期望状态」为准，而不是再取反。
        let want = self.autostart.is_checked();
        match set_autostart(want, AUTOSTART_PORT) {
            Ok(()) => self.autostart.set_checked(autostart_enabled()),
            Err(e) => {
                eprintln!("[lilyco-desk] 开机自启设置失败: {e}");
                self.autostart.set_checked(autostart_enabled());
            }
        }
    }
}

// ── 开机自启（三平台各自登录项，唯一真源）──────────────────────────────

fn user_home() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .map(PathBuf::from)
}

fn exe_and_args(port: u16) -> (String, Vec<String>) {
    // AppImage 运行时 `current_exe()` 指向临时挂载目录，下次登录就失效；
    // 用 AppImage runtime 提供的 `APPIMAGE` 原路径，并强制 extract-and-run，
    // 这样没有 FUSE 的桌面也能开机自启。
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        let trimmed = appimage.trim();
        if !trimmed.is_empty() && std::path::Path::new(trimmed).is_file() {
            return (
                trimmed.to_string(),
                vec![
                    "--appimage-extract-and-run".into(),
                    "--port".into(),
                    port.to_string(),
                    "--minimized".into(),
                ],
            );
        }
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lilyco-desk"));
    (
        exe.to_string_lossy().into_owned(),
        vec!["--port".into(), port.to_string(), "--minimized".into()],
    )
}

/// 命令行路径带空格 / 引号时才加引号（Windows Run 键与 Linux Exec= 共用）。
#[cfg(not(target_os = "macos"))]
fn quote(s: &str) -> String {
    if s.contains(' ') || s.contains('\t') || s.contains('"') {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

#[cfg(not(target_os = "macos"))]
fn command_line(parts: &[String]) -> String {
    parts.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ")
}

fn autostart_command(port: u16) -> Vec<String> {
    let (exe, args) = exe_and_args(port);
    let mut v = Vec::with_capacity(args.len() + 1);
    v.push(exe);
    v.extend(args);
    v
}

#[cfg(target_os = "windows")]
fn autostart_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

#[cfg(target_os = "windows")]
fn set_autostart(enable: bool, port: u16) -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if enable {
        key.set_value(RUN_VALUE, &command_line(&autostart_command(port)))?;
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn autostart_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| user_home().map(|h| h.join(".config")))?;
    Some(base.join("autostart").join("top.lilyco42.desk.desktop"))
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn autostart_enabled() -> bool {
    autostart_path().is_some_and(|p| p.is_file())
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn set_autostart(enable: bool, port: u16) -> std::io::Result<()> {
    let path = autostart_path()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "拿不到用户配置目录"))?;
    if !enable {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        &path,
        desktop_entry(&command_line(&autostart_command(port))),
    )
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn desktop_entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=Lilyco Desk\n\
         Name[zh_CN]=Lilyco 桌面搭子\n\
         Comment=Lilyco Desk 桌面客户端（系统托盘）\nExec={exec}\n\
         Icon=top.lilyco42.desk\nTerminal=false\nCategories=Utility;\n\
         X-GNOME-Autostart-enabled=true\nHidden=false\n"
    )
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> Option<PathBuf> {
    user_home().map(|h| h.join("Library/LaunchAgents/top.lilyco42.desk.plist"))
}

#[cfg(target_os = "macos")]
fn autostart_enabled() -> bool {
    launch_agent_path().is_some_and(|p| p.is_file())
}

#[cfg(target_os = "macos")]
fn set_autostart(enable: bool, port: u16) -> std::io::Result<()> {
    let path = launch_agent_path()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "拿不到用户主目录"))?;
    if !enable {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, launch_agent_plist(&autostart_command(port)))
}

#[cfg(target_os = "macos")]
fn launch_agent_plist(args: &[String]) -> String {
    let items: Vec<String> = args
        .iter()
        .map(|a| format!("    <string>{}</string>", xml_escape(a)))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
           <key>Label</key><string>top.lilyco42.desk</string>\n\
           <key>ProgramArguments</key>\n  <array>\n{}\n  </array>\n\
           <key>RunAtLoad</key><true/>\n\
           <key>KeepAlive</key><false/>\n\
         </dict>\n</plist>\n",
        items.join("\n")
    )
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 兜底：桌面三平台以外的 cfg 也让 bin 能编，只是不写登录项。
#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(target_os = "linux", not(target_env = "ohos"))
)))]
fn autostart_enabled() -> bool {
    false
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(target_os = "linux", not(target_env = "ohos"))
)))]
fn set_autostart(_enable: bool, _port: u16) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "此平台暂不支持开机自启",
    ))
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn quote_wraps_only_when_needed() {
        use super::quote;
        assert_eq!(quote("/opt/lilyco-desk"), "/opt/lilyco-desk");
        assert_eq!(
            quote("/opt/my apps/lilyco-desk"),
            "\"/opt/my apps/lilyco-desk\""
        );
        assert_eq!(quote("--minimized"), "--minimized");
    }

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    #[test]
    fn autostart_desktop_entry_starts_minimized_on_single_source() {
        use super::{desktop_entry, AUTOSTART_PORT};
        let s = desktop_entry(&format!(
            "\"/opt/lilyco-desk\" --port {AUTOSTART_PORT} --minimized"
        ));
        assert!(s.contains("Type=Application"));
        assert!(s.contains(&format!("--port {AUTOSTART_PORT} --minimized")));
        assert!(s.contains("Icon=top.lilyco42.desk"));
        assert!(s.contains("X-GNOME-Autostart-enabled=true"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launch_agent_starts_minimized() {
        use super::launch_agent_plist;
        let s = launch_agent_plist(&[
            "/Applications/Lilyco Desk.app/Contents/MacOS/lilyco-desk".into(),
            "--port".into(),
            "4895".into(),
            "--minimized".into(),
        ]);
        assert!(s.contains("<key>RunAtLoad</key><true/>"));
        assert!(s.contains("<string>--minimized</string>"));
        assert!(s.contains("top.lilyco42.desk"));
    }
}
