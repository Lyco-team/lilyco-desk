#!/usr/bin/env bash
# 打 macOS DMG（Apple Silicon 默认，Intel 传 arch 参数可复用）。
# DMG 卷内附带 install-macos.sh（顶层 install.sh 挂载后调用，也可手动执行）。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=${MACOS_ARCH:-arm64}
out="Lilyco-Desk-$version-macos-$arch.dmg"
bin="${LILYCO_DESK_BIN:-target/release/lilyco-desk}"
overlay="${DESK_OVERLAY_BIN:-target/release/desk-overlay}"
[ -x "$bin" ] || { echo "缺少主程序 $bin（先跑 cargo build --release -p desk-app --features webview）" >&2; exit 1; }
[ -x "$overlay" ] || { echo "缺少桌宠 sidecar $overlay（先跑 cargo build --release -p desk-overlay）" >&2; exit 1; }
[ -f web/dist/index.html ] || { echo "缺少 web/dist/index.html（先跑 cd web && bun run build）" >&2; exit 1; }

app=staging/Lilyco\ Desk.app/Contents
rm -rf staging
mkdir -p "$app/MacOS" "$app/Resources"
cp "$bin" "$app/MacOS/"
cp "$overlay" "$app/MacOS/"
cp -R web/dist "$app/Resources/"
ln -s ../Resources/dist "$app/MacOS/dist"

# 从仓库内 1024px PNG 生成 .icns（sips + iconutil 是 macOS 自带工具，不依赖 librsvg）
iconset=staging/AppIcon.iconset
mkdir -p "$iconset"
for size in 16 32 128 256; do
  sips -z "$size" "$size" packaging/lilyco-desk-1024.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size*2))" "$((size*2))" packaging/lilyco-desk-1024.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
sips -z 512 512 packaging/lilyco-desk-1024.png --out "$iconset/icon_512x512.png" >/dev/null
sips -z 1024 1024 packaging/lilyco-desk-1024.png --out "$iconset/icon_512x512@2x.png" >/dev/null
iconutil -c icns "$iconset" -o "$app/Resources/AppIcon.icns"
rm -rf "$iconset"

cat > "$app/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>lilyco-desk</string>
<key>CFBundleIdentifier</key><string>top.lilyco42.desk</string>
<key>CFBundleName</key><string>Lilyco Desk</string>
<key>CFBundleDisplayName</key><string>Lilyco Desk</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict></plist>
PLIST
plutil -lint "$app/Info.plist"
codesign --force --sign - "staging/Lilyco Desk.app"
# DMG 卷内安装器（顶层 install.sh 挂载后调用）
cp packaging/macos-install.sh staging/install-macos.sh
chmod 755 staging/install-macos.sh
[ -f README.md ] && cp README.md staging/README.md
ln -s /Applications staging/Applications
hdiutil create -volname "Lilyco Desk" -srcfolder staging -format UDZO "$out"
hdiutil verify "$out"
