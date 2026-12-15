#!/usr/bin/env bash
# 打 Linux x86_64 AppImage：内嵌 lilyco-desk 原生 WebView 主程序 + 前端 dist/。
# 需要系统 GTK3 + WebKitGTK 4.1（AppImage 不打包系统 WebView，和 Moji 一致）。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out="Lilyco-Desk-$version-linux-x86_64.AppImage"
tools=${APPIMAGE_TOOLS:-$PWD/target/appimage-tools}
mkdir -p "$tools"
fetch(){
  if [[ ! -f "$tools/$1" ]]; then
    curl --retry 3 -fsSL "https://github.com/AppImage/$2/releases/download/continuous/$1" -o "$tools/$1"
  fi
  echo "$3  $tools/$1" | sha256sum -c -
}
fetch appimagetool-x86_64.AppImage appimagetool e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03
fetch runtime-x86_64 type2-runtime 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
chmod +x "$tools/appimagetool-x86_64.AppImage"

bin="${LILYCO_DESK_BIN:-target/release/lilyco-desk}"
[ -x "$bin" ] || { echo "缺少主程序 $bin（先跑 cargo build --release -p desk-app --features webview）" >&2; exit 1; }
[ -f web/dist/index.html ] || { echo "缺少 web/dist/index.html（先跑 cd web && bun run build）" >&2; exit 1; }

mkdir -p target
app=$(mktemp -d "$PWD/target/LilycoDesk.AppDir.XXXXXX")
trap 'rm -rf "$app"' EXIT
install -m755 "$bin" "$app/AppRun"
cp -R web/dist "$app/dist"
cat > "$app/lilyco-desk.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Lilyco Desk
Name[zh_CN]=Lilyco 桌面搭子
Exec=AppRun
Icon=lilyco-desk
Terminal=false
Categories=Utility;Office;
DESKTOP
cp packaging/lilyco-desk.svg "$app/"
rsvg-convert -w 256 -h 256 packaging/lilyco-desk.svg -o "$app/lilyco-desk.png"
chmod -R a+rX "$app"
ARCH=x86_64 VERSION="$version" "$tools/appimagetool-x86_64.AppImage" --appimage-extract-and-run --runtime-file "$tools/runtime-x86_64" "$app" "$out"
