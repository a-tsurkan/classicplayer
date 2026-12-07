//! File helpers: media/subtitle detection, recursive folder expansion, natural sort.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Video formats, after MPC-HC's `MediaFormats.cpp` (minus DirectShow-only ones), plus raw streams mpv reads.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "avi", "mpg", "mpeg", "mpe", "m1v", "m2v", "mpv2", "mp2v", "pva", "evo", "m2p", "ts", "tp", "trp", "m2t", "m2ts",
    "mts", "rec", "ssif", "vob", "mkv", "mk3d", "webm", "mp4", "m4v", "mp4v", "mpv4", "hdmov", "mov", "qt", "3gp",
    "3gpp", "3g2", "3gp2", "flv", "f4v", "ogm", "ogv", "rm", "rmvb", "wmv", "wmp", "wm", "asf", "smk", "bik", "fli",
    "flc", "flic", "ivf", "divx", "xvid", "amv", "mxf", "dv", "dav", "y4m", "nut", "hevc", "h264", "264", "265",
    "h265", "av1", "obu", "vp9",
];

/// Audio formats (MPC-HC's audio categories that FFmpeg decodes).
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "3ga", "ac3", "eac3", "dts", "dtshd", "dtsma", "aif", "aifc", "aiff", "alac", "amr", "ape", "au", "snd", "flac",
    "m4a", "m4b", "m4r", "aac", "mka", "mp3", "mpa", "mp2", "m1a", "m2a", "mpc", "ofr", "ofs", "ogg", "oga", "opus",
    "ra", "tak", "tta", "wav", "w64", "wma", "wv", "weba", "aob", "mlp", "thd", "spx", "caf", "dsf", "dff",
];

/// Playlists and cue sheets.
pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls", "mpcpl", "asx", "wpl", "cue"];

pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "sami", "txt", "lrc", "ttml", "dfxp", "usf"];

/// Filter list for "Open File" dialogs. macOS merges all filters into one allowed-types list, so only
/// playable files are selectable there; elsewhere they form the usual type dropdown.
pub fn media_filters(mut dialog: rfd::FileDialog) -> rfd::FileDialog {
    let all: Vec<&str> =
        VIDEO_EXTENSIONS.iter().chain(AUDIO_EXTENSIONS).chain(PLAYLIST_EXTENSIONS).copied().collect();
    dialog = dialog.add_filter("Media files (all types)", &all);
    if !cfg!(target_os = "macos") {
        dialog = dialog
            .add_filter("Video", VIDEO_EXTENSIONS)
            .add_filter("Audio", AUDIO_EXTENSIONS)
            .add_filter("Playlists", PLAYLIST_EXTENSIONS)
            .add_filter("All files", &["*"]);
    }
    dialog
}

pub fn subtitle_filters(dialog: rfd::FileDialog) -> rfd::FileDialog {
    let dialog = dialog.add_filter("Subtitles", SUBTITLE_EXTENSIONS);
    if cfg!(target_os = "macos") { dialog } else { dialog.add_filter("All files", &["*"]) }
}

pub fn audio_filters(dialog: rfd::FileDialog) -> rfd::FileDialog {
    let dialog = dialog.add_filter("Audio", AUDIO_EXTENSIONS);
    if cfg!(target_os = "macos") { dialog } else { dialog.add_filter("All files", &["*"]) }
}

pub fn playlist_filters(dialog: rfd::FileDialog) -> rfd::FileDialog {
    dialog.add_filter("Playlists", &["m3u", "m3u8", "pls", "mpcpl"])
}

fn extension(path: &str) -> String {
    Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_url(source: &str) -> bool {
    source.contains("://")
}

pub fn is_subtitle(source: &str) -> bool {
    !is_url(source) && SUBTITLE_EXTENSIONS.contains(&extension(source).as_str())
}

/// Playlist files we read ourselves (m3u/m3u8/pls/mpcpl); a cue sheet is played by mpv directly.
pub fn is_playlist_file(source: &str) -> bool {
    !is_url(source) && ["m3u", "m3u8", "pls", "mpcpl"].contains(&extension(source).as_str())
}

/// An http(s) address that may be a playlist to download (an IPTV provider's m3u, `get.php?…&type=m3u`).
/// A `.m3u8` address is usually an HLS stream: the download tells (see `playlist::fetch`).
pub fn is_remote_playlist(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    let query = lower.split_once('?').map(|(_, q)| q).unwrap_or("");
    [".m3u", ".m3u8", ".pls"].iter().any(|ext| path.ends_with(ext))
        || query.split('&').any(|kv| matches!(kv, "type=m3u" | "type=m3u_plus" | "output=m3u" | "output=m3u8"))
}

/// Video or audio file (what folder scans pick up).
pub fn is_media(path: &Path) -> bool {
    path.extension()
        .map(|e| {
            let e = e.to_string_lossy().to_lowercase();
            VIDEO_EXTENSIONS.contains(&e.as_str()) || AUDIO_EXTENSIONS.contains(&e.as_str())
        })
        .unwrap_or(false)
}

pub fn is_audio_only(source: &str) -> bool {
    AUDIO_EXTENSIONS.contains(&extension(source).as_str())
}

/// What "Open DVD/BD" found in a folder.
pub enum Disc {
    /// Blu-ray structure: play through libbluray.
    BluRay(String),
    /// DVD-Video: the VOB files of the main title set (this mpv has no DVD navigation).
    Dvd(Vec<String>),
}

pub fn find_disc(folder: &Path) -> Option<Disc> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_uppercase()).unwrap_or_default();
    let root = if ["BDMV", "VIDEO_TS"].contains(&name(folder).as_str()) { folder.parent()? } else { folder };
    if root.join("BDMV").is_dir() {
        return Some(Disc::BluRay(root.to_string_lossy().into_owned()));
    }
    let video_ts = root.join("VIDEO_TS");
    let dir = if video_ts.is_dir() { video_ts } else { root.to_path_buf() };
    let vobs = dvd_main_title(&dir);
    (!vobs.is_empty()).then_some(Disc::Dvd(vobs))
}

