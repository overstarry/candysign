#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == "Darwin" ]] || { echo "macOS required" >&2; exit 1; }

manifest="desktop/Cargo.toml"
version=$(awk -F '"' '/^version = / {print $2; exit}' "$manifest")
[[ -n "$version" ]]
cargo build --locked --release --manifest-path "$manifest"
binary="${CARGO_TARGET_DIR:-desktop/target}/release/candysign-desktop"
mkdir -p dist
bundle="dist/CandySign Desktop.app"
if [[ -e "$bundle" ]]; then
  bundle="dist/CandySign Desktop $(date +%Y%m%d-%H%M%S).app"
fi
mkdir "$bundle"
contents="$bundle/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$binary" "$contents/MacOS/CandySign"
cp Resources/AppIcon-v1.icns "$contents/Resources/AppIcon.icns"
cat >"$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.candysign.desktop</string>
    <key>CFBundleName</key><string>CandySign</string>
    <key>CFBundleDisplayName</key><string>CandySign Desktop</string>
    <key>CFBundleExecutable</key><string>CandySign</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --deep --strict "$bundle"
"$contents/MacOS/CandySign" --help
echo "$bundle"
