#!/bin/sh
# Installs ClassicPlayer for the current user (~/.local). Needs libmpv:
#   Debian/Ubuntu: sudo apt install libmpv2    Fedora: sudo dnf install mpv-libs    Arch: sudo pacman -S mpv
# Then, to make it the default video player:  classicplayer --regvid
set -e
cd "$(dirname "$0")"
PREFIX="${PREFIX:-$HOME/.local}"
install -Dm755 classicplayer "$PREFIX/bin/classicplayer"
install -Dm644 classicplayer.desktop "$PREFIX/share/applications/classicplayer.desktop"
install -Dm644 classicplayer.png "$PREFIX/share/icons/hicolor/256x256/apps/classicplayer.png"
update-desktop-database "$PREFIX/share/applications" 2>/dev/null || true
echo "Installed to $PREFIX/bin/classicplayer"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) echo "Add $PREFIX/bin to PATH to run it from a terminal." ;; esac
