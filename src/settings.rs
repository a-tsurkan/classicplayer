//! Persisted state and options (MPC-HC's Options pages that apply to this player).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::system::AfterPlayback;
use crate::visualizer::Visualization;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum OnTop {
    #[default]
    Default,
    Always,
    WhilePlaying,
    WhilePlayingVideo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TitleStyle {
    #[default]
    FileName,
    FullPath,
    AppName,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ZoomOnOpen {
    Off,
    Half,
    #[default]
    Normal,
    Double,
    AutoFit,
    AutoFitLarger,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Favorite {
    pub name: String,
    pub source: String,
    pub position: f64,
}

/// A favorite IPTV channel: found again in a playlist by `key` (its `tvg-id` or name).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FavoriteChannel {
    pub key: String,
    pub title: String,
    pub source: String,
}

/// Archive (catch-up) mode chosen by hand for a provider's server.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ArchiveSetting {
    /// "flussonic", "shift", "xc", or "off".
    pub mode: String,
    pub days: u32,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub volume: Option<f64>,
    pub recent: Vec<String>,
    pub resume: HashMap<String, f64>,
    pub favorites: Vec<Favorite>,
    pub favorite_channels: Vec<FavoriteChannel>,
    /// Extra program guide (XMLTV) addresses, comma separated, for playlists that name none.
    pub epg_url: String,
    /// Archive modes by server ("host:port"), for playlists that do not name one.
    pub archive_modes: HashMap<String, ArchiveSetting>,

    // View
    pub show_menu: bool,
    pub show_seekbar: bool,
    pub show_controls: bool,
    pub show_status: bool,
    pub show_info: bool,
    pub show_stats: bool,
    pub show_playlist: bool,
    pub show_guide: bool,
    pub on_top: OnTop,

    // Player
    pub title_style: TitleStyle,
    pub remember_window: bool,
    /// x, y, width, height in points.
    pub window: Option<[f32; 4]>,
    pub zoom_on_open: ZoomOnOpen,
    pub autofit_percent: u32,
    pub exit_fullscreen_at_end: bool,
    pub hide_playlist_fullscreen: bool,
    pub remember_position: bool,
    pub osd: bool,
    /// Status bar shows remaining time instead of elapsed.
    pub show_remaining: bool,
    /// Opening a single file also queues the other media files from its folder.
    pub auto_add_folder: bool,

    // Playback
    pub jump_small: f64,
    pub jump_medium: f64,
    pub jump_large: f64,
    pub volume_step: f64,
    /// Extra amplification in percent (0–300), like MPC-HC's volume boost.
    pub volume_boost: f64,
    pub normalize: bool,
    pub next_on_error: bool,
    pub after_playback: AfterPlayback,
    pub hwdec: bool,
    /// Picture shown while playing music.
    pub visualization: Visualization,

    // Audio / subtitles
    pub audio_lang: String,
    pub sub_lang: String,
    pub sub_auto_load: bool,
    pub sub_font: String,
    pub sub_font_size: f64,
    pub sub_color: [u8; 3],
    pub sub_border_color: [u8; 3],
    pub sub_border_size: f64,
    pub sub_override_style: bool,

    // Screenshots / thumbnails
    pub screenshot_dir: Option<String>,
    pub screenshot_format: String,
    pub thumb_rows: u32,
    pub thumb_columns: u32,
    pub thumb_width: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: None,
            recent: Vec::new(),
            resume: HashMap::new(),
            favorites: Vec::new(),
            favorite_channels: Vec::new(),
            epg_url: String::new(),
            archive_modes: HashMap::new(),
            show_menu: true,
            show_seekbar: true,
            show_controls: true,
            show_status: true,
            show_info: false,
            show_stats: false,
            show_playlist: false,
            show_guide: true,
            on_top: OnTop::Default,
            title_style: TitleStyle::FileName,
            remember_window: false,
            window: None,
            zoom_on_open: ZoomOnOpen::Normal,
            autofit_percent: 75,
            exit_fullscreen_at_end: true,
            hide_playlist_fullscreen: true,
            remember_position: true,
            osd: true,
            show_remaining: false,
            auto_add_folder: true,
            jump_small: 1.0,
            jump_medium: 5.0,
            jump_large: 20.0,
            volume_step: 5.0,
            volume_boost: 0.0,
            normalize: false,
            next_on_error: true,
            after_playback: AfterPlayback::DoNothing,
            hwdec: true,
            visualization: Visualization::default(),
            audio_lang: String::new(),
            sub_lang: String::new(),
            sub_auto_load: true,
            sub_font: String::new(),
            sub_font_size: 55.0,
            sub_color: [255, 255, 255],
            sub_border_color: [0, 0, 0],
            sub_border_size: 3.0,
            sub_override_style: false,
            screenshot_dir: None,
            screenshot_format: "png".into(),
            thumb_rows: 4,
            thumb_columns: 4,
            thumb_width: 1024,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("ClassicPlayer").join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn add_recent(&mut self, source: &str) {
        self.recent.retain(|s| s != source);
        self.recent.insert(0, source.to_owned());
        self.recent.truncate(20);
    }

    pub fn screenshot_dir(&self) -> PathBuf {
        self.screenshot_dir
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(dirs::desktop_dir)
            .or_else(dirs::picture_dir)
            .unwrap_or_else(std::env::temp_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_files_still_load() {
        let old = r#"{"volume":0.5,"recent":["/a.mkv"],"resume":{},"auto_add_folder":false}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.volume, Some(0.5));
        assert!(!s.auto_add_folder);
        assert_eq!(s.jump_medium, 5.0);
        assert!(s.show_seekbar);
    }
}
