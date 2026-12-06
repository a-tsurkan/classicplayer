#!/bin/bash
# Builds build/ClassicPlayer.app (release, ad-hoc signed) on macOS.
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release
APP="build/ClassicPlayer.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/classicplayer "$APP/Contents/MacOS/classicplayer"
cp macos/Info.plist "$APP/Contents/Info.plist"
cp macos/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
codesign --force --sign - "$APP" >/dev/null
echo "Built $(pwd)/$APP"
