#!/bin/bash
# Clean install for developers: builds, leaves exactly ONE HueInvert on the system
# (/Applications), clears stale Screen Recording entries from older builds, and launches.
set -euo pipefail
cd "$(dirname "$0")/.."
BUNDLE_ID=dev.hueinvert.HueInvert
LSREG=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

./scripts/build-app.sh

echo "→ quitting running copies"
osascript -e "quit app id \"$BUNDLE_ID\"" >/dev/null 2>&1 || true
sleep 1
pkill -f "HueInvert.app/Contents/MacOS/HueInvert" 2>/dev/null || true

echo "→ ejecting mounted HueInvert disk images"
for v in /Volumes/HueInvert*; do [[ -d "$v" ]] && hdiutil detach "$v" -quiet || true; done

echo "→ installing to /Applications"
rm -rf /Applications/HueInvert.app
ditto build/HueInvert.app /Applications/HueInvert.app
"$LSREG" -u "$PWD/build/HueInvert.app" >/dev/null 2>&1 || true   # so macOS never launches the build copy
"$LSREG" -f /Applications/HueInvert.app

echo "→ clearing stale Screen Recording entries"
tccutil reset ScreenCapture "$BUNDLE_ID" >/dev/null 2>&1 || true

open /Applications/HueInvert.app
echo "✓ HueInvert installed. Follow the setup guide that just opened."
