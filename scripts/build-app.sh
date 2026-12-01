#!/usr/bin/env zsh
# Builds build/Cyclone.app: release binary, Info.plist (menu-bar only), ad-hoc signature.
set -euo pipefail
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/build/Cyclone.app"

cd "$ROOT"
cargo build --release
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "${CARGO_TARGET_DIR:-target}/release/cyclone" "$APP/Contents/MacOS/Cyclone"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>Cyclone</string>
  <key>CFBundleIdentifier</key><string>com.chaithawatpon.cyclone</string>
  <key>CFBundleName</key><string>Cyclone</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$APP"
echo "Built $APP ($(du -sh "$APP" | cut -f1))"
