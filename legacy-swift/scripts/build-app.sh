#!/usr/bin/env zsh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_BUNDLE="$ROOT_DIR/build/DragDrop.app"
CONTENTS_DIR="$APP_BUNDLE/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

echo "Compiling DragDrop..."
swiftc \
  "$ROOT_DIR/DragDrop/App/main.swift" \
  "$ROOT_DIR/DragDrop/App/AppDelegate.swift" \
  "$ROOT_DIR/DragDrop/Models/ImageFormat.swift" \
  "$ROOT_DIR/DragDrop/Models/DocumentFormat.swift" \
  "$ROOT_DIR/DragDrop/Models/FormatItem.swift" \
  "$ROOT_DIR/DragDrop/Services/AccessibilityManager.swift" \
  "$ROOT_DIR/DragDrop/Services/DragMonitor.swift" \
  "$ROOT_DIR/DragDrop/Services/ImageConversionService.swift" \
  "$ROOT_DIR/DragDrop/Services/DocumentConversionService.swift" \
  "$ROOT_DIR/DragDrop/UI/StatusBarController.swift" \
  "$ROOT_DIR/DragDrop/UI/RadialWheelPanelController.swift" \
  "$ROOT_DIR/DragDrop/UI/RadialWheelView.swift" \
  -framework AppKit \
  -framework ApplicationServices \
  -O \
  -o "$MACOS_DIR/DragDrop"

sed \
  -e 's/\$(DEVELOPMENT_LANGUAGE)/en/g' \
  -e 's/\$(EXECUTABLE_NAME)/DragDrop/g' \
  -e 's/\$(PRODUCT_BUNDLE_IDENTIFIER)/com.chaithawatpon.dragdrop/g' \
  -e 's/\$(PRODUCT_NAME)/DragDrop/g' \
  -e 's/\$(PRODUCT_BUNDLE_PACKAGE_TYPE)/APPL/g' \
  -e 's/\$(MARKETING_VERSION)/1.0/g' \
  -e 's/\$(CURRENT_PROJECT_VERSION)/1/g' \
  -e 's/\$(MACOSX_DEPLOYMENT_TARGET)/13.0/g' \
  "$ROOT_DIR/DragDrop/Resources/Info.plist" > "$CONTENTS_DIR/Info.plist"

codesign --force --sign - --entitlements "$ROOT_DIR/DragDrop/Resources/DragDrop.entitlements" "$APP_BUNDLE"

echo "Built successfully at: $APP_BUNDLE"
