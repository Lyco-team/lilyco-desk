#!/usr/bin/env bash
# Lilyco Desk Linux 桌面安装器（幂等，可重复跑）
#   ./install.sh               装到 ~/.local/opt/lilyco-desk，并创建桌面图标、应用菜单、开机自启
#   ./install.sh --uninstall   卸载程序与桌面入口（不动 ~/.config/lilyco-desk 里的数据与配置）
#
# 用法：从 Release 下载 Lilyco-Desk-*-linux-x86_64.AppImage 后由顶层 install.sh 调用，
# 或手动 `./Lilyco-Desk-*.AppImage --appimage-extract` 后进入 squashfs-root 运行 ./install.sh。
#
# 开机自启只有一份真源：XDG 登录项 ${XDG_CONFIG_HOME:-~/.config}/autostart/top.lilyco42.desk.desktop
# ——与托盘菜单「开机自启」勾选框读写的是同一个文件（见 crates/desk-app/src/tray.rs）。
set -euo pipefail

PORT=4895
URL="http://127.0.0.1:${PORT}/"
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$SRC/AppRun"
[ -x "$BIN" ] || BIN="$SRC/lilyco-desk"
die() { echo "✗ $*" >&2; exit 1; }
require_curl() { command -v curl >/dev/null 2>&1 || die "需要 curl（用于探活），请先安装"; }

USER_HOME="${HOME:-$(getent passwd "$(id -u)" | cut -d: -f6)}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$USER_HOME/.config}"
AUTOSTART_DIR="$CONFIG_DIR/autostart"
AUTOSTART="$AUTOSTART_DIR/top.lilyco42.desk.desktop"
OPT="$USER_HOME/.local/opt/lilyco-desk"
APPS="$USER_HOME/.local/share/applications"
ICON_ROOT="$USER_HOME/.local/share/icons/hicolor"
DESKTOP_DIR="$(xdg-user-dir DESKTOP 2>/dev/null || true)"
[ -d "$DESKTOP_DIR" ] || DESKTOP_DIR="$USER_HOME/Desktop"
[ -d "$DESKTOP_DIR" ] || DESKTOP_DIR="$USER_HOME/桌面"
DESKTOP_FILE="$DESKTOP_DIR/Lilyco Desk.desktop"

