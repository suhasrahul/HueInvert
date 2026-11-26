#!/bin/bash
# Builds a universal (Apple Silicon + Intel) HueInvert.app into ./build.
# Set SIGN_IDENTITY to a real certificate name to keep the Screen Recording
# permission across rebuilds (defaults to ad-hoc signing "-").
set -euo pipefail
cd "$(dirname "$0")/.."

swift build -c release --arch arm64 --arch x86_64
BIN=$(swift build -c release --arch arm64 --arch x86_64 --show-bin-path)/HueInvert

APP=build/HueInvert.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/HueInvert"
cp Resources/Info.plist "$APP/Contents/Info.plist"
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"

if [[ "${SIGN_IDENTITY:--}" == "-" ]]; then
  codesign --force --sign - "$APP"
else
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
fi
echo "✓ Built $APP ($(lipo -archs "$APP/Contents/MacOS/HueInvert"))"
