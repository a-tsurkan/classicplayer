Media Player Classic–style player on libmpv (Rust + egui): MPC-HC menus, shortcuts and command line
switches, playlist, A-B repeat, thumbnails, music visualizations. What is ported is listed in
[FEATURES.md](https://github.com/a-tsurkan/classicplayer/blob/main/FEATURES.md).

## Install

**Windows (x64)** — `ClassicPlayer-windows-x86_64.zip`: unpack anywhere and run `classicplayer.exe`
(libmpv is included). SmartScreen may warn about an unsigned app: More info → Run anyway.

**Linux (x86_64, glibc 2.39+: Ubuntu 24.04, Debian 13, Fedora 40, Arch…)** —
`ClassicPlayer-linux-x86_64.tar.gz`: install libmpv (`sudo apt install libmpv2`,
`sudo dnf install mpv-libs` or `sudo pacman -S mpv`), unpack and run `./install.sh`
(installs to `~/.local`). `classicplayer --regvid` makes it the default video player.

**macOS (Apple silicon, 14+)** — `ClassicPlayer-macos-arm64.zip`: needs `brew install mpv`.
Unpack, move `ClassicPlayer.app` to Applications and, since the app is not notarized, run once:
`xattr -dr com.apple.quarantine /Applications/ClassicPlayer.app`.
Options → Formats (or `--regvid`) makes it the default video player.
