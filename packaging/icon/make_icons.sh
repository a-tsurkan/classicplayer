#!/bin/bash
# Regenerates the app icons from draw_icon.swift (macOS: needs Xcode command line tools and ffmpeg).
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
swiftc -O packaging/icon/draw_icon.swift -o "$tmp/draw_icon"
"$tmp/draw_icon" "$tmp/icon.png"
# macOS rounds the corners itself (and plates icons that are not its exact shape).
"$tmp/draw_icon" "$tmp/mac.png" --full-bleed
set_dir="$tmp/AppIcon.iconset"
mkdir "$set_dir"
for s in 16 32 128 256 512; do
  sips -z $s $s "$tmp/mac.png" --out "$set_dir/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$tmp/mac.png" --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o macos/AppIcon.icns
sips -z 256 256 "$tmp/icon.png" --out packaging/linux/classicplayer.png >/dev/null
ffmpeg -v error -y -i packaging/linux/classicplayer.png packaging/windows/classicplayer.ico
rm -rf "$tmp"
echo "Icons written: macos/AppIcon.icns, packaging/linux/classicplayer.png, packaging/windows/classicplayer.ico"