/// VTS_xx_1.VOB … VTS_xx_N.VOB of the largest title set (VTS_xx_0 is its menu).
fn dvd_main_title(dir: &Path) -> Vec<String> {
    let mut sets: std::collections::BTreeMap<String, (u64, Vec<(u32, PathBuf)>)> = Default::default();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let file = entry.file_name().to_string_lossy().to_uppercase();
        let Some(rest) = file.strip_prefix("VTS_").and_then(|r| r.strip_suffix(".VOB")) else { continue };
        let Some((set, part)) = rest.split_once('_') else { continue };
        let Ok(part) = part.parse::<u32>() else { continue };
        if part == 0 {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let slot = sets.entry(set.to_owned()).or_default();
        slot.0 += size;
        slot.1.push((part, entry.path()));
    }
    let Some((_, mut parts)) = sets.into_values().max_by_key(|(size, _)| *size) else { return Vec::new() };
    parts.sort_by_key(|(n, _)| *n);
    parts.into_iter().map(|(_, p)| p.to_string_lossy().into_owned()).collect()
}

pub fn display_name(source: &str) -> String {
    if is_url(source) {
        return source.to_owned();
    }
    Path::new(source).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| source.to_owned())
}

/// Folders (including all subfolders) become their media files in natural order;
/// files and URLs pass through unchanged.
pub fn expand(sources: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for source in sources {
        let path = Path::new(source);
        if !is_url(source) && path.is_dir() {
            let mut files = Vec::new();
            walk(path, &mut files);
            files.sort_by(|a, b| natural_path_cmp(a, b));
            out.extend(files.into_iter().map(|p| p.to_string_lossy().into_owned()));
        } else {
            out.push(source.clone());
        }
    }
    out
}

/// Media files in the same folder as `file` (not recursive), in natural order, `file` included.
/// Used to fill the playlist when a single file is opened, as MPC does.
pub fn siblings(file: &str) -> Vec<String> {
    let path = Path::new(file);
    let Some(dir) = path.parent().filter(|_| !is_url(file) && path.is_file()) else {
        return vec![file.to_owned()];
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.path())
                .filter(|p| is_media(p))
                .collect()
        })
        .unwrap_or_default();
    if !files.iter().any(|p| p == path) {
        files.push(path.to_path_buf());
    }
    files.sort_by(|a, b| natural_path_cmp(a, b));
    files.into_iter().map(|p| p.to_string_lossy().into_owned()).collect()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else { continue };
        if file_type.is_dir() {
            walk(&path, out);
        } else if is_media(&path) {
            out.push(path);
        }
    }
}

/// "Season 1/Ep 2" < "Season 1/Ep 10" < "Season 2/Ep 1".
pub fn natural_path_cmp(a: &Path, b: &Path) -> Ordering {
    let ca: Vec<_> = a.components().collect();
    let cb: Vec<_> = b.components().collect();
    for (x, y) in ca.iter().zip(cb.iter()) {
        let o = natural_cmp(&x.as_os_str().to_string_lossy(), &y.as_os_str().to_string_lossy());
        if o != Ordering::Equal {
            return o;
        }
    }
    ca.len().cmp(&cb.len())
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    b.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["Ep 10", "ep 2", "Ep 1", "Ep 9"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Ep 1", "ep 2", "Ep 9", "Ep 10"]);
    }

    #[test]
    fn siblings_of_file() {
        let dir = std::env::temp_dir().join(format!("classicplayer-siblings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        for name in ["Ep 10.mkv", "Ep 2.mp4", "Ep 1.avi", "notes.txt", "Ep 1.srt", ".hidden.mkv", "Sub/Ep 3.mkv"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let opened = dir.join("Ep 2.mp4").to_string_lossy().into_owned();
        let names: Vec<String> = siblings(&opened).iter().map(|s| display_name(s)).collect();
        assert_eq!(names, ["Ep 1.avi", "Ep 2.mp4", "Ep 10.mkv"]);
        assert_eq!(siblings("https://example.com/a.mp4"), ["https://example.com/a.mp4"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dvd_title_set() {
        let dir = std::env::temp_dir().join(format!("classicplayer-dvd-{}", std::process::id()));
        let ts = dir.join("VIDEO_TS");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&ts).unwrap();
        for (name, size) in [("VTS_01_0.VOB", 900), ("VTS_01_1.VOB", 10), ("VTS_02_0.VOB", 5), ("VTS_02_2.VOB", 300),
                             ("VTS_02_1.VOB", 300), ("VIDEO_TS.VOB", 1000)] {
            std::fs::write(ts.join(name), vec![0u8; size]).unwrap();
        }
        let Some(Disc::Dvd(vobs)) = find_disc(&dir) else { panic!("no DVD found") };
        let names: Vec<String> = vobs.iter().map(|s| display_name(s)).collect();
        assert_eq!(names, ["VTS_02_1.VOB", "VTS_02_2.VOB"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_order() {
        let mut v = vec![PathBuf::from("S2/Ep 1"), PathBuf::from("S1/Ep 10"), PathBuf::from("S1/Ep 2"), PathBuf::from("Intro")];
        v.sort_by(|a, b| natural_path_cmp(a, b));
        let names: Vec<_> = v.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Intro", "S1/Ep 2", "S1/Ep 10", "S2/Ep 1"]);
    }
}
