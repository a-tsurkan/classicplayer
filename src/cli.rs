//! Command line switches modelled on MPC-HC's (`/fullscreen`, `/start ms`, `/sub`, `/close` …).
//! Both `--name` and `-name` work; on Windows `/name` too (on Unix `/` starts a path).

use crate::system::AfterPlayback;

#[derive(Default, Debug, PartialEq)]
pub struct CliOptions {
    pub sources: Vec<String>,
    pub subtitles: Vec<String>,
    pub audio: Vec<String>,
    pub start: Option<f64>,
    pub fullscreen: bool,
    pub minimized: bool,
    pub paused: bool,
    pub randomize: bool,
    pub preset: Option<u8>,
    pub after: Option<AfterPlayback>,
    pub help: bool,
    /// `--regvid` / `--regaud` / `--regall`: make ClassicPlayer the default player and exit.
    pub register: Option<crate::formats::Formats>,
}

pub const HELP: &str = "\
Usage: classicplayer [switches] [files, folders or URLs…]

  --open                 Open the file(s) without starting playback
  --play                 Start playback right away (default)
  --fullscreen, -f       Start in full screen
  --minimized            Start minimized
  --start <time>         Start at a position: seconds, mm:ss or hh:mm:ss
                         (also --start=<time>; MPC-style milliseconds with --startms)
  --sub <file>           Load an additional subtitle file (repeatable)
  --dub <file>           Load an additional audio file (repeatable)
  --randomize            Shuffle the playlist
  --viewpreset <1|2|3>   Minimal, Compact or Normal view
  --close                Exit after playback
  --playnext             Play the next file in the folder after playback
  --monitoroff           Turn off the monitor after playback
  --lock                 Lock the session after playback
  --standby              Sleep after playback
  --hibernate            Hibernate after playback
  --logoff               Log off after playback
  --shutdown             Shut down after playback
  --regvid               Make ClassicPlayer the default video player and exit
  --regaud               Make ClassicPlayer the default audio player and exit
  --regall               Both of the above
  --help, -h             Show this help

Folders are added recursively. A single file brings the other media files of its folder along
(see View → Auto-add Files from Folder).";

pub fn parse_time(text: &str) -> Option<f64> {
    let parts: Vec<Option<f64>> =
        text.trim().split(':').map(|p| p.trim().replace(',', ".").parse::<f64>().ok()).collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(Option::is_none) {
        return None;
    }
    Some(parts.into_iter().flatten().fold(0.0, |acc, v| acc * 60.0 + v))
}

pub fn parse(args: impl IntoIterator<Item = String>) -> CliOptions {
    let mut o = CliOptions::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        // macOS adds -psn_… when launched from Finder on old systems.
        if arg.starts_with("-psn_") {
            continue;
        }
        let switch = arg
            .strip_prefix("--")
            .or_else(|| arg.strip_prefix('-'))
            .or_else(|| if cfg!(windows) { arg.strip_prefix('/') } else { None });
        let Some(switch) = switch.filter(|s| !s.is_empty()) else {
            o.sources.push(arg);
            continue;
        };
        let (name, inline) = match switch.split_once('=') {
            Some((n, v)) => (n.to_lowercase(), Some(v.to_owned())),
            None => (switch.to_lowercase(), None),
        };
        let value = |args: &mut std::iter::Peekable<_>| inline.clone().or_else(|| args.next());
        match name.as_str() {
            "open" => o.paused = true,
            "play" => o.paused = false,
            "fullscreen" | "f" => o.fullscreen = true,
            "minimized" => o.minimized = true,
            "randomize" => o.randomize = true,
            "start" => o.start = value(&mut args).and_then(|v| parse_time(&v)),
            "startms" => o.start = value(&mut args).and_then(|v| v.parse::<f64>().ok()).map(|ms| ms / 1000.0),
            "sub" => o.subtitles.extend(value(&mut args)),
            "dub" => o.audio.extend(value(&mut args)),
            "viewpreset" => o.preset = value(&mut args).and_then(|v| v.parse().ok()).filter(|p| (1..=3).contains(p)),
            "close" => o.after = Some(AfterPlayback::Exit),
            "playnext" => o.after = Some(AfterPlayback::PlayNextInFolder),
            "monitoroff" => o.after = Some(AfterPlayback::MonitorOff),
            "lock" => o.after = Some(AfterPlayback::Lock),
            "standby" => o.after = Some(AfterPlayback::Sleep),
            "hibernate" => o.after = Some(AfterPlayback::Hibernate),
            "logoff" => o.after = Some(AfterPlayback::LogOff),
            "shutdown" => o.after = Some(AfterPlayback::Shutdown),
            "regvid" => o.register = Some(crate::formats::Formats::Video),
            "regaud" => o.register = Some(crate::formats::Formats::Audio),
            "regall" => o.register = Some(crate::formats::Formats::All),
            "help" | "h" | "?" => o.help = true,
            _ => {}
        }
    }
    o.sources.retain(|s| crate::media::is_url(s) || std::path::Path::new(s).exists());
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn switches() {
        let o = parse(args(&["--fullscreen", "--start", "1:30", "--sub=a.srt", "-close", "https://x/y.m3u8",
                             "--viewpreset", "2", "--randomize", "-psn_0_123", "/does/not/exist.mkv"]));
        assert!(o.fullscreen && o.randomize);
        assert_eq!(o.start, Some(90.0));
        assert_eq!(o.subtitles, ["a.srt"]);
        assert_eq!(o.after, Some(AfterPlayback::Exit));
        assert_eq!(o.preset, Some(2));
        assert_eq!(o.sources, ["https://x/y.m3u8"]);
        assert_eq!(parse(args(&["--startms", "2500"])).start, Some(2.5));
        assert_eq!(parse(args(&["--regvid"])).register, Some(crate::formats::Formats::Video));
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("01:02:03"), Some(3723.0));
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(parse_time("x"), None);
    }
}
