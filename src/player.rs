//! Playback engine: wraps mpv, tracks state from property events.

use crate::mpv::{Event, Format, Mpv, PropValue};
use crate::settings::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoopMode {
    Off,
    File,
    Playlist,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub kind: String, // "video", "audio", "sub"
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub selected: bool,
    pub external: bool,
    /// A cover picture rather than a real video stream.
    pub albumart: bool,
}

impl Track {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.lang.is_empty() {
            parts.push(format!("[{}]", self.lang));
        }
        if !self.codec.is_empty() {
            parts.push(format!("({})", self.codec));
        }
        if self.external {
            parts.push("— external".into());
        }
        if parts.is_empty() { format!("Track {}", self.id) } else { parts.join(" ") }
    }
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub title: String,
    pub time: f64,
}

#[derive(Clone, Debug)]
pub struct Edition {
    pub id: i64,
    pub title: String,
}

/// Something the UI should react to after processing mpv events.
pub enum Notice {
    Ready,
    Ended,
    Failed(String),
    VideoSize,
}

pub struct Player {
    pub mpv: Mpv,
    pub source: Option<String>,
    pub ready: bool,
    pub duration: f64,
    pub position: f64,
    pub video_size: (f64, f64),
    pub buffering: bool,
    pub tracks: Vec<Track>,
    pub chapters: Vec<Chapter>,
    pub current_chapter: i64,
    pub editions: Vec<Edition>,
    pub current_edition: i64,
    pub secondary_sub: Option<i64>,
    /// Extra amplification in percent (0–300).
    pub boost: f64,
    pub speed: f64,
    pub volume: f64, // 0..=1
    pub muted: bool,
    pub loop_mode: LoopMode,
    /// Audio goes through a visualization graph (`lavfi-complex`), which owns the track choice.
    pub audio_via_filter: bool,
    paused: bool,
    stopped: bool,
    eof_handled: bool,
    /// mpv's own user agent, restored after an IPTV channel that set another.
    default_user_agent: Option<String>,
}

