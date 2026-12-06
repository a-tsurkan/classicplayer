//! File associations: MPC-HC's Options → Formats and its `/regvid` `/regaud` `/regall` switches.
//!
//! - macOS: LaunchServices default handler for each type (no prompt).
//! - Linux: `xdg-mime default classicplayer.desktop <mime types>`.
//! - Windows 10+: only the user may pick default apps, so the Default apps settings page is opened.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Formats {
    Video,
    Audio,
    All,
}

impl Formats {
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::All => "Video and Audio",
        }
    }

    fn video(self) -> bool {
        self != Self::Audio
    }

    fn audio(self) -> bool {
        self != Self::Video
    }

    /// Makes ClassicPlayer the default player for these files; `Ok`/`Err` carry a message for the user.
    pub fn register(self) -> Result<String, String> {
        #[cfg(target_os = "macos")]
        {
            use crate::media::{AUDIO_EXTENSIONS, VIDEO_EXTENSIONS};
            let (mut count, mut failed) = (0, Vec::new());
            if self.video() {
                let (n, f) = crate::macos::set_default_for(VIDEO_EXTENSIONS, "public.movie");
                count += n;
                failed.extend(f);
            }
            if self.audio() {
                let (n, f) = crate::macos::set_default_for(AUDIO_EXTENSIONS, "public.audio");
                count += n;
                failed.extend(f);
            }
            if failed.is_empty() {
                Ok(format!("ClassicPlayer is now the default for {} ({count} file types)", self.label().to_lowercase()))
            } else {
                Err(format!("Set {count} file types; failed: {}", failed.join(", ")))
            }
        }
        #[cfg(windows)]
        {
            let _ = self;
            let _ = std::process::Command::new("cmd").args(["/C", "start", "", "ms-settings:defaultapps"]).spawn();
            Err("Windows lets only you choose default apps: pick ClassicPlayer in Settings → Default apps".into())
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut mimes: Vec<&str> = Vec::new();
            if self.video() {
                mimes.extend(VIDEO_MIME);
            }
            if self.audio() {
                mimes.extend(AUDIO_MIME);
            }
            match std::process::Command::new("xdg-mime").args(["default", "classicplayer.desktop"]).args(&mimes).status() {
                Ok(s) if s.success() => {
                    Ok(format!("ClassicPlayer is now the default for {} ({} types)", self.label().to_lowercase(), mimes.len()))
                }
                Ok(s) => Err(format!("xdg-mime failed ({s}); is classicplayer.desktop installed?")),
                Err(e) => Err(format!("xdg-mime: {e}")),
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
const VIDEO_MIME: &[&str] = &[
    "video/mp4", "video/x-matroska", "video/webm", "video/x-msvideo", "video/avi", "video/quicktime", "video/mpeg",
    "video/mp2t", "video/x-ms-wmv", "video/x-ms-asf", "video/x-flv", "video/ogg", "video/3gpp", "video/3gpp2",
    "video/x-m4v", "video/vnd.rn-realvideo", "video/dv", "video/x-ogm+ogg", "application/vnd.rn-realmedia",
];

#[cfg(all(unix, not(target_os = "macos")))]
const AUDIO_MIME: &[&str] = &[
    "audio/mpeg", "audio/mp4", "audio/x-m4a", "audio/aac", "audio/flac", "audio/x-flac", "audio/ogg", "audio/opus",
    "audio/x-vorbis+ogg", "audio/wav", "audio/x-wav", "audio/x-ms-wma", "audio/x-ape", "audio/x-wavpack",
    "audio/ac3", "audio/x-matroska", "audio/x-aiff",
];
