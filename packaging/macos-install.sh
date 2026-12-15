#!/usr/bin/env bash
# Lilyco Desk macOS 安装器：把 .app 放进 /Applications，Launchpad / Spotlight 即可搜索到
# 用法：bash install-macos.sh [目标目录]（默认 /Applications，无权限时回退 ~/Applications）
# 环境变量 LILYCO_DESK_SRC / LILYCO_DESK_APP 可显式指定 .app 所在目录 / 路径。
set -euo pipefail
SRC="${LILYCO_DESK_SRC:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
APP="${LILYCO_DESK_APP:-$SRC/Lilyco Desk.app}"
[ -d "$APP" ] || {
  echo "✗ 找不到 Lilyco Desk.app；请在挂载的 DMG 或解压后的目录里运行本脚本" >&2
  exit 1
}
dest="${1:-/Applications}"
if [ ! -w "$dest" ]; then
  dest="$HOME/Applications"
fi
mkdir -p "$dest"
rm -rf "$dest/Lilyco Desk.app"
cp -R "$APP" "$dest/"
# 未签名包的首次打开提示：去掉隔离属性（失败不影响使用）
xattr -dr com.apple.quarantine "$dest/Lilyco Desk.app" 2>/dev/null || true
# 让 Launchpad / Spotlight 立即刷新图标与索引
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest/Lilyco Desk.app" 2>/dev/null || true
echo "✓ 已安装到 $dest/Lilyco Desk.app"