impl Player {
    pub fn new(settings: &Settings) -> Result<Self, String> {
        let screenshots = settings.screenshot_dir().to_string_lossy().into_owned();
        let gain = format!("{:.2}", boost_db(settings.volume_boost));
        let mut options: Vec<(&str, &str)> = vec![
            ("vo", "libmpv"),
            ("hwdec", if settings.hwdec { "auto-safe" } else { "no" }),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("osd-level", "0"),
            ("sub-auto", if settings.sub_auto_load { "fuzzy" } else { "no" }),
            ("audio-file-auto", "fuzzy"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("screenshot-directory", &screenshots),
            ("screenshot-format", &settings.screenshot_format),
            ("volume-gain", &gain),
            ("ytdl", "yes"),
        ];
        if !settings.audio_lang.trim().is_empty() {
            options.push(("alang", settings.audio_lang.trim()));
        }
        if !settings.sub_lang.trim().is_empty() {
            options.push(("slang", settings.sub_lang.trim()));
        }
        // CLASSICPLAYER_MPV_LOG=/path/mpv.log writes mpv's debug log there.
        let log_file = std::env::var("CLASSICPLAYER_MPV_LOG").unwrap_or_default();
        if !log_file.is_empty() {
            options.push(("log-file", &log_file));
        }
        let ytdl_opt;
        if let Some(path) = ["/opt/homebrew/bin/yt-dlp", "/usr/local/bin/yt-dlp", "/usr/bin/yt-dlp"]
            .iter()
            .find(|p| std::path::Path::new(p).exists())
        {
            ytdl_opt = format!("ytdl_hook-ytdl_path={path}");
            options.push(("script-opts", &ytdl_opt));
        }
        let mpv = Mpv::new(&options)?;
        for (name, format) in [
            ("time-pos", Format::Double),
            ("duration", Format::Double),
            ("pause", Format::Flag),
            ("eof-reached", Format::Flag),
            ("paused-for-cache", Format::Flag),
            ("dwidth", Format::Int),
            ("dheight", Format::Int),
            ("track-list", Format::None),
            ("chapter-list", Format::None),
            ("chapter", Format::Int),
            ("edition-list", Format::None),
            ("current-edition", Format::Int),
            ("speed", Format::Double),
        ] {
            mpv.observe(name, format);
        }
        Ok(Self {
            mpv,
            source: None,
            ready: false,
            duration: 0.0,
            position: 0.0,
            video_size: (0.0, 0.0),
            buffering: false,
            tracks: Vec::new(),
            chapters: Vec::new(),
            current_chapter: -1,
            editions: Vec::new(),
            current_edition: -1,
            secondary_sub: None,
            boost: settings.volume_boost.clamp(0.0, 300.0),
            speed: 1.0,
            volume: 1.0,
            muted: false,
            loop_mode: LoopMode::Off,
            audio_via_filter: false,
            paused: false,
            stopped: false,
            eof_handled: false,
            default_user_agent: None,
        })
    }

    pub fn state(&self) -> State {
        if self.source.is_none() {
            State::Idle
        } else if self.stopped {
            State::Stopped
        } else if self.paused {
            State::Paused
        } else {
            State::Playing
        }
    }

    pub fn has_video(&self) -> bool {
        self.video_size.0 > 0.0 && self.video_size.1 > 0.0
    }

    /// Whether the file has a real video stream (not just cover art).
    pub fn has_real_video(&self) -> bool {
        self.tracks.iter().any(|t| t.kind == "video" && !t.albumart)
    }

    /// Drains pending mpv events; returns what the UI needs to act on.
    pub fn process_events(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        while let Some(event) = self.mpv.poll_event() {
            match event {
                Event::Shutdown => break,
                Event::FileLoaded => {
                    self.ready = true;
                    self.eof_handled = false;
                    self.mpv.set_str("start", "none");
                    self.duration = self.mpv.get_f64("duration").unwrap_or(0.0);
                    self.refresh_tracks();
                    self.refresh_chapters();
                    notices.push(Notice::Ready);
                    // mpv reports dwidth/dheight only when they change, so a file with the same
                    // frame size as the previous one would never announce its video otherwise.
                    if let (Some(w), Some(h)) = (self.mpv.get_i64("dwidth"), self.mpv.get_i64("dheight")) {
                        if w > 0 && h > 0 && !self.has_video() {
                            self.video_size = (w as f64, h as f64);
                            notices.push(Notice::VideoSize);
                        }
                    }
                }
                Event::EndFile { error: Some(message) } => {
                    if self.source.is_some() {
                        self.stopped = true;
                        notices.push(Notice::Failed(message));
                    }
                }
                Event::EndFile { error: None } => {}
                Event::PropertyChange { name, value } => self.property_changed(&name, value, &mut notices),
            }
        }
        notices
    }

    fn property_changed(&mut self, name: &str, value: PropValue, notices: &mut Vec<Notice>) {
        match name {
            "time-pos" => {
                if self.source.is_some() {
                    self.position = value.as_f64().unwrap_or(0.0);
                }
            }
            "duration" => self.duration = value.as_f64().unwrap_or(0.0),
            "pause" => self.paused = value.as_bool(),
            "eof-reached" => {
                if value.as_bool() {
                    if !self.eof_handled && self.source.is_some() {
                        self.eof_handled = true;
                        notices.push(Notice::Ended);
                    }
                } else {
                    self.eof_handled = false;
                }
            }
            "paused-for-cache" => self.buffering = value.as_bool(),
            "dwidth" | "dheight" => {
                let v = value.as_i64().unwrap_or(0) as f64;
                if name == "dwidth" { self.video_size.0 = v } else { self.video_size.1 = v }
                if self.has_video() {
                    notices.push(Notice::VideoSize);
                }
            }
            "track-list" => self.refresh_tracks(),
            "chapter-list" => self.refresh_chapters(),
            "chapter" => self.current_chapter = value.as_i64().unwrap_or(-1),
            "edition-list" => self.refresh_editions(),
            "current-edition" => self.current_edition = value.as_i64().unwrap_or(-1),
            "speed" => self.speed = value.as_f64().unwrap_or(1.0),
            _ => {}
        }
    }

    // ---- opening ----

    /// `user_agent` / `referrer`: HTTP headers an IPTV playlist asks for (mpv's defaults otherwise).
    pub fn open(&mut self, source: &str, start_at: f64, user_agent: Option<&str>, referrer: Option<&str>) {
        if self.default_user_agent.is_none() {
            self.default_user_agent = Some(self.mpv.get_str("user-agent").unwrap_or_default());
        }
        let default_agent = self.default_user_agent.clone().unwrap_or_default();
        self.mpv.set_str("user-agent", user_agent.unwrap_or(&default_agent));
        self.mpv.set_str("referrer", referrer.unwrap_or(""));
        self.source = Some(source.to_owned());
        self.ready = false;
        self.stopped = false;
        self.paused = false;
        self.eof_handled = false;
        self.tracks.clear();
        self.chapters.clear();
        self.current_chapter = -1;
        self.editions.clear();
        self.current_edition = -1;
        self.secondary_sub = None;
        self.audio_via_filter = false;
        self.duration = 0.0;
        self.position = 0.0;
        self.video_size = (0.0, 0.0);
        self.mpv.set_str("start", &if start_at > 0.0 { format!("{start_at:.3}") } else { "none".into() });
        self.mpv.set_flag("pause", false);
        self.mpv.command_async(&["loadfile", source, "replace"]);
    }

    pub fn close(&mut self) {
        self.mpv.command_async(&["stop"]);
        self.source = None;
        self.ready = false;
        self.tracks.clear();
        self.chapters.clear();
        self.duration = 0.0;
        self.position = 0.0;
        self.video_size = (0.0, 0.0);
    }

    // ---- transport ----

    pub fn play(&mut self) {
        if self.source.is_none() {
            return;
        }
        if self.stopped || self.eof_handled {
            self.mpv.command_async(&["seek", "0", "absolute+exact"]);
            self.eof_handled = false;
        }
        self.stopped = false;
        self.paused = false;
        self.mpv.set_flag("pause", false);
    }

    pub fn pause(&mut self) {
        if self.source.is_none() {
            return;
        }
        self.paused = true;
        self.mpv.set_flag("pause", true);
    }

    pub fn toggle_pause(&mut self) {
        if self.state() == State::Playing { self.pause() } else { self.play() }
    }

    pub fn stop(&mut self) {
        if self.source.is_none() {
            return;
        }
        self.pause();
        self.mpv.command_async(&["seek", "0", "absolute+exact"]);
        self.stopped = true;
        self.position = 0.0;
    }

    pub fn seek_to(&mut self, seconds: f64, precise: bool) {
        if self.source.is_none() {
            return;
        }
        let mut s = seconds.max(0.0);
        if self.duration > 0.0 {
            s = s.min(self.duration);
        }
        self.mpv.command_async(&["seek", &format!("{s:.3}"), if precise { "absolute+exact" } else { "absolute+keyframes" }]);
        self.stopped = false;
        self.position = s;
    }

    pub fn seek_by(&mut self, delta: f64) {
        if self.source.is_none() {
            return;
        }
        self.mpv.command_async(&["seek", &format!("{delta:.3}"), "relative+exact"]);
        self.stopped = false;
        self.position = (self.position + delta).clamp(0.0, self.duration.max(0.0));
    }

    pub fn frame_step(&mut self, forward: bool) {
        if self.source.is_none() {
            return;
        }
        self.stopped = false;
        self.paused = true;
        self.mpv.command_async(&[if forward { "frame-step" } else { "frame-back-step" }]);
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        self.mpv.set_f64("speed", speed);
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0.0, 1.0);
        self.mpv.set_f64("volume", self.volume * 100.0);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.mpv.set_flag("mute", muted);
    }

