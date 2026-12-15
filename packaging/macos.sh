#!/usr/bin/env bash
# 打 macOS DMG（Apple Silicon 默认，Intel 传 arch 参数可复用）。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=${MACOS_ARCH:-arm64}
out="Lilyco-Desk-$version-macos-$arch.dmg"
bin="${LILYCO_DESK_BIN:-target/release/lilyco-desk}"
[ -x "$bin" ] || { echo "缺少主程序 $bin（先跑 cargo build --release -p desk-app --features webview）" >&2; exit 1; }
[ -f web/dist/index.html ] || { echo "缺少 web/dist/index.html（先跑 cd web && bun run build）" >&2; exit 1; }

app=staging/Lilyco\ Desk.app/Contents
rm -rf staging
mkdir -p "$app/MacOS" "$app/Resources"
cp "$bin" "$app/MacOS/"
cp -R web/dist "$app/Resources/"
ln -s ../Resources/dist "$app/MacOS/dist"
cat > "$app/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>lilyco-desk</string>
<key>CFBundleIdentifier</key><string>top.lilyco42.desk</string>
<key>CFBundleName</key><string>Lilyco Desk</string>
<key>CFBundleDisplayName</key><string>Lilyco Desk</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict></plist>
PLIST
plutil -lint "$app/Info.plist"
codesign --force --sign - "staging/Lilyco Desk.app"
ln -s /Applications staging/Applications
hdiutil create -volname "Lilyco Desk" -srcfolder staging -format UDZO "$out"
hdiutil verify "$out"
