#!/usr/bin/env bash
# Lilyco Desk 一键安装（Linux / macOS）
#
#   curl -fsSL https://github.com/Lyco-team/lilyco-desk/releases/latest/download/install.sh | bash
#   curl -fsSL .../install.sh | bash -s -- v0.1.0     # 指定版本
#   ./install.sh --uninstall                          # 卸载入口（不动数据与配置）
#
# 做的事：识别系统 → 下载对应 Release 资产 → 用 SHA256SUMS 校验 → 交给包内安装器
# （Linux：解出 AppImage 后执行包内 install.sh；macOS：挂载 DMG 后执行 install-macos.sh）。
set -euo pipefail

REPO="${LILYCO_DESK_REPO:-Lyco-team/lilyco-desk}"
TAG="${LILYCO_DESK_VERSION:-}"
UNINSTALL=0
for arg in "$@"; do
  case "$arg" in
    --uninstall) UNINSTALL=1 ;;
    v*) TAG="$arg" ;;
  esac
done

say() { printf '%s\n' "$*"; }
die() { printf '✗ %s\n' "$*" >&2; exit 1; }

os="$(uname -s)"
arch="$(uname -m)"
case "$os" in
  Linux)
    [ "$arch" = "x86_64" ] || die "Linux 目前只提供 x86_64 包（当前 $arch）"
    suffix="linux-x86_64.AppImage"
    ;;
  Darwin)
    case "$arch" in
      arm64) suffix="macos-arm64.dmg" ;;
      *) die "macOS 目前只提供 Apple Silicon（arm64）包（当前 $arch）" ;;
    esac
    ;;
  *)
    die "不支持的系统：$os（Windows 请用 install.ps1）"
    ;;
esac

if [ "$UNINSTALL" = 1 ]; then
  if [ "$os" = "Darwin" ]; then
    rm -rf "/Applications/Lilyco Desk.app" "$HOME/Applications/Lilyco Desk.app"
    say "✓ 已卸载（数据与配置未动）"
    exit 0
  fi
  installed="$HOME/.local/opt/lilyco-desk"
  if [ -x "$installed/install.sh" ]; then
    exec "$installed/install.sh" --uninstall
  fi
  die "未找到已安装的 Lilyco Desk（$installed/install.sh）"
fi

command -v curl >/dev/null 2>&1 || die "需要 curl，请先安装"
if [ -z "$TAG" ]; then
  TAG="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" \
    | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -1)"
  [ -n "$TAG" ] || die "无法获取最新版本（可显式传 vX.Y.Z）"
fi
ver="${TAG#v}"
# LILYCO_DESK_RELEASE_BASE 可指向镜像 / 本地目录（file://），便于内网与 CI 实测
base="${LILYCO_DESK_RELEASE_BASE:-https://github.com/$REPO/releases/download/$TAG}"
base="${base%/}"
pkg="Lilyco-Desk-$ver-$suffix"
sums="SHA256SUMS"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
say "→ 版本 $TAG（$os/$arch）"
say "→ 下载 $pkg"
curl -fsSL --retry 3 -o "$tmp/$pkg" "$base/$pkg" || die "下载失败：$base/$pkg"
curl -fsSL --retry 3 -o "$tmp/$sums" "$base/$sums" || die "下载 $sums 失败"
want="$(awk -v f="$pkg" '$2 == f || $2 == "*" f { print $1 }' "$tmp/$sums" | head -1)"
[ -n "$want" ] || die "$sums 里没有 $pkg"
if command -v sha256sum >/dev/null 2>&1; then
  got="$(sha256sum "$tmp/$pkg" | awk '{print $1}')"
else
  got="$(shasum -a 256 "$tmp/$pkg" | awk '{print $1}')"
fi
[ "$got" = "$want" ] || die "SHA256 校验失败（期望 $want，实际 $got）"
say "✓ SHA256 校验通过"
chmod +x "$tmp/$pkg"

if [ "$os" = "Linux" ]; then
  say "→ 解出 AppImage 并运行包内安装器"
  mkdir -p "$tmp/unpack"
  (cd "$tmp/unpack" && "../$pkg" --appimage-extract >/dev/null) || die "AppImage 解包失败（需要 --appimage-extract 支持）"
  dir="$tmp/unpack/squashfs-root"
  [ -x "$dir/install.sh" ] || die "安装包里缺少 install.sh"
  (cd "$dir" && ./install.sh) || die "安装器执行失败"
  say "✓ 已安装到 ~/.local/opt/lilyco-desk；应用菜单与桌面已有「Lilyco Desk」"
else
  say "→ 挂载 DMG 并运行包内安装器"
  mnt="$tmp/mnt"
  mkdir -p "$mnt"
  hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$tmp/$pkg" >/dev/null || die "挂载 DMG 失败"
  cleanup_mnt() {
    hdiutil detach "$mnt" >/dev/null 2>&1 || true
    rm -rf "$tmp"
  }
  trap cleanup_mnt EXIT
  installer="$mnt/install-macos.sh"
  if [ -x "$installer" ]; then
    LILYCO_DESK_SRC="$mnt" "$installer" || die "安装器执行失败"
  elif [ -d "$mnt/Lilyco Desk.app" ]; then
    dest="/Applications"
    [ -w "$dest" ] || dest="$HOME/Applications"
    mkdir -p "$dest"
    rm -rf "$dest/Lilyco Desk.app"
    cp -R "$mnt/Lilyco Desk.app" "$dest/"
    xattr -dr com.apple.quarantine "$dest/Lilyco Desk.app" 2>/dev/null || true
    say "✓ 已安装到 $dest/Lilyco Desk.app"
  else
    die "DMG 里缺少 Lilyco Desk.app"
  fi
  say "✓ Launchpad / Spotlight 可搜索「Lilyco Desk」"
fi