    pub fn set_boost(&mut self, percent: f64) {
        self.boost = percent.clamp(0.0, 300.0);
        self.mpv.set_f64("volume-gain", boost_db(self.boost));
    }

    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
        self.mpv.set_str("loop-file", if mode == LoopMode::File { "inf" } else { "no" });
    }

    // ---- tracks, chapters ----

    fn refresh_tracks(&mut self) {
        let count = self.mpv.get_i64("track-list/count").unwrap_or(0);
        self.tracks = (0..count)
            .filter_map(|i| {
                let p = format!("track-list/{i}/");
                Some(Track {
                    kind: self.mpv.get_str(&format!("{p}type"))?,
                    id: self.mpv.get_i64(&format!("{p}id"))?,
                    title: self.mpv.get_str(&format!("{p}title")).unwrap_or_default(),
                    lang: self.mpv.get_str(&format!("{p}lang")).unwrap_or_default(),
                    codec: self.mpv.get_str(&format!("{p}codec")).unwrap_or_default(),
                    selected: self.mpv.get_flag(&format!("{p}selected")).unwrap_or(false),
                    external: self.mpv.get_flag(&format!("{p}external")).unwrap_or(false),
                    albumart: self.mpv.get_flag(&format!("{p}albumart")).unwrap_or(false),
                })
            })
            .collect();
    }

    fn refresh_chapters(&mut self) {
        let count = self.mpv.get_i64("chapter-list/count").unwrap_or(0);
        self.chapters = (0..count)
            .map(|i| Chapter {
                title: self
                    .mpv
                    .get_str(&format!("chapter-list/{i}/title"))
                    .unwrap_or_else(|| format!("Chapter {}", i + 1)),
                time: self.mpv.get_f64(&format!("chapter-list/{i}/time")).unwrap_or(0.0),
            })
            .collect();
    }

    fn refresh_editions(&mut self) {
        let count = self.mpv.get_i64("edition-list/count").unwrap_or(0);
        self.editions = (0..count)
            .map(|i| Edition {
                id: self.mpv.get_i64(&format!("edition-list/{i}/id")).unwrap_or(i),
                title: self
                    .mpv
                    .get_str(&format!("edition-list/{i}/title"))
                    .unwrap_or_else(|| format!("Edition {}", i + 1)),
            })
            .collect();
        self.current_edition = self.mpv.get_i64("current-edition").unwrap_or(-1);
    }

    pub fn set_edition(&mut self, id: i64) {
        self.mpv.set_str("edition", &id.to_string());
        self.current_edition = id;
    }

    /// Selects the next/previous track of a kind (wrapping through "off" for subtitles).
    pub fn cycle_track(&mut self, kind: &str, forward: bool) -> Option<Track> {
        let tracks = self.tracks_of(kind);
        if tracks.is_empty() {
            return None;
        }
        let mut ids: Vec<Option<i64>> = tracks.iter().map(|t| Some(t.id)).collect();
        if kind == "sub" {
            ids.insert(0, None);
        }
        let current = tracks.iter().find(|t| t.selected).map(|t| t.id);
        let pos = ids.iter().position(|id| *id == current).unwrap_or(0) as isize;
        let n = ids.len() as isize;
        let next = ids[((pos + if forward { 1 } else { -1 }).rem_euclid(n)) as usize];
        self.select_track(kind, next);
        next.and_then(|id| tracks.into_iter().find(|t| t.id == id))
    }

    pub fn select_secondary_sub(&mut self, id: Option<i64>) {
        self.mpv.set_str("secondary-sid", &id.map(|v| v.to_string()).unwrap_or_else(|| "no".into()));
        self.secondary_sub = id;
    }

    pub fn tracks_of(&self, kind: &str) -> Vec<Track> {
        self.tracks.iter().filter(|t| t.kind == kind).cloned().collect()
    }

    pub fn select_track(&mut self, kind: &str, id: Option<i64>) {
        let property = match kind {
            "audio" => "aid",
            "video" => "vid",
            _ => "sid",
        };
        if !(kind == "audio" && self.audio_via_filter) {
            self.mpv.set_str(property, &id.map(|v| v.to_string()).unwrap_or_else(|| "no".into()));
        }
        for track in self.tracks.iter_mut().filter(|t| t.kind == kind) {
            track.selected = Some(track.id) == id;
        }
    }

    pub fn add_subtitle(&self, source: &str) {
        self.mpv.command_async(&["sub-add", source, "select"]);
    }

    pub fn add_audio(&self, source: &str) {
        self.mpv.command_async(&["audio-add", source, "select"]);
    }

    pub fn go_to_chapter(&mut self, index: usize) {
        if let Some(time) = self.chapters.get(index).map(|c| c.time) {
            self.seek_to(time, true);
            self.current_chapter = index as i64;
        }
    }

    pub fn current_chapter_title(&self) -> Option<&str> {
        usize::try_from(self.current_chapter).ok().and_then(|i| self.chapters.get(i)).map(|c| c.title.as_str())
    }

    /// Default screenshot file name: "<name> <hh.mm.ss.mmm>.<ext>" (MPC-HC style).
    pub fn screenshot_name(&self, ext: &str) -> String {
        let stem = self
            .source
            .as_deref()
            .map(|s| crate::media::display_name(s))
            .map(|n| std::path::Path::new(&n).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(n))
            .unwrap_or_else(|| "snapshot".into());
        let ms = (self.position * 1000.0).max(0.0) as i64;
        format!("{stem}_snapshot_{:02}.{:02}.{:02}.{:03}.{ext}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
            .replace(['/', '\\', ':'], "_")
    }

    /// Writes the current frame to `path` (format from the extension). Blocks until written.
    pub fn screenshot_to(&self, path: &std::path::Path, with_subtitles: bool) -> bool {
        let target = path.to_string_lossy().into_owned();
        self.mpv.command(&["screenshot-to-file", &target, if with_subtitles { "subtitles" } else { "video" }]) >= 0
    }

    /// Saves into `dir` without asking; returns the file name.
    pub fn screenshot_auto(&self, dir: &std::path::Path, ext: &str, with_subtitles: bool) -> Option<String> {
        self.source.as_ref()?;
        let name = self.screenshot_name(ext);
        let mut path = dir.join(&name);
        let mut n = 2;
        while path.exists() {
            path = dir.join(name.replacen(&format!(".{ext}"), &format!(" ({n}).{ext}"), 1));
            n += 1;
        }
        self.screenshot_to(&path, with_subtitles).then(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }

    pub fn fps(&self) -> Option<f64> {
        self.mpv.get_f64("container-fps").or_else(|| self.mpv.get_f64("estimated-vf-fps")).filter(|f| *f > 0.0)
    }

    /// Clip metadata for the Information panel.
    pub fn info(&self) -> Vec<(&'static str, String)> {
        let m = &self.mpv;
        [
            ("Title", "media-title"),
            ("Artist", "metadata/by-key/artist"),
            ("Album", "metadata/by-key/album"),
            ("Date", "metadata/by-key/date"),
            ("Genre", "metadata/by-key/genre"),
            ("Copyright", "metadata/by-key/copyright"),
            ("Comment", "metadata/by-key/comment"),
            ("Description", "metadata/by-key/description"),
            ("Encoder", "metadata/by-key/encoder"),
        ]
        .into_iter()
        .filter_map(|(label, prop)| m.get_str(prop).filter(|v| !v.trim().is_empty()).map(|v| (label, v)))
        .collect()
    }

    /// Playback statistics (MPC-HC's Statistics panel / renderer stats).
    pub fn stats(&self) -> Vec<(&'static str, String)> {
        let m = &self.mpv;
        let mut rows = Vec::new();
        let mut row = |label, value: Option<String>| {
            if let Some(v) = value {
                rows.push((label, v));
            }
        };
        row("Video", [m.get_str("video-codec"), m.get_str("video-params/pixelformat")].into_iter().flatten()
            .collect::<Vec<_>>().join(", ").into());
        row("Resolution", m.get_i64("video-params/w").zip(m.get_i64("video-params/h")).map(|(w, h)| format!("{w}×{h}")));
        row("Frame rate", m.get_f64("container-fps").map(|f| {
            let actual = m.get_f64("estimated-vf-fps").map(|a| format!(" (actual {a:.2})")).unwrap_or_default();
            format!("{f:.3}{actual}")
        }));
        row("Decoder", m.get_str("hwdec-current").map(|h| if h == "no" || h.is_empty() { "software".into() } else { format!("hardware ({h})") }));
        row("Dropped frames", Some(format!(
            "{} decoder, {} output",
            m.get_i64("decoder-frame-drop-count").unwrap_or(0),
            m.get_i64("frame-drop-count").unwrap_or(0)
        )));
        row("A/V sync", m.get_f64("avsync").map(|v| format!("{:+.3} s", v)));
        row("Video bitrate", m.get_f64("video-bitrate").map(|v| format!("{:.0} kbps", v / 1000.0)));
        row("Audio", [m.get_str("audio-codec-name"), m.get_str("audio-params/hr-channels"),
                      m.get_i64("audio-params/samplerate").map(|r| format!("{r} Hz"))].into_iter().flatten()
            .collect::<Vec<_>>().join(", ").into());
        row("Audio bitrate", m.get_f64("audio-bitrate").map(|v| format!("{:.0} kbps", v / 1000.0)));
        row("Buffer", m.get_f64("demuxer-cache-duration").map(|v| format!("{v:.1} s")));
        row("Speed", Some(format!("{}×", self.speed)));
        rows.retain(|(_, v)| !v.is_empty());
        rows
    }

    /// Human-readable media info for the Properties window.
    pub fn media_info(&self) -> String {
        let m = &self.mpv;
        let mut lines: Vec<String> = Vec::new();
        let mut row = |label: &str, value: Option<String>| {
            if let Some(v) = value.filter(|v| !v.is_empty()) {
                lines.push(format!("{label}: {v}"));
            }
        };
        row("File", self.source.clone());
        row("Title", m.get_str("media-title"));
        row("Container", m.get_str("file-format"));
        row("Size", m.get_i64("file-size").map(format_bytes));
        row("Duration", Some(crate::app::format_time(self.duration)));
        row("", Some(String::new()));
        row("Video codec", m.get_str("video-codec"));
        if let (Some(w), Some(h)) = (m.get_i64("video-params/w"), m.get_i64("video-params/h")) {
            row("Resolution", Some(format!("{w}×{h}")));
        }
        row("Display aspect", m.get_str("video-params/aspect"));
        row("Frame rate", m.get_f64("container-fps").map(|v| format!("{v:.3} fps")));
        row("Pixel format", m.get_str("video-params/pixelformat"));
        row("Color", Some([m.get_str("video-params/colormatrix"), m.get_str("video-params/primaries"),
                           m.get_str("video-params/gamma")].into_iter().flatten().collect::<Vec<_>>().join(" / ")));
        row("Hardware decoding", m.get_str("hwdec-current"));
        row("Video bitrate", m.get_f64("video-bitrate").map(|v| format!("{} kbps", (v / 1000.0) as i64)));
        row("Audio codec", m.get_str("audio-codec"));
        row("Sample rate", m.get_i64("audio-params/samplerate").map(|v| format!("{v} Hz")));
        row("Channels", m.get_str("audio-params/hr-channels"));
        row("Audio bitrate", m.get_f64("audio-bitrate").map(|v| format!("{} kbps", (v / 1000.0) as i64)));
        let mut text = lines.join("\n").replace("\n: \n", "\n\n");
        text.push_str("\n\n");
        for t in &self.tracks {
            text.push_str(&format!("#{} {}: {}{}\n", t.id, t.kind, t.label(), if t.selected { "  ✓" } else { "" }));
        }
        if !self.chapters.is_empty() {
            text.push_str(&format!("\nChapters: {}\n", self.chapters.len()));
        }
        text
    }
}

/// Boost percent → gain in dB (300 % ≈ +12 dB, mpv's default gain limit).
fn boost_db(percent: f64) -> f64 {
    20.0 * (1.0 + percent.clamp(0.0, 300.0) / 100.0).log10()
}

fn format_bytes(bytes: i64) -> String {
    let b = bytes as f64;
    if b >= 1e9 { format!("{:.2} GB", b / 1e9) } else if b >= 1e6 { format!("{:.1} MB", b / 1e6) } else { format!("{:.0} KB", b / 1e3) }
}