boot_version() {
  local boot
  boot="$(curl --noproxy '*' --max-time 2 -fsS "${URL}api/boot")" || return 1
  [[ "$boot" =~ \"name\"[[:space:]]*:[[:space:]]*\"lilyco-desk\" ]] || return 1
  [[ "$boot" =~ \"version\"[[:space:]]*:[[:space:]]*\"([^\"]+)\" ]] || return 1
  printf '%s\n' "${BASH_REMATCH[1]}"
}

# ── 卸载 ──────────────────────────────────────────────────────────────
if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$AUTOSTART" "$APPS/top.lilyco42.desk.desktop" "$DESKTOP_FILE"
  rm -f "$ICON_ROOT"/*/apps/top.lilyco42.desk.png
  rm -rf "$OPT"
  update-desktop-database "$APPS" 2>/dev/null || true
  echo "✓ 已卸载 Lilyco Desk 桌面入口（数据与配置未动）"
  echo "  正在运行的客户端请用托盘菜单「退出」关闭。"
  exit 0
fi

# ── 前置检查 ──────────────────────────────────────────────────────────
[ -x "$BIN" ] || die "找不到 lilyco-desk：请把本脚本放在解压出的安装包目录里运行"
[ -f "$SRC/dist/index.html" ] || die "找不到 dist/index.html：包不完整"
[ "$SRC" != "$OPT" ] || die "请从解压出的发布包运行安装脚本"

echo "→ 安装到 $OPT"
require_curl
help="$("$BIN" --help 2>/dev/null || true)"
version="$(sed -n '1s/^lilyco-desk \([^ ]*\) .*/\1/p' <<< "$help")"
[ -n "$version" ] || die "安装包中的 lilyco-desk 无法在本机运行"
mkdir -p "$OPT" "$AUTOSTART_DIR" "$APPS" "$DESKTOP_DIR"

staged_bin="$(mktemp "$OPT/.lilyco-desk.XXXXXX")"
trap 'rm -f "$staged_bin"' EXIT
install -m 755 "$BIN" "$staged_bin"
mv -f "$staged_bin" "$OPT/lilyco-desk"
if [ -x "$SRC/desk-overlay" ]; then
  install -m 755 "$SRC/desk-overlay" "$OPT/desk-overlay"
fi
install -m 755 "${BASH_SOURCE[0]}" "$OPT/install.sh"
rm -rf "$OPT/dist"
cp -r "$SRC/dist" "$OPT/dist"
[ -f "$SRC/README.md" ] && cp -f "$SRC/README.md" "$OPT/README.md" || true

# 多尺寸应用图标（hicolor 主题），缺失时回退到包根 256px PNG
if [ -d "$SRC/icons" ]; then
  for f in "$SRC"/icons/*x*.png; do
    [ -f "$f" ] || continue
    size="$(basename "$f" .png)"
    d="$ICON_ROOT/$size/apps"
    mkdir -p "$d"
    cp -f "$f" "$d/top.lilyco42.desk.png"
  done
else
  mkdir -p "$ICON_ROOT/256x256/apps"
  if [ -f "$SRC/top.lilyco42.desk.png" ]; then
    cp -f "$SRC/top.lilyco42.desk.png" "$ICON_ROOT/256x256/apps/top.lilyco42.desk.png"
  fi
fi

# 一键打开：探活 → 没起就拉起原生客户端窗口（固定 4895 回环端口）
cat > "$OPT/open.sh" <<'OPEN_EOF'
#!/usr/bin/env bash
set -u
OPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
URL="http://127.0.0.1:4895/"
boot_ok() { curl --noproxy '*' --max-time 2 -fs -o /dev/null "${URL}api/boot"; }
if ! boot_ok; then
  LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/lilyco-desk"
  mkdir -p "$LOG_DIR"
  LOG="$LOG_DIR/desk.log"
  # 简单轮转：单文件超过 5 MB 时保留一份 .1
  if [ -f "$LOG" ] && [ "$(wc -c <"$LOG" 2>/dev/null || echo 0)" -gt 5242880 ]; then
    mv -f "$LOG" "$LOG.1"
  fi
  (cd "$OPT" && setsid nohup ./lilyco-desk --port 4895 >>"$LOG" 2>&1 < /dev/null &)
  for _ in $(seq 1 80); do boot_ok && break; sleep 0.25; done
fi
exit 0
OPEN_EOF
chmod 755 "$OPT/open.sh"

# 桌面图标 + 应用菜单入口（绝对路径，不依赖 PATH；中文桌面目录也支持）
cat > "$DESKTOP_FILE" <<DESKTOP_EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Lilyco Desk
Name[zh_CN]=Lilyco 桌面搭子
GenericName=Desktop Companion
Comment=Spine desktop pet, keystroke SFX, clipboard history and geek toolbox
Comment[zh_CN]=Spine 桌宠、机械键音、剪贴板历史与极客工具箱
Exec=$OPT/open.sh
Icon=top.lilyco42.desk
Terminal=false
Categories=Utility;
StartupNotify=true
Keywords=lilyco;desk;pet;桌宠;键音;剪贴板;
DESKTOP_EOF
cp -f "$DESKTOP_FILE" "$APPS/top.lilyco42.desk.desktop"
chmod 755 "$DESKTOP_FILE" "$APPS/top.lilyco42.desk.desktop"
gio set "$DESKTOP_FILE" metadata::trusted true 2>/dev/null || true
update-desktop-database "$APPS" 2>/dev/null || true
command -v desktop-file-validate >/dev/null 2>&1 && desktop-file-validate "$APPS/top.lilyco42.desk.desktop" 2>/dev/null || true

# 开机自启：唯一真源，与托盘菜单「开机自启」勾选框共用同一个 XDG 登录项
cat > "$AUTOSTART" <<AUTOSTART_EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Lilyco Desk
Name[zh_CN]=Lilyco 桌面搭子
Comment=Lilyco Desk 桌面客户端（系统托盘）
Exec="$OPT/lilyco-desk" --port $PORT --minimized
Icon=top.lilyco42.desk
Terminal=false
Categories=Utility;
X-GNOME-Autostart-enabled=true
Hidden=false
AUTOSTART_EOF

# ── 当场起一次（带托盘）；开机那次交给上面的 XDG 登录项 ──────────────
if [ "${LILYCO_DESK_SKIP_START:-}" = "1" ]; then
  echo "✅ $version 已安装到 $OPT（跳过启动）"
  exit 0
fi
running_version="$(boot_version 2>/dev/null || true)"
if [ -n "$running_version" ] && [ "$running_version" != "$version" ]; then
  echo "✓ 已安装 $version。当前运行 $running_version，请从托盘退出旧版，再重新打开 Lilyco Desk。"
  exit 0
fi
"$OPT/open.sh"
[ "$(boot_version 2>/dev/null || true)" = "$version" ] || die "服务没能起来，可手动跑：$OPT/lilyco-desk --port $PORT"
echo "✅ $version 已安装并运行：桌面或应用菜单双击「Lilyco Desk」即可使用"
echo "   开机自启由托盘菜单「开机自启」控制（同一个 XDG 登录项）；只监听 127.0.0.1:$PORT"
echo "   卸载：$OPT/install.sh --uninstall"
