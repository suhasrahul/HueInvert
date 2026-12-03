#!/bin/bash
# Builds a universal (Apple Silicon + Intel) HueInvert.app into ./build.
# Set SIGN_IDENTITY to a real certificate name (or SHA-1) to keep the Screen Recording
# permission across rebuilds (defaults to ad-hoc signing "-"). Releases are signed in CI
# with a stable self-signed certificate (see .github/workflows/release.yml).
set -euo pipefail
cd "$(dirname "$0")/.."

# One architecture at a time, then lipo: a combined `--arch arm64 --arch x86_64` build goes
# through xcbuild, which some Xcode versions (e.g. on CI runners) can't handle. Each binary is
# copied out right away because some toolchains share one output folder between archs.
mkdir -p build
for ARCH in arm64 x86_64; do
  swift build -c release --arch "$ARCH"
  cp "$(swift build -c release --arch "$ARCH" --show-bin-path)/HueInvert" "build/HueInvert-$ARCH"
done
BIN=build/HueInvert-universal
lipo -create -output "$BIN" build/HueInvert-arm64 build/HueInvert-x86_64

APP=build/HueInvert.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/HueInvert"
cp Resources/Info.plist "$APP/Contents/Info.plist"
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"

if [[ "${SIGN_IDENTITY:--}" == "-" ]]; then
  codesign --force --sign - "$APP"
else
  # SIGN_KEYCHAIN: optional keychain holding the identity (CI uses a temporary one).
  codesign --force --options runtime --timestamp ${SIGN_KEYCHAIN:+--keychain "$SIGN_KEYCHAIN"} \
    --sign "$SIGN_IDENTITY" "$APP"
fi
echo "✓ Built $APP ($(lipo -archs "$APP/Contents/MacOS/HueInvert"))"
