//! Application state and command execution. Drawing lives in `ui.rs`, dialogs in `dialogs.rs`.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2, ViewportCommand};
use eframe::glow::{self, HasContext};

use crate::cli::CliOptions;
use crate::commands::{Cmd, Keymap};
use crate::epg;
use crate::media;
use crate::mpv::RenderContext;
use crate::player::{LoopMode, Notice, Player, State};
use crate::playlist::{self, Playlist};
use crate::settings::{Favorite, FavoriteChannel, OnTop, Settings, TitleStyle, ZoomOnOpen};
use crate::system::{self, AfterPlayback};
use crate::thumbnails;
use crate::visualizer::Visualization;

pub const SPEEDS: [f64; 14] = [0.25, 0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0, 6.0, 8.0];
pub const FPS_TARGETS: [(&str, f64); 4] =
    [("23.976 fps", 24000.0 / 1001.0), ("24 fps", 24.0), ("25 fps", 25.0), ("59.94 fps", 60000.0 / 1001.0)];
pub const ASPECTS: [(&str, &str); 7] = [
    ("Default (DAR)", "no"),
    ("4:3", "4:3"),
    ("5:4", "5:4"),
    ("16:9", "16:9"),
    ("2.35:1", "2.35:1"),
    ("1.85:1", "1.85:1"),
    ("Assume Square Pixels (SAR)", "sar"),
];

/// MPC-HC's "Video Frame" modes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameMode {
    Half,
    Normal,
    Double,
    Stretch,
    Inside,
    Zoom1,
    Zoom2,
    Outside,
}

impl FrameMode {
    pub const ALL: [(FrameMode, Cmd, &'static str); 8] = [
        (FrameMode::Half, Cmd::FrameHalf, "Half Size"),
        (FrameMode::Normal, Cmd::FrameNormal, "Normal Size"),
        (FrameMode::Double, Cmd::FrameDouble, "Double Size"),
        (FrameMode::Stretch, Cmd::FrameStretch, "Stretch to Window"),
        (FrameMode::Inside, Cmd::FrameInside, "Touch Window from Inside"),
        (FrameMode::Zoom1, Cmd::FrameZoom1, "Zoom 1"),
        (FrameMode::Zoom2, Cmd::FrameZoom2, "Zoom 2"),
        (FrameMode::Outside, Cmd::FrameOutside, "Touch Window from Outside"),
    ];

    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(m, _, _)| *m == self).map(|(_, _, l)| *l).unwrap_or("")
    }
}

pub fn format_time(seconds: f64) -> String {
    let t = if seconds.is_finite() { seconds.max(0.0) as i64 } else { 0 };
    format!("{:02}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
}

pub fn framebuffer_from_id(id: i32) -> Option<glow::Framebuffer> {
    NonZeroU32::new(id as u32).map(glow::NativeFramebuffer)
}

/// Offscreen target mpv renders into; egui then draws it as a texture.
pub(crate) struct Surface {
    pub texture: glow::Texture,
    pub fbo: glow::Framebuffer,
    pub size: (i32, i32),
    /// GPU effects of the Windows Media Player–style visualizations.
    pub feedback: crate::feedback::Slot,
}

pub(crate) struct GotoState {
    pub time: String,
    pub frame: String,
}

pub(crate) struct ThumbsDialog {
    pub rows: u32,
    pub columns: u32,
    pub width: u32,
}

#[derive(Default)]
pub(crate) struct Dialogs {
    pub goto: Option<GotoState>,
    pub url: Option<String>,
    pub properties: Option<String>,
    pub options: bool,
    pub colors: bool,
    pub favorites: bool,
    pub thumbnails: Option<ThumbsDialog>,
    pub trash: Option<String>,
    pub shortcuts: Option<String>,
    pub command_line: bool,
    pub about: bool,
}

pub(crate) struct VideoState {
    pub frame: FrameMode,
    pub aspect: usize,
    pub rotation: i64,
    pub zoom: f64,
    pub pan: (f64, f64),
    pub scale: (f64, f64),
    pub flip: bool,
    pub mirror: bool,
    pub deinterlace: bool,
    pub hwdec: bool,
    /// brightness, contrast, hue, saturation, gamma (−100…100)
    pub colors: [f64; 5],
}

pub(crate) const COLOR_NAMES: [(&str, &str); 5] =
    [("Brightness", "brightness"), ("Contrast", "contrast"), ("Hue", "hue"), ("Saturation", "saturation"), ("Gamma", "gamma")];

/// Where a channel's archive mode comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ArchiveOrigin {
    Playlist,
    Manual,
    Guessed,
}

/// A programme playing from the archive: channel (playlist index) and the programme's span.
#[derive(Clone, Debug)]
pub(crate) struct Archive {
    pub index: usize,
    pub start: i64,
    pub stop: i64,
    pub title: String,
    /// Seconds into the programme the stream starts at (when the archive cannot seek itself).
    pub offset: f64,
}

/// A playlist downloaded in the background (see `PlayerApp::open`).
struct PlaylistJob {
    entries: Vec<playlist::Entry>,
    epg: Vec<String>,
    /// The playlist addresses that were read (for Recent Files).
    lists: Vec<String>,
    errors: Vec<String>,
    append: bool,
}

pub struct PlayerApp {
    pub(crate) player: Player,
    pub(crate) render: Option<Arc<RenderContext>>,
    pub(crate) surface: Arc<Mutex<Surface>>,
    pub(crate) native_texture: glow::Texture,
    pub(crate) texture_id: Option<egui::TextureId>,
    pub(crate) settings: Settings,
    pub(crate) keymap: Keymap,
    pub(crate) playlist: Playlist,
    pub(crate) dialogs: Dialogs,
    pub(crate) video: VideoState,

    pub(crate) subs_visible: bool,
    pub(crate) sub_delay: f64,
    pub(crate) sub_scale: f64,
    pub(crate) sub_pos: f64,
    pub(crate) audio_delay: f64,
    pub(crate) audio_shift: bool,
    pub(crate) ab: (Option<f64>, Option<f64>),
    /// "After Playback" chosen from the menu or command line for this session.
    pub(crate) after_once: Option<AfterPlayback>,

    pub(crate) fullscreen: bool,
    /// When full screen was last switched: clicks on the picture are ignored for a moment, since
    /// the window transition delivers a stray click that would pause or leave full screen again.
    pub(crate) fullscreen_switched: Option<Instant>,
    pub(crate) osd: Option<(String, Instant)>,
    pub(crate) status_override: Option<String>,
    pub(crate) seek_drag: Option<f64>,
    pub(crate) scroll_playlist: bool,
    pub(crate) playlist_selection: Option<usize>,
    /// Playlist search text and IPTV group shown.
    pub(crate) playlist_filter: String,
    pub(crate) playlist_group: Option<String>,
    /// Rows the playlist panel shows, for (revision, search, group).
    pub(crate) playlist_view: ((u64, String, Option<String>, bool, u64), Vec<usize>),
    /// Channel the guide panel showed last (a new one starts at today, scrolled to "now").
    pub(crate) guide_channel: Option<usize>,
    /// Window size minus video size: what menus and panels take.
    pub(crate) chrome: Vec2,
    pub(crate) controls_height: f32,
    /// Full screen: where the sliding playlist (and guide) was shown last frame, while shown.
    pub(crate) fs_side: Option<egui::Rect>,
    pub(crate) stats_cache: (Option<Instant>, Vec<(&'static str, String)>),
    pub(crate) info_cache: (Option<Instant>, Vec<(&'static str, String)>),
    pub(crate) window_rect: Option<egui::Rect>,

    title: String,
    window_on_top: bool,
    decorations: bool,
    sized_for_current: bool,
    last_resume_save: Instant,
    failures: usize,
    thumbs: Option<thumbnails::Progress>,
    copy_job: Option<mpsc::Receiver<Result<String, String>>>,
    playlist_job: Option<mpsc::Receiver<PlaylistJob>>,
    guide_job: Option<mpsc::Receiver<Result<epg::Guide, String>>>,
    /// Program guide of the IPTV playlist.
    pub(crate) guide: Option<epg::Guide>,
    pub(crate) guide_loading: bool,
    pub(crate) guide_error: Option<String>,
    /// Day shown in the guide panel (0 = today) and whether it should scroll to the programme on air.
    pub(crate) guide_day: i64,
    pub(crate) guide_scroll: bool,
    /// A past programme playing from the provider's archive instead of the live channel.
    pub(crate) archive: Option<Archive>,
    /// Playlist filter: favorite channels only.
    pub(crate) playlist_favorites: bool,
    pub(crate) favorites_revision: u64,
    start_paused: bool,
    /// `--start` from the command line, for the first file.
    start_at: Option<f64>,
    pending_fullscreen: bool,
    pending_minimize: bool,
    /// A music visualization is replacing the (missing) video.
    pub(crate) visualizing: bool,
    /// Video area in physical pixels (the visualization is built for its shape); `None` until
    /// the first frame has laid it out.
    pub(crate) vis_area: Option<(f32, f32)>,
    /// A visualization waits for that first layout, so it is not built twice.
    pub(crate) vis_deferred: bool,
    /// Size the current visualization graph was built for.
    pub(crate) vis_size: Option<(u32, u32)>,
    /// A rebuild for a new window size, due once the size stops changing.
    pub(crate) vis_pending: Option<((u32, u32), Instant)>,
}

impl PlayerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: CliOptions) -> Result<Self, String> {
        let gl = cc.gl.clone().ok_or("OpenGL context is not available")?;
        let loader = cc.get_proc_address.clone().ok_or("OpenGL loader is not available")?;

        let settings = Settings::load();
        let mut player = Player::new(&settings)?;
        let ctx = cc.egui_ctx.clone();
        player.mpv.set_wakeup_callback(move || ctx.request_repaint());
        let render = RenderContext::new(&player.mpv, loader)?;
        let ctx = cc.egui_ctx.clone();
        render.set_update_callback(move || ctx.request_repaint());

        let surface = unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (param, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
            }
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 16, 16, 0, glow::RGBA, glow::UNSIGNED_BYTE,
                            glow::PixelUnpackData::Slice(None));
            gl.bind_texture(glow::TEXTURE_2D, None);
            let fbo = gl.create_framebuffer()?;
            let previous = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer_from_id(previous));
            Surface { texture, fbo, size: (16, 16), feedback: Default::default() }
        };

        player.set_volume(settings.volume.unwrap_or(0.8));
        let native_texture = surface.texture;
        let hwdec = settings.hwdec;

        let mut app = Self {
            player,
            render: Some(Arc::new(render)),
            surface: Arc::new(Mutex::new(surface)),
            native_texture,
            texture_id: None,
            settings,
            keymap: Keymap::new(),
            playlist: Playlist::default(),
            dialogs: Dialogs::default(),
            video: VideoState {
                frame: FrameMode::Inside,
                aspect: 0,
                rotation: 0,
                zoom: 0.0,
                pan: (0.0, 0.0),
                scale: (1.0, 1.0),
                flip: false,
                mirror: false,
                deinterlace: false,
                hwdec,
                colors: [0.0; 5],
            },
            subs_visible: true,
            sub_delay: 0.0,
            sub_scale: 1.0,
            sub_pos: 100.0,
            audio_delay: 0.0,
            audio_shift: true,
            ab: (None, None),
            after_once: cli.after,
            fullscreen: false,
            fullscreen_switched: None,
            osd: None,
            status_override: None,
            seek_drag: None,
            scroll_playlist: false,
            playlist_selection: None,
            playlist_filter: String::new(),
            playlist_group: None,
            playlist_view: ((u64::MAX, String::new(), None, false, 0), Vec::new()),
            guide_channel: None,
            chrome: Vec2::new(0.0, 90.0),
            controls_height: 70.0,
            fs_side: None,
            stats_cache: (None, Vec::new()),
            info_cache: (None, Vec::new()),
            window_rect: None,
            title: String::new(),
            window_on_top: false,
            decorations: true,
            sized_for_current: false,
            last_resume_save: Instant::now(),
            failures: 0,
            thumbs: None,
            copy_job: None,
            playlist_job: None,
            guide_job: None,
            guide: None,
            guide_loading: false,
            guide_error: None,
            guide_day: 0,
            guide_scroll: true,
            archive: None,
            playlist_favorites: false,
            favorites_revision: 0,
            start_paused: cli.paused,
            start_at: cli.start,
            pending_fullscreen: cli.fullscreen,
            pending_minimize: cli.minimized,
            visualizing: false,
            vis_area: None,
            vis_deferred: false,
            vis_size: None,
            vis_pending: None,
        };
        app.apply_sub_style();
        if app.settings.normalize {
            app.apply_audio_filters();
        }
        match cli.preset {
            Some(1) => app.execute(&cc.egui_ctx, Cmd::PresetMinimal),
            Some(2) => app.execute(&cc.egui_ctx, Cmd::PresetCompact),
            Some(3) => app.execute(&cc.egui_ctx, Cmd::PresetNormal),
            _ => {}
        }
        if !cli.sources.is_empty() {
            app.open(cli.sources, false);
            if cli.randomize {
                app.playlist.randomize();
                if app.playlist.current != Some(0) {
                    app.play_index(0);
                }
            }
            for sub in &cli.subtitles {
                app.player.add_subtitle(sub);
            }
            for dub in &cli.audio {
                app.player.add_audio(dub);
            }
        }
        Ok(app)
    }

    // ------------------------------------------------------------------ helpers

    pub(crate) fn has_media(&self) -> bool {
        self.player.state() != State::Idle
    }

    /// Path of the current item when it is a local file.
    pub(crate) fn local_file(&self) -> Option<String> {
        self.player.source.clone().filter(|s| !media::is_url(s) && Path::new(s).is_file())
    }

    pub(crate) fn show_osd(&mut self, text: impl Into<String>) {
        if self.settings.osd {
            self.osd = Some((text.into(), Instant::now()));
        }
    }

    fn force_osd(&mut self, text: impl Into<String>) {
        self.osd = Some((text.into(), Instant::now()));
    }

    /// Whether a menu entry for `cmd` can be used right now.
    pub(crate) fn enabled(&self, cmd: Cmd) -> bool {
        use Cmd::*;
        let media = self.has_media();
        let video = self.player.has_video();
        let local = self.player.source.as_deref().is_some_and(|s| !media::is_url(s));
        match cmd {
            Reopen | CloseFile | Properties | Stop | FrameStep | FrameBack | SeekFwdSmall | SeekBackSmall
            | SeekFwdMed | SeekBackMed | SeekFwdLarge | SeekBackLarge | SeekKeyFwd | SeekKeyBack | SeekStart | GoTo
            | RateInc | RateDec | RateReset | AudioDelayInc | AudioDelayDec | AbMarkA | AbMarkB | AbReset | AbCycle
            | LoadSubtitles | LoadAudio | AudioNext | AudioPrev | SubNext | SubPrev | SubOnOff | SubPrevLine
            | SubNextLine | SubDelayInc | SubDelayDec | AddFavorite | OsdTime | OsdFileName => media,
            SaveImage | SaveImageAuto | SaveImageSubs => video,
            SaveThumbnails => video && self.player.has_real_video(),
            SaveCopy | OpenLocation | MoveToTrash => local,
            Zoom25 | Zoom50 | Zoom100 | Zoom200 | ZoomAutoFit | ZoomAutoFitLarger => video && !self.fullscreen,
            Next | Previous | NextFile | PreviousFile => !self.playlist.is_empty(),
            _ => true,
        }
    }

    // ------------------------------------------------------------------ opening

    pub fn open(&mut self, sources: Vec<String>, append: bool) {
        // Playlists on the web (IPTV) are downloaded in the background first.
        if sources.iter().any(|s| media::is_remote_playlist(s)) {
            let (tx, rx) = mpsc::channel();
            let urls = sources.clone();
            std::thread::spawn(move || {
                let mut entries = Vec::new();
                let mut errors = Vec::new();
                let mut lists = Vec::new();
                let mut epg = Vec::new();
                for s in urls {
                    if !media::is_remote_playlist(&s) {
                        entries.push(playlist::Entry::plain(s));
                        continue;
                    }
                    match playlist::fetch(&s) {
                        Ok(Some(list)) => {
                            entries.extend(list.entries);
                            epg.extend(list.epg);
                            lists.push(s);
                        }
                        // An HLS stream: mpv plays the address itself.
                        Ok(None) => entries.push(playlist::Entry::plain(s)),
                        // A .m3u8 address mpv may still open (it can send other headers).
                        Err(_) if s.to_ascii_lowercase().split('?').next().is_some_and(|p| p.ends_with(".m3u8")) => {
                            entries.push(playlist::Entry::plain(s))
                        }
                        Err(e) => errors.push(format!("{}: {e}", media::display_name(&s))),
                    }
                }
                let _ = tx.send(PlaylistJob { entries, epg, lists, errors, append });
            });
            self.playlist_job = Some(rx);
            self.force_osd("Loading playlist…");
            return;
        }
        // Playlist files expand into their entries.
        let mut entries = Vec::new();
        let mut epg = Vec::new();
        let mut lists = Vec::new();
        for s in sources {
            if media::is_playlist_file(&s) {
                match playlist::load(Path::new(&s)) {
                    Ok(Some(list)) => {
                        entries.extend(list.entries);
                        epg.extend(list.epg);
                        lists.push(s.clone());
                    }
                    Ok(None) => entries.push(playlist::Entry::plain(s)),
                    Err(e) => self.status_override = Some(format!("Cannot read playlist: {e}")),
                }
            } else {
                entries.push(playlist::Entry::plain(s));
            }
        }
        self.open_entries(entries, epg, append);
        // Recent Files reopens the playlist (its channels themselves are not listed there).
        if !lists.is_empty() {
            for list in lists {
                self.settings.add_recent(&list);
            }
            self.settings.save();
        }
    }

    fn open_entries(&mut self, entries: Vec<playlist::Entry>, epg: Vec<String>, append: bool) {
        let mut meta = Vec::new();
        let mut sources = Vec::with_capacity(entries.len());
        for entry in entries {
            if entry.meta != playlist::Meta::default() {
                meta.push((entry.source.clone(), entry.meta));
            }
            sources.push(entry.source);
        }
        let expanded = media::expand(&sources);
        let (subs, files): (Vec<String>, Vec<String>) = expanded.into_iter().partition(|s| media::is_subtitle(s));
        if files.is_empty() {
            if self.has_media() {
                for sub in &subs {
                    self.player.add_subtitle(sub);
                }
                if let Some(last) = subs.last() {
                    self.show_osd(format!("Subtitles: {}", media::display_name(last)));
                }
            }
            return;
        }
        if append && !self.playlist.is_empty() {
            let first = self.playlist.len();
            self.show_osd(format!("Added {} to playlist", files.len()));
            self.playlist.append(files);
            self.playlist.add_meta(meta);
            self.add_epg(epg);
            if !self.has_media() {
                self.play_index(first);
            }
            return;
        }
        // A single local file brings its folder along (MPC's "auto-load similar files").
        let single = sources.len() == 1 && files.len() == 1 && Path::new(&files[0]).is_file();
        if single && self.settings.auto_add_folder {
            let opened = files[0].clone();
            self.playlist.set(media::siblings(&opened));
            let index = self.playlist.items.iter().position(|f| *f == opened).unwrap_or(0);
            self.play_index(index);
        } else {
            self.playlist.set(files);
            self.playlist.add_meta(meta);
            self.guide = None;
            self.add_epg(epg);
            self.play_index(0);
        }
        for sub in &subs {
            self.player.add_subtitle(sub);
        }
    }

    pub(crate) fn play_index(&mut self, index: usize) {
        let Some(source) = self.playlist.items.get(index).cloned() else { return };
        self.play_source(index, &source, None);
    }

    fn play_source(&mut self, index: usize, source: &str, start: Option<f64>) {
        self.save_resume();
        self.archive = None;
        self.guide_day = 0;
        self.guide_scroll = true;
        self.playlist.current = Some(index);
        self.scroll_playlist = true;
        self.sized_for_current = false;
        self.visualizing = false;
        self.status_override = None;
        self.ab = (None, None);
        let resume = if self.settings.remember_position { self.settings.resume.get(source).copied() } else { None };
        let start = start.or(self.start_at.take()).or(resume);
        let meta = self.playlist.meta_of(source).cloned().unwrap_or_default();
        self.player.open(source, start.unwrap_or(0.0), meta.user_agent.as_deref(), meta.referrer.as_deref());
        if self.start_paused {
            self.start_paused = false;
            self.player.pause();
        }
        if let Some(t) = resume {
            self.show_osd(format!("Resumed at {}", format_time(t)));
        } else if let Some(now) = self.programme_now(index) {
            self.show_osd(format!("{} — {}", self.playlist.title(source), now.title));
        }
        // An IPTV channel is reopened through its playlist (which Recent Files keeps instead).
        if !(media::is_url(source) && self.playlist.meta_of(source).is_some_and(|m| m.title.is_some())) {
            self.settings.add_recent(source);
        }
        self.settings.save();
    }

    // ------------------------------------------------------------------ IPTV: guide, archive, favorites

    fn add_epg(&mut self, urls: Vec<String>) {
        let before = self.playlist.epg_urls.len();
        for url in urls {
            if !self.playlist.epg_urls.contains(&url) {
                self.playlist.epg_urls.push(url);
            }
        }
        if self.playlist.epg_urls.len() > before || self.guide.is_none() {
            self.load_guide();
        }
    }

    /// Guide addresses: the playlist's and the one set in the guide panel.
    fn guide_urls(&self) -> Vec<String> {
        let mut urls = self.playlist.epg_urls.clone();
        for url in self.settings.epg_url.split(',').map(str::trim).filter(|u| !u.is_empty()) {
            if !urls.iter().any(|u| u == url) {
                urls.push(url.to_owned());
            }
        }
        urls
    }

    /// (Re)loads the program guide for the channels in the playlist, in the background.
    pub(crate) fn load_guide(&mut self) {
        let urls = self.guide_urls();
        let mut wanted = epg::Wanted::default();
        for meta in self.playlist.meta.values() {
            wanted.add(meta);
        }
        if urls.is_empty() || wanted.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(epg::load(&urls, &wanted));
        });
        self.guide_job = Some(rx);
        self.guide_loading = true;
        self.guide_error = None;
    }

    pub(crate) fn programmes(&self, index: usize) -> Option<&[epg::Programme]> {
        let meta = self.playlist.meta_of(self.playlist.items.get(index)?)?;
        self.guide.as_ref()?.find(meta)
    }

    pub(crate) fn programme_now(&self, index: usize) -> Option<&epg::Programme> {
        epg::Guide::now(self.programmes(index)?, epg::now())
    }

    /// A channel's m3u data with the archive mode in effect: chosen by hand for its server, from
    /// the playlist, or guessed from the address.
    pub(crate) fn channel_meta(&self, source: &str) -> (playlist::Meta, Option<ArchiveOrigin>) {
        let mut meta = self.playlist.meta_of(source).cloned().unwrap_or_default();
        if let Some(chosen) = epg::host(source).and_then(|h| self.settings.archive_modes.get(&h)) {
            if chosen.mode == "off" {
                meta.catchup = None;
                return (meta, None);
            }
            meta.catchup = Some(chosen.mode.clone());
            meta.catchup_days = Some(chosen.days.max(1));
            return (meta, Some(ArchiveOrigin::Manual));
        }
        if meta.catchup.is_some() {
            return (meta, Some(ArchiveOrigin::Playlist));
        }
        if let Some(mode) = epg::guess_catchup(source) {
            meta.catchup = Some(mode.into());
            meta.catchup_days = meta.catchup_days.or(Some(7));
            return (meta, Some(ArchiveOrigin::Guessed));
        }
        (meta, None)
    }

    /// Plays `[start, stop)` of channel `index` from the provider's archive, `offset` seconds in.
    pub(crate) fn play_archive(&mut self, index: usize, start: i64, stop: i64, title: &str, offset: f64) {
        let Some(source) = self.playlist.items.get(index).cloned() else { return };
        let (meta, _) = self.channel_meta(&source);
        let now = epg::now();
        let from = start + offset as i64;
        // A programme still on air is recorded up to now.
        let end = stop.min(now).max(from + 60);
        let Some(url) = epg::archive_url(&source, &meta, from, end, now) else {
            self.force_osd("This channel has no archive");
            return;
        };
        self.save_resume();
        self.playlist.current = Some(index);
        self.sized_for_current = false;
        self.visualizing = false;
        self.status_override = None;
        self.ab = (None, None);
        self.player.open(&url, 0.0, meta.user_agent.as_deref(), meta.referrer.as_deref());
        self.archive = Some(Archive { index, start, stop, title: title.to_owned(), offset: offset.floor() });
        if offset < 1.0 {
            self.force_osd(format!("Archive: {} {}", epg::clock(start), title));
        }
    }

    /// After an archived programme: the next one, or the live channel once the archive catches up.
    fn archive_continue(&mut self) {
        let Some(archive) = self.archive.clone() else { return };
        let now = epg::now();
        let next = self
            .programmes(archive.index)
            .and_then(|list| list.iter().find(|p| p.start >= archive.stop).cloned());
        match next {
            Some(p) if p.stop < now => self.play_archive(archive.index, p.start, p.stop, &p.title, 0.0),
            _ => self.play_index(archive.index),
        }
    }

    /// A live channel with an archive: (channel, programme start, stop, title) the seek bar spans,
    /// so it can rewind into the archive. Without a guide, the current hour.
    fn live_span(&self) -> Option<(usize, i64, i64, String)> {
        if self.archive.is_some() || !self.has_media() {
            return None;
        }
        let index = self.playlist.current?;
        let source = self.playlist.items.get(index)?;
        if !media::is_url(source) || self.player.source.as_deref() != Some(source.as_str()) {
            return None;
        }
        let (meta, origin) = self.channel_meta(source);
        origin?;
        if epg::archive_days(&meta) == 0 {
            return None;
        }
        let now = epg::now();
        Some(match self.programme_now(index) {
            Some(p) => (index, p.start, p.stop, p.title.clone()),
            None => {
                let start = now - now.rem_euclid(3600);
                (index, start, start + 3600, String::new())
            }
        })
    }

    /// The seek bar follows the programme for an archive or a live channel with an archive.
    fn programme_timeline(&self) -> bool {
        self.archive.is_some() || self.live_span().is_some()
    }

    /// (position, duration) for the seek bar and the status bar.
    pub(crate) fn timeline(&self) -> (f64, f64) {
        if let Some(a) = &self.archive {
            return (a.offset + self.player.position, (a.stop - a.start) as f64);
        }
        if let Some((_, start, stop, _)) = self.live_span() {
            return ((epg::now() - start) as f64, (stop - start) as f64);
        }
        (self.player.position, self.player.duration)
    }

    /// Seek bar seek; `precise` once the drag ends. In a programme: inside a seekable archive
    /// stream mpv seeks, otherwise the archive is reopened at that minute; reaching "now" goes live.
    pub(crate) fn seek_timeline(&mut self, t: f64, precise: bool) {
        let now = epg::now();
        if let Some(a) = self.archive.clone() {
            let t = t.max(0.0);
            if a.start + t as i64 >= now - 15 {
                if precise {
                    self.play_index(a.index);
                }
            } else if self.player.duration > 0.0 && t >= a.offset {
                self.player.seek_to(t - a.offset, precise);
            } else if precise {
                self.play_archive(a.index, a.start, a.stop, &a.title, t);
            }
            return;
        }
        if let Some((index, start, stop, title)) = self.live_span() {
            if precise && start + (t.max(0.0) as i64) < now - 15 {
                self.play_archive(index, start, stop, &title, t.max(0.0));
            }
            return;
        }
        self.player.seek_to(t, precise);
    }

    /// An IPTV channel list (groups, a guide or archive): the guide panel and favorites apply.
    pub(crate) fn is_iptv(&self) -> bool {
        !self.playlist.groups.is_empty()
            || !self.playlist.epg_urls.is_empty()
            || self.guide.is_some()
            || self.playlist.current_item().is_some_and(|s| {
                media::is_url(s) && self.playlist.meta_of(s).is_some_and(|m| m.title.is_some())
            })
    }

    /// The name of what is playing: the channel (and archived programme) or the file.
    pub(crate) fn source_title(&self) -> Option<String> {
        if let Some(a) = &self.archive {
            let channel = self.playlist.items.get(a.index).map(|s| self.playlist.title(s)).unwrap_or_default();
            return Some(format!("{channel} — {} {}", epg::clock(a.start), a.title));
        }
        self.player.source.as_deref().map(|s| self.playlist.title(s))
    }

    /// How a channel is recognized in another playlist: its `tvg-id`, else its name.
    pub(crate) fn channel_key(&self, source: &str) -> String {
        match self.playlist.meta_of(source) {
            Some(m) if m.tvg_id.is_some() => format!("id:{}", m.tvg_id.as_deref().unwrap_or("").to_lowercase()),
            Some(m) if m.title.is_some() => format!("name:{}", epg::normalize(m.title.as_deref().unwrap_or(""))),
            _ => source.to_owned(),
        }
    }

    pub(crate) fn is_favorite_channel(&self, source: &str) -> bool {
        let key = self.channel_key(source);
        self.settings.favorite_channels.iter().any(|f| f.key == key)
    }

    pub(crate) fn toggle_favorite_channel(&mut self, source: &str) {
        let key = self.channel_key(source);
        let title = self.playlist.title(source);
        if let Some(pos) = self.settings.favorite_channels.iter().position(|f| f.key == key) {
            self.settings.favorite_channels.remove(pos);
            self.show_osd(format!("Removed from favorite channels: {title}"));
        } else {
            self.settings.favorite_channels.push(FavoriteChannel { key, title: title.clone(), source: source.to_owned() });
            self.show_osd(format!("Added to favorite channels: {title}"));
        }
        self.favorites_revision += 1;
        self.settings.save();
    }

    /// Plays a favorite channel: from the open playlist (with its name, headers and guide) when it
    /// is there, otherwise by its saved address.
    pub(crate) fn open_favorite_channel(&mut self, favorite: &FavoriteChannel) {
        let index = (0..self.playlist.len()).find(|&i| self.channel_key(&self.playlist.items[i]) == favorite.key);
        match index {
            Some(i) => self.play_index(i),
            None => {
                self.playlist.set(vec![favorite.source.clone()]);
                self.playlist.add_meta([(
                    favorite.source.clone(),
                    playlist::Meta { title: Some(favorite.title.clone()), ..Default::default() },
                )]);
                self.play_index(0);
            }
        }
    }

    pub(crate) fn close_media(&mut self) {
        self.save_resume();
        self.archive = None;
        self.player.close();
        self.playlist.current = None;
        self.status_override = None;
        self.ab = (None, None);
    }

    fn save_resume(&mut self) {
        let Some(source) = self.player.source.clone() else { return };
        if self.archive.is_some() {
            return;
        }
        if !self.player.ready || !self.settings.remember_position {
            return;
        }
        let (t, d) = (self.player.position, self.player.duration);
        if d > 120.0 && t > 15.0 && t < d - 20.0 {
            self.settings.resume.insert(source, t);
        } else {
            self.settings.resume.remove(&source);
        }
        self.settings.save();
    }

    fn start_dir(&self) -> Option<PathBuf> {
        self.local_file().and_then(|s| Path::new(&s).parent().map(Path::to_path_buf))
    }

    pub(crate) fn open_files_dialog(&mut self, append: bool) {
        let mut dialog = media::media_filters(rfd::FileDialog::new().set_title("Open File"));
        if let Some(dir) = self.start_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(files) = dialog.pick_files() {
            let sources = files.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let append = append && !self.playlist.is_empty();
            self.open(sources, append);
        }
    }

    pub(crate) fn open_folder_dialog(&mut self, append: bool) {
        if let Some(folder) = rfd::FileDialog::new().set_title("Open Folder").pick_folder() {
            let append = append && !self.playlist.is_empty();
            self.open(vec![folder.to_string_lossy().into_owned()], append);
        }
    }

    fn open_disc_dialog(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title("Open DVD/BD Folder").pick_folder() else { return };
        match media::find_disc(&folder) {
            Some(media::Disc::BluRay(root)) => {
                self.player.mpv.set_str("bluray-device", &root);
                self.playlist.set(vec!["bluray://".into()]);
                self.play_index(0);
            }
            Some(media::Disc::Dvd(vobs)) => {
                self.playlist.set(vobs);
                self.play_index(0);
            }
            None => {
                self.status_override = Some("No DVD-Video or Blu-ray structure in that folder".into());
                self.force_osd("Not a DVD/BD folder");
            }
        }
    }

    pub(crate) fn open_playlist_dialog(&mut self) {
        if let Some(file) = media::playlist_filters(rfd::FileDialog::new().set_title("Open Playlist")).pick_file() {
            self.open(vec![file.to_string_lossy().into_owned()], false);
        }
    }

    pub(crate) fn save_playlist_dialog(&mut self) {
        if self.playlist.is_empty() {
            return;
        }
        let dialog = rfd::FileDialog::new()
            .set_title("Save Playlist")
            .set_file_name("playlist.m3u8")
            .add_filter("M3U8 playlist", &["m3u8"])
            .add_filter("PLS playlist", &["pls"])
            .add_filter("MPC-HC playlist", &["mpcpl"]);
        if let Some(path) = dialog.save_file() {
            match playlist::save(&path, &self.playlist.items, &self.playlist.meta, &self.playlist.epg_urls) {
                Ok(()) => self.show_osd(format!("Saved: {}", media::display_name(&path.to_string_lossy()))),
                Err(e) => self.status_override = Some(format!("Cannot save playlist: {e}")),
            }
        }
    }

    pub(crate) fn pick_subtitle(&mut self) {
        let mut dialog = media::subtitle_filters(rfd::FileDialog::new().set_title("Load Subtitles"));
        if let Some(dir) = self.start_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.player.add_subtitle(&path.to_string_lossy());
            self.subs_visible = true;
            self.player.mpv.set_flag("sub-visibility", true);
        }
    }

    pub(crate) fn pick_audio(&mut self) {
        let mut dialog = media::audio_filters(rfd::FileDialog::new().set_title("Load Audio Track"));
        if let Some(dir) = self.start_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.player.add_audio(&path.to_string_lossy());
        }
    }

    // ------------------------------------------------------------------ file operations

    fn save_image_dialog(&mut self) {
        if !self.player.has_video() {
            return;
        }
        let ext = if self.settings.screenshot_format == "jpg" { "jpg" } else { "png" };
        let dialog = rfd::FileDialog::new()
            .set_title("Save Image")
            .set_directory(self.settings.screenshot_dir())
            .set_file_name(self.player.screenshot_name(ext))
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("WebP", &["webp"]);
        if let Some(path) = dialog.save_file() {
            if self.player.screenshot_to(&path, false) {
                self.show_osd(format!("Saved: {}", media::display_name(&path.to_string_lossy())));
            } else {
                self.force_osd("Saving the image failed");
            }
        }
    }

    fn save_image_auto(&mut self, with_subtitles: bool) {
        if !self.player.has_video() {
            return;
        }
        let ext = self.settings.screenshot_format.clone();
        match self.player.screenshot_auto(&self.settings.screenshot_dir(), &ext, with_subtitles) {
            Some(name) => self.show_osd(format!("Saved: {name}")),
            None => self.force_osd("Saving the image failed"),
        }
    }

    pub(crate) fn start_thumbnails(&mut self, ctx: &egui::Context, rows: u32, columns: u32, width: u32) {
        let Some(source) = self.player.source.clone() else { return };
        let stem = Path::new(&media::display_name(&source))
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "thumbnails".into());
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Thumbnails")
            .set_file_name(format!("{stem}_thumbs.jpg"))
            .add_filter("JPEG", &["jpg"])
            .add_filter("PNG", &["png"]);
        if let Some(dir) = self.start_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(output) = dialog.save_file() else { return };
        let m = &self.player.mpv;
        let mut header = vec![media::display_name(&source)];
        let mut details = Vec::new();
        if let Some(size) = m.get_i64("file-size") {
            details.push(format!("{:.1} MB", size as f64 / 1e6));
        }
        if let (Some(w), Some(h)) = (m.get_i64("video-params/w"), m.get_i64("video-params/h")) {
            details.push(format!("{w}×{h}"));
        }
        details.push(format!("Duration: {}", format_time(self.player.duration)));
        if let Some(codec) = m.get_str("video-codec") {
            details.push(codec);
        }
        header.push(details.join("   ·   "));
        let job = thumbnails::Job {
            source,
            output,
            rows: rows.clamp(1, 20),
            columns: columns.clamp(1, 20),
            width: width.clamp(256, 8192),
            duration: self.player.duration,
            header,
        };
        let ctx = ctx.clone();
        self.thumbs = Some(thumbnails::start(job, move || ctx.request_repaint()));
    }

    fn save_copy(&mut self) {
        let Some(source) = self.local_file() else { return };
        let name = media::display_name(&source);
        let Some(target) = rfd::FileDialog::new().set_title("Save a Copy").set_file_name(&name).save_file() else { return };
        if Path::new(&source) == target {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = std::fs::copy(&source, &target)
                .map(|_| media::display_name(&target.to_string_lossy()))
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        self.copy_job = Some(rx);
        self.force_osd(format!("Copying {name}…"));
    }

    pub(crate) fn trash_confirmed(&mut self, path: String) {
        let index = self.playlist.items.iter().position(|s| *s == path);
        let was_current = self.player.source.as_deref() == Some(path.as_str());
        let next = if was_current { self.playlist.next_index(false) } else { None };
        if was_current {
            self.close_media();
        }
        match system::move_to_trash(&path) {
            Ok(()) => {
                self.settings.resume.remove(&path);
                self.settings.recent.retain(|s| *s != path);
                self.settings.save();
                if let Some(i) = index {
                    self.playlist.remove(i);
                }
                self.force_osd(format!("Moved to Trash: {}", media::display_name(&path)));
                if let Some(n) = next {
                    let n = if index.is_some_and(|i| n > i) { n - 1 } else { n };
                    self.play_index(n);
                }
            }
            Err(e) => self.status_override = Some(format!("Cannot move to Trash: {e}")),
        }
    }

    // ------------------------------------------------------------------ transport

    fn toggle_play(&mut self) {
        if !self.has_media() {
            if self.playlist.is_empty() {
                self.open_files_dialog(false);
            } else {
                self.play_index(self.playlist.current.unwrap_or(0));
            }
        } else {
            self.player.toggle_pause();
        }
    }

    fn jump(&mut self, delta: f64) {
        if !self.has_media() {
            return;
        }
        if self.programme_timeline() {
            let (position, _) = self.timeline();
            self.seek_timeline((position + delta).max(0.0), true);
            return;
        }
        self.player.seek_by(delta);
        let text = format!("{} / {}", format_time(self.player.position), format_time(self.player.duration));
        self.show_osd(text);
    }

    fn jump_keyframe(&mut self, forward: bool) {
        if !self.has_media() {
            return;
        }
        self.player.mpv.command_async(&["seek", if forward { "0.05" } else { "-0.05" }, "relative+keyframes"]);
    }

    pub(crate) fn set_speed(&mut self, speed: f64) {
        if !self.has_media() {
            return;
        }
        let speed = speed.clamp(0.1, 16.0);
        self.player.set_speed(speed);
        self.show_osd(format!("Speed: {}×", (speed * 1000.0).round() / 1000.0));
    }

    fn change_speed(&mut self, direction: i32) {
        let current = self.player.speed;
        let next = match direction {
            d if d > 0 => SPEEDS.iter().copied().find(|s| *s > current + 1e-3).unwrap_or(SPEEDS[SPEEDS.len() - 1]),
            d if d < 0 => SPEEDS.iter().rev().copied().find(|s| *s < current - 1e-3).unwrap_or(SPEEDS[0]),
            _ => 1.0,
        };
        self.set_speed(next);
    }

    pub(crate) fn set_speed_for_fps(&mut self, target: f64) {
        match self.player.fps() {
            Some(fps) => self.set_speed(target / fps),
            None => self.force_osd("Frame rate unknown"),
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f64, osd: bool) {
        self.player.set_volume(volume);
        if self.player.muted && volume > 0.0 {
            self.player.set_muted(false);
        }
        self.settings.volume = Some(self.player.volume);
        if osd {
            self.show_osd(format!("Volume: {}%", (self.player.volume * 100.0).round()));
        }
    }

    pub(crate) fn toggle_mute(&mut self) {
        let muted = !self.player.muted;
        self.player.set_muted(muted);
        self.show_osd(if muted { "Mute".to_string() } else { format!("Volume: {}%", (self.player.volume * 100.0).round()) });
    }

    pub(crate) fn set_boost(&mut self, percent: f64) {
        self.player.set_boost(percent);
        self.settings.volume_boost = self.player.boost;
        self.settings.save();
        self.show_osd(format!("Volume boost: {}%", self.player.boost.round()));
    }

    pub(crate) fn apply_audio_filters(&mut self) {
        self.player.mpv.set_str("af", if self.settings.normalize { "lavfi=[dynaudnorm=f=250:g=31]" } else { "" });
    }

    fn set_ab(&mut self, a: Option<f64>, b: Option<f64>) {
        self.ab = (a, b);
        let fmt = |v: Option<f64>| v.map(|t| format!("{t:.3}")).unwrap_or_else(|| "no".into());
        self.player.mpv.set_str("ab-loop-a", &fmt(a));
        self.player.mpv.set_str("ab-loop-b", &fmt(b));
        self.show_osd(match (a, b) {
            (None, None) => "A-B repeat: Off".to_string(),
            (Some(a), None) => format!("A-B repeat: A = {}", format_time(a)),
            (None, Some(b)) => format!("A-B repeat: B = {}", format_time(b)),
            (Some(a), Some(b)) => format!("A-B repeat: {} – {}", format_time(a), format_time(b)),
        });
    }

    fn shift_audio(&mut self, delta: f64) {
        self.audio_delay = ((self.audio_delay + delta) * 1000.0).round() / 1000.0;
        self.audio_shift = true;
        self.player.mpv.set_f64("audio-delay", self.audio_delay);
        self.show_osd(format!("Audio delay: {} ms", (self.audio_delay * 1000.0).round()));
    }

    fn shift_subs(&mut self, delta: f64) {
        self.sub_delay = ((self.sub_delay + delta) * 1000.0).round() / 1000.0;
        self.player.mpv.set_f64("sub-delay", self.sub_delay);
        self.show_osd(format!("Subtitle delay: {} ms", (self.sub_delay * 1000.0).round()));
    }

    fn scale_subs(&mut self, delta: f64) {
        self.sub_scale = (((self.sub_scale + delta) * 10.0).round() / 10.0).clamp(0.3, 3.0);
        self.player.mpv.set_f64("sub-scale", self.sub_scale);
        self.show_osd(format!("Subtitle size: {}%", (self.sub_scale * 100.0).round()));
    }

    fn move_subs(&mut self, delta: f64) {
        self.sub_pos = (self.sub_pos + delta).clamp(0.0, 150.0);
        self.player.mpv.set_f64("sub-pos", self.sub_pos);
        self.show_osd(format!("Subtitle position: {}%", self.sub_pos.round()));
    }

    pub(crate) fn set_subs_visible(&mut self, visible: bool) {
        self.subs_visible = visible;
        self.player.mpv.set_flag("sub-visibility", visible);
        self.show_osd(if visible { "Subtitles: On" } else { "Subtitles: Off" });
    }

    pub(crate) fn apply_sub_style(&mut self) {
        let s = &self.settings;
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        let m = &self.player.mpv;
        if !s.sub_font.trim().is_empty() {
            m.set_str("sub-font", s.sub_font.trim());
        }
        m.set_f64("sub-font-size", s.sub_font_size);
        m.set_str("sub-color", &hex(s.sub_color));
        m.set_str("sub-border-color", &hex(s.sub_border_color));
        m.set_f64("sub-border-size", s.sub_border_size);
        m.set_str("sub-ass-override", if s.sub_override_style { "force" } else { "scale" });
    }

    pub(crate) fn select_track(&mut self, kind: &str, id: Option<i64>) {
        self.player.select_track(kind, id);
        if kind == "audio" {
            self.apply_visualization();
        }
        if kind == "sub" && id.is_some() && !self.subs_visible {
            self.subs_visible = true;
            self.player.mpv.set_flag("sub-visibility", true);
        }
        let name = id
            .and_then(|id| self.player.tracks.iter().find(|t| t.kind == kind && t.id == id).map(|t| t.label()))
            .unwrap_or_else(|| "Off".into());
        self.show_osd(format!("{}: {name}", track_kind_label(kind)));
    }

    fn cycle_track(&mut self, kind: &str, forward: bool) {
        if self.player.tracks_of(kind).is_empty() {
            return;
        }
        let track = self.player.cycle_track(kind, forward);
        if kind == "audio" {
            self.apply_visualization();
        }
        if kind == "sub" && track.is_some() && !self.subs_visible {
            self.subs_visible = true;
            self.player.mpv.set_flag("sub-visibility", true);
        }
        let name = track.map(|t| format!("{}. {}", t.id, t.label())).unwrap_or_else(|| "Off".into());
        self.show_osd(format!("{}: {name}", track_kind_label(kind)));
    }

    // ------------------------------------------------------------------ video

    pub(crate) fn apply_video_frame(&mut self) {
        let m = &self.player.mpv;
        let v = &self.video;
        let (keepaspect, panscan, unscaled, zoom_offset) = match v.frame {
            FrameMode::Half => (true, 0.0, true, -1.0),
            FrameMode::Normal => (true, 0.0, true, 0.0),
            FrameMode::Double => (true, 0.0, true, 1.0),
            FrameMode::Stretch => (false, 0.0, false, 0.0),
            FrameMode::Inside => (true, 0.0, false, 0.0),
            FrameMode::Zoom1 => (true, 1.0 / 3.0, false, 0.0),
            FrameMode::Zoom2 => (true, 2.0 / 3.0, false, 0.0),
            FrameMode::Outside => (true, 1.0, false, 0.0),
        };
        m.set_str("keepaspect", if keepaspect { "yes" } else { "no" });
        m.set_f64("panscan", panscan);
        m.set_str("video-unscaled", if unscaled { "yes" } else { "no" });
        m.set_f64("video-zoom", v.zoom + zoom_offset);
        m.set_f64("video-pan-x", v.pan.0);
        m.set_f64("video-pan-y", v.pan.1);
        m.set_f64("video-scale-x", v.scale.0);
        m.set_f64("video-scale-y", v.scale.1);
    }

    fn apply_video_filters(&mut self) {
        let mut filters = Vec::new();
        if self.video.flip {
            filters.push("vflip");
        }
        if self.video.mirror {
            filters.push("hflip");
        }
        self.player.mpv.set_str("vf", &filters.join(","));
    }

    pub(crate) fn set_frame_mode(&mut self, mode: FrameMode) {
        self.video.frame = mode;
        self.apply_video_frame();
        self.show_osd(format!("Video frame: {}", mode.label()));
    }

    pub(crate) fn set_aspect(&mut self, index: usize) {
        self.video.aspect = index % ASPECTS.len();
        let (label, value) = ASPECTS[self.video.aspect];
        let m = &self.player.mpv;
        if value == "sar" {
            m.set_str("video-aspect-override", "no");
            m.set_str("video-aspect-method", "ignore");
        } else {
            m.set_str("video-aspect-method", "container");
            m.set_str("video-aspect-override", value);
        }
        self.show_osd(format!("Aspect ratio: {label}"));
    }

    pub(crate) fn set_rotation(&mut self, degrees: i64) {
        self.video.rotation = degrees.rem_euclid(360);
        self.player.mpv.set_str("video-rotate", &self.video.rotation.to_string());
        self.show_osd(format!("Rotation: {}°", self.video.rotation));
    }

    fn pan_scan(&mut self, zoom: f64, pan: (f64, f64), scale: (f64, f64)) {
        let v = &mut self.video;
        v.zoom = (((v.zoom + zoom) * 100.0).round() / 100.0).clamp(-2.0, 3.0);
        v.pan = ((v.pan.0 + pan.0).clamp(-3.0, 3.0), (v.pan.1 + pan.1).clamp(-3.0, 3.0));
        v.scale = ((v.scale.0 + scale.0).clamp(0.1, 10.0), (v.scale.1 + scale.1).clamp(0.1, 10.0));
        let text = format!(
            "Zoom {}%  ·  Size {}% × {}%",
            (2f64.powf(self.video.zoom) * 100.0).round(),
            (self.video.scale.0 * 100.0).round(),
            (self.video.scale.1 * 100.0).round()
        );
        self.apply_video_frame();
        self.show_osd(text);
    }

    fn reset_pan_scan(&mut self) {
        self.video.zoom = 0.0;
        self.video.pan = (0.0, 0.0);
        self.video.scale = (1.0, 1.0);
        self.video.flip = false;
        self.video.mirror = false;
        self.apply_video_frame();
        self.apply_video_filters();
        if self.video.rotation != 0 {
            self.video.rotation = 0;
            self.player.mpv.set_str("video-rotate", "0");
        }
        self.show_osd("Pan & Scan: Reset");
    }

    pub(crate) fn set_color(&mut self, index: usize, value: f64) {
        let value = value.clamp(-100.0, 100.0).round();
        self.video.colors[index] = value;
        self.player.mpv.set_f64(COLOR_NAMES[index].1, value);
        self.show_osd(format!("{}: {value}", COLOR_NAMES[index].0));
    }

    pub(crate) fn reset_colors(&mut self) {
        for (i, (_, prop)) in COLOR_NAMES.iter().enumerate() {
            self.video.colors[i] = 0.0;
            self.player.mpv.set_f64(prop, 0.0);
        }
        self.show_osd("Color controls: Reset");
    }

    // ------------------------------------------------------------------ navigation

    pub(crate) fn set_loop(&mut self, mode: LoopMode) {
        self.player.set_loop_mode(mode);
        self.show_osd(match mode {
            LoopMode::Off => "Repeat: Off",
            LoopMode::File => "Repeat: File",
            LoopMode::Playlist => "Repeat: Playlist",
        });
    }

    pub(crate) fn next_file(&mut self) {
        let next = self.step_in_group(1).or_else(|| self.playlist.next_index(self.player.loop_mode == LoopMode::Playlist));
        if let Some(i) = next {
            self.play_index(i);
        }
    }

    pub(crate) fn previous_file(&mut self) {
        let previous =
            self.step_in_group(-1).or_else(|| self.playlist.previous_index(self.player.loop_mode == LoopMode::Playlist));
        if let Some(i) = previous {
            self.play_index(i);
        }
    }

    /// With an IPTV group chosen in the playlist, next/previous zap through that group's channels.
    fn step_in_group(&self, delta: isize) -> Option<usize> {
        let current = self.playlist.current?;
        if self.playlist.shuffle {
            return None;
        }
        let channels: Vec<usize> = if self.playlist_favorites {
            if !self.is_favorite_channel(&self.playlist.items[current]) {
                return None;
            }
            (0..self.playlist.len()).filter(|&i| self.is_favorite_channel(&self.playlist.items[i])).collect()
        } else {
            let group = self.playlist_group.as_deref()?;
            if self.playlist.group_of(current) != Some(group) {
                return None;
            }
            (0..self.playlist.len()).filter(|&i| self.playlist.group_of(i) == Some(group)).collect()
        };
        let pos = channels.iter().position(|&i| i == current)? as isize;
        Some(channels[(pos + delta).rem_euclid(channels.len() as isize) as usize])
    }

    /// Page Down: next chapter if there is one, otherwise next file (as in MPC).
    fn next(&mut self) {
        let chapter = self.player.current_chapter;
        if self.player.chapters.len() > 1 && chapter + 1 < self.player.chapters.len() as i64 {
            self.go_to_chapter((chapter + 1) as usize);
        } else {
            self.next_file();
        }
    }

    fn previous(&mut self) {
        let chapter = self.player.current_chapter;
        if self.player.chapters.len() > 1 && chapter >= 0 {
            let start = self.player.chapters[chapter as usize].time;
            let target = if self.player.position - start < 3.0 { chapter - 1 } else { chapter };
            if target >= 0 {
                self.go_to_chapter(target as usize);
                return;
            }
        }
        self.previous_file();
    }

    pub(crate) fn go_to_chapter(&mut self, index: usize) {
        self.player.go_to_chapter(index);
        if let Some(c) = self.player.chapters.get(index) {
            let text = format!("Chapter: {}", c.title);
            self.show_osd(text);
        }
    }

    /// The file after the current one in its folder, whether or not it is in the playlist.
    fn next_in_folder(&self) -> Option<String> {
        let current = self.local_file()?;
        let siblings = media::siblings(&current);
        let pos = siblings.iter().position(|s| *s == current)?;
        siblings.get(pos + 1).cloned()
    }

    pub(crate) fn open_favorite(&mut self, favorite: &Favorite) {
        let source = favorite.source.clone();
        self.playlist.set(vec![source.clone()]);
        let start = (favorite.position > 0.0).then_some(favorite.position);
        self.play_source(0, &source, start);
    }

    fn add_favorite(&mut self) {
        let Some(source) = self.player.source.clone() else { return };
        let mut name = media::display_name(&source);
        if self.player.position > 1.0 {
            name = format!("{name} ({})", format_time(self.player.position));
        }
        self.settings.favorites.push(Favorite { name: name.clone(), source, position: self.player.position });
        self.settings.save();
        self.show_osd(format!("Added to Favorites: {name}"));
    }

    // ------------------------------------------------------------------ window

    pub(crate) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        if !self.fullscreen {
            // macOS refuses full screen to a window that floats on every Space (see `set_on_top`);
            // `update_window` puts "on top" back once the window has left full screen.
            self.set_on_top(ctx, false);
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!self.fullscreen));
        self.fullscreen_switched = Some(Instant::now());
    }

    fn set_on_top(&mut self, ctx: &egui::Context, top: bool) {
        if top == self.window_on_top {
            return;
        }
        self.window_on_top = top;
        #[cfg(target_os = "macos")]
        crate::macos::follow_all_spaces(top);
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }

    /// Whether a click on the picture right now belongs to a full screen transition.
    pub(crate) fn fullscreen_settling(&self) -> bool {
        self.fullscreen_switched.is_some_and(|t| t.elapsed() < Duration::from_millis(600))
    }

    /// Resize the window so the video is shown at `scale` (1.0 = one video pixel per point).
    pub(crate) fn fit_window(&mut self, ctx: &egui::Context, scale: f64) {
        if self.fullscreen || !self.player.has_video() {
            return;
        }
        let (vw, vh) = self.player.video_size;
        let mut size = Vec2::new((vw * scale) as f32, (vh * scale) as f32);
        if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            let max = Vec2::new(monitor.x - 40.0 - self.chrome.x, monitor.y - 80.0 - self.chrome.y);
            let k = (max.x / size.x).min(max.y / size.y).min(1.0);
            size *= k;
        }
        let size = Vec2::new(size.x.max(320.0), size.y.max(120.0)) + self.chrome;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
    }

    /// MPC's Auto Fit: the video takes `autofit_percent` of the screen; `larger_only` never enlarges.
    fn fit_auto(&mut self, ctx: &egui::Context, larger_only: bool) {
        if !self.player.has_video() {
            return;
        }
        let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) else {
            self.fit_window(ctx, 1.0);
            return;
        };
        let k = self.settings.autofit_percent.clamp(20, 100) as f64 / 100.0;
        let (vw, vh) = self.player.video_size;
        let mut scale = ((monitor.x as f64 * k - self.chrome.x as f64) / vw)
            .min((monitor.y as f64 * k - self.chrome.y as f64) / vh);
        if larger_only {
            scale = scale.min(1.0);
        }
        self.fit_window(ctx, scale.max(0.1));
    }

    // ------------------------------------------------------------------ music visualization

    /// Turns the visualization on for files without a real video stream (or off), following the
    /// selected audio track. Set per file, so the next file starts clean.
    pub(crate) fn apply_visualization(&mut self) {
        let audio = self.player.tracks_of("audio");
        let aid = audio.iter().find(|t| t.selected).or(audio.first()).map(|t| t.id);
        let graph = match aid {
            Some(aid) if self.player.ready && !self.player.has_real_video() => {
                let Some(area) = self.vis_area else {
                    self.vis_deferred = true;
                    return;
                };
                let size = self.settings.visualization.size_for(area);
                self.vis_size = Some(size);
                self.settings.visualization.graph(aid, size)
            }
            _ => None,
        };
        self.vis_pending = None;
        match graph {
            Some(graph) => {
                self.player.mpv.set_str("file-local-options/lavfi-complex", &graph);
                self.visualizing = true;
            }
            None if self.visualizing => {
                self.player.mpv.set_str("file-local-options/lavfi-complex", "");
                self.visualizing = false;
                // Hand the tracks back to `aid` / `vid`, so the cover art shows again.
                if let Some(aid) = aid {
                    self.player.mpv.set_str("aid", &aid.to_string());
                }
                if let Some(cover) = self.player.tracks_of("video").first() {
                    self.player.mpv.set_str("vid", &cover.id.to_string());
                }
            }
            None => {}
        }
        self.player.audio_via_filter = self.visualizing;
    }

    pub(crate) fn set_visualization(&mut self, mode: Visualization) {
        self.settings.visualization = mode;
        self.settings.save();
        self.apply_visualization();
        self.force_osd(format!("Visualization: {}", mode.label()));
    }

    fn zoom_on_open(&mut self, ctx: &egui::Context) {
        // Music: cover art and visualizations keep the window as it is.
        if !self.player.has_real_video() {
            return;
        }
        if self.settings.remember_window && self.settings.window.is_some() {
            return;
        }
        match self.settings.zoom_on_open {
            ZoomOnOpen::Off => {}
            ZoomOnOpen::Half => self.fit_window(ctx, 0.5),
            ZoomOnOpen::Normal => self.fit_window(ctx, 1.0),
            ZoomOnOpen::Double => self.fit_window(ctx, 2.0),
            ZoomOnOpen::AutoFit => self.fit_auto(ctx, false),
            ZoomOnOpen::AutoFitLarger => self.fit_auto(ctx, true),
        }
    }

    fn apply_preset(&mut self, menu: bool, seek: bool, controls: bool, status: bool) {
        let s = &mut self.settings;
        s.show_menu = menu;
        s.show_seekbar = seek;
        s.show_controls = controls;
        s.show_status = status;
        s.show_info = false;
        s.show_stats = false;
        s.save();
    }

    fn toggle_view(&mut self, flag: fn(&mut Settings) -> &mut bool) {
        let value = flag(&mut self.settings);
        *value = !*value;
        self.settings.save();
    }

    // ------------------------------------------------------------------ command dispatch

    pub(crate) fn execute(&mut self, ctx: &egui::Context, cmd: Cmd) {
        use Cmd::*;
        if !self.enabled(cmd) {
            return;
        }
        let s = &self.settings;
        let (small, medium, large, vol_step) = (s.jump_small, s.jump_medium, s.jump_large, s.volume_step / 100.0);
        match cmd {
            OpenFile => self.open_files_dialog(false),
            OpenFolder => self.open_folder_dialog(false),
            OpenUrl => self.dialogs.url = Some(String::new()),
            OpenDisc => self.open_disc_dialog(),
            Reopen => {
                if let (Some(i), Some(src)) = (self.playlist.current, self.player.source.clone()) {
                    self.play_source(i, &src, None);
                }
            }
            CloseFile => self.close_media(),
            SaveCopy => self.save_copy(),
            SaveImage => self.save_image_dialog(),
            SaveImageAuto => self.save_image_auto(false),
            SaveImageSubs => self.save_image_auto(true),
            SaveThumbnails => {
                if self.thumbs.is_none() {
                    let s = &self.settings;
                    self.dialogs.thumbnails =
                        Some(ThumbsDialog { rows: s.thumb_rows, columns: s.thumb_columns, width: s.thumb_width });
                }
            }
            LoadSubtitles => self.pick_subtitle(),
            LoadAudio => self.pick_audio(),
            Properties => self.dialogs.properties = Some(self.player.media_info()),
            OpenLocation => {
                if let Some(path) = self.local_file() {
                    system::reveal(&path);
                }
            }
            MoveToTrash => self.dialogs.trash = self.local_file(),
            Exit => ctx.send_viewport_cmd(ViewportCommand::Close),

            ToggleMenuBar => self.toggle_view(|s| &mut s.show_menu),
            ToggleSeekBar => self.toggle_view(|s| &mut s.show_seekbar),
            ToggleControls => self.toggle_view(|s| &mut s.show_controls),
            ToggleInfo => self.toggle_view(|s| &mut s.show_info),
            ToggleStats => self.toggle_view(|s| &mut s.show_stats),
            ToggleStatus => self.toggle_view(|s| &mut s.show_status),
            TogglePlaylist => {
                if self.fullscreen {
                    // In full screen the playlist is pinned beside the picture or slides in from
                    // the right edge (MPC's "Hide the playlist in full screen" is the same switch).
                    let pinned = self.settings.show_playlist && !self.settings.hide_playlist_fullscreen;
                    if !pinned {
                        self.settings.show_playlist = true;
                    }
                    self.settings.hide_playlist_fullscreen = pinned;
                    self.settings.save();
                } else {
                    self.toggle_view(|s| &mut s.show_playlist);
                }
                self.scroll_playlist = true;
            }
            ToggleGuide => {
                self.toggle_view(|s| &mut s.show_guide);
                self.guide_scroll = true;
            }
            PresetMinimal => self.apply_preset(false, false, false, false),
            PresetCompact => self.apply_preset(true, true, true, false),
            PresetNormal => self.apply_preset(true, true, true, true),
            Fullscreen => self.toggle_fullscreen(ctx),
            ExitFullscreen => {
                if self.fullscreen {
                    self.toggle_fullscreen(ctx);
                }
            }
            Zoom25 => self.fit_window(ctx, 0.25),
            Zoom50 => self.fit_window(ctx, 0.5),
            Zoom100 => self.fit_window(ctx, 1.0),
            Zoom200 => self.fit_window(ctx, 2.0),
            ZoomAutoFit => self.fit_auto(ctx, false),
            ZoomAutoFitLarger => self.fit_auto(ctx, true),
            OsdTime => {
                let text = format!("{} / {}", format_time(self.player.position), format_time(self.player.duration));
                self.force_osd(text);
            }
            OsdFileName => {
                let name = self.player.source.as_deref().map(media::display_name).unwrap_or_default();
                self.force_osd(name);
            }
            FrameHalf => self.set_frame_mode(FrameMode::Half),
            FrameNormal => self.set_frame_mode(FrameMode::Normal),
            FrameDouble => self.set_frame_mode(FrameMode::Double),
            FrameStretch => self.set_frame_mode(FrameMode::Stretch),
            FrameInside => self.set_frame_mode(FrameMode::Inside),
            FrameZoom1 => self.set_frame_mode(FrameMode::Zoom1),
            FrameZoom2 => self.set_frame_mode(FrameMode::Zoom2),
            FrameOutside => self.set_frame_mode(FrameMode::Outside),
            AspectNext => self.set_aspect(self.video.aspect + 1),
            PnsIncSize => self.pan_scan(0.05, (0.0, 0.0), (0.0, 0.0)),
            PnsDecSize => self.pan_scan(-0.05, (0.0, 0.0), (0.0, 0.0)),
            PnsIncWidth => self.pan_scan(0.0, (0.0, 0.0), (0.02, 0.0)),
            PnsDecWidth => self.pan_scan(0.0, (0.0, 0.0), (-0.02, 0.0)),
            PnsIncHeight => self.pan_scan(0.0, (0.0, 0.0), (0.0, 0.02)),
            PnsDecHeight => self.pan_scan(0.0, (0.0, 0.0), (0.0, -0.02)),
            PnsLeft => self.pan_scan(0.0, (-0.01, 0.0), (0.0, 0.0)),
            PnsRight => self.pan_scan(0.0, (0.01, 0.0), (0.0, 0.0)),
            PnsUp => self.pan_scan(0.0, (0.0, -0.01), (0.0, 0.0)),
            PnsDown => self.pan_scan(0.0, (0.0, 0.01), (0.0, 0.0)),
            PnsCenter => {
                self.video.pan = (0.0, 0.0);
                self.pan_scan(0.0, (0.0, 0.0), (0.0, 0.0));
            }
            RotateCw => self.set_rotation(self.video.rotation + 90),
            RotateCcw => self.set_rotation(self.video.rotation - 90),
            FlipVertical => {
                self.video.flip = !self.video.flip;
                self.apply_video_filters();
                self.show_osd(if self.video.flip { "Flip vertically: On" } else { "Flip vertically: Off" });
            }
            Mirror => {
                self.video.mirror = !self.video.mirror;
                self.apply_video_filters();
                self.show_osd(if self.video.mirror { "Mirror: On" } else { "Mirror: Off" });
            }
            PnsReset => self.reset_pan_scan(),
            OnTopAlways => {
                self.settings.on_top = if self.settings.on_top == OnTop::Always { OnTop::Default } else { OnTop::Always };
                self.settings.save();
                self.show_osd(if self.settings.on_top == OnTop::Always { "Always on top: On" } else { "Always on top: Off" });
            }
            Deinterlace => {
                self.video.deinterlace = !self.video.deinterlace;
                self.player.mpv.set_str("deinterlace", if self.video.deinterlace { "yes" } else { "no" });
                self.show_osd(if self.video.deinterlace { "Deinterlace: On" } else { "Deinterlace: Off" });
            }
            HwDec => {
                self.video.hwdec = !self.video.hwdec;
                self.settings.hwdec = self.video.hwdec;
                self.settings.save();
                self.player.mpv.set_str("hwdec", if self.video.hwdec { "auto-safe" } else { "no" });
                self.show_osd(if self.video.hwdec { "Hardware decoding: On" } else { "Hardware decoding: Off" });
            }
            Cmd::Visualization => self.set_visualization(self.settings.visualization.next()),
            Options => self.dialogs.options = true,
            Boss => {
                self.player.pause();
                if self.fullscreen {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                }
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }

            PlayPause => self.toggle_play(),
            Stop => self.player.stop(),
            FrameStep => self.player.frame_step(true),
            FrameBack => self.player.frame_step(false),
            SeekFwdSmall => self.jump(small),
            SeekBackSmall => self.jump(-small),
            SeekFwdMed => self.jump(medium),
            SeekBackMed => self.jump(-medium),
            SeekFwdLarge => self.jump(large),
            SeekBackLarge => self.jump(-large),
            SeekKeyFwd => self.jump_keyframe(true),
            SeekKeyBack => self.jump_keyframe(false),
            SeekStart => self.player.seek_to(0.0, true),
            GoTo => {
                let frame = self
                    .player
                    .fps()
                    .map(|f| ((self.player.position * f).round() as i64).to_string())
                    .unwrap_or_default();
                self.dialogs.goto = Some(GotoState { time: format_time(self.player.position), frame });
            }
            RateInc => self.change_speed(1),
            RateDec => self.change_speed(-1),
            RateReset => self.change_speed(0),
            AudioDelayInc => self.shift_audio(0.01),
            AudioDelayDec => self.shift_audio(-0.01),
            AudioShiftToggle => {
                self.audio_shift = !self.audio_shift;
                self.player.mpv.set_f64("audio-delay", if self.audio_shift { self.audio_delay } else { 0.0 });
                self.show_osd(if self.audio_shift { "Audio time shift: On" } else { "Audio time shift: Off" });
            }
            AbMarkA => {
                let b = self.ab.1.filter(|b| *b > self.player.position);
                self.set_ab(Some(self.player.position), b);
            }
            AbMarkB => {
                let a = self.ab.0.filter(|a| *a < self.player.position);
                self.set_ab(a, Some(self.player.position));
            }
            AbReset => self.set_ab(None, None),
            AbCycle => match self.ab {
                (None, _) => self.set_ab(Some(self.player.position), None),
                (Some(a), None) if self.player.position > a => self.set_ab(Some(a), Some(self.player.position)),
                _ => self.set_ab(None, None),
            },
            RepeatCycle => self.set_loop(match self.player.loop_mode {
                LoopMode::Off => LoopMode::File,
                LoopMode::File => LoopMode::Playlist,
                LoopMode::Playlist => LoopMode::Off,
            }),
            ShuffleToggle => {
                let on = !self.playlist.shuffle;
                self.playlist.set_shuffle(on);
                self.show_osd(if on { "Shuffle: On" } else { "Shuffle: Off" });
            }
            VolumeUp => self.set_volume(self.player.volume + vol_step, true),
            VolumeDown => self.set_volume(self.player.volume - vol_step, true),
            Mute => self.toggle_mute(),
            BoostInc => self.set_boost(self.player.boost + 10.0),
            BoostDec => self.set_boost(self.player.boost - 10.0),
            Normalize => {
                self.settings.normalize = !self.settings.normalize;
                self.settings.save();
                self.apply_audio_filters();
                self.show_osd(if self.settings.normalize { "Normalize: On" } else { "Normalize: Off" });
            }
            AudioNext => self.cycle_track("audio", true),
            AudioPrev => self.cycle_track("audio", false),
            SubNext => self.cycle_track("sub", true),
            SubPrev => self.cycle_track("sub", false),
            SubOnOff => self.set_subs_visible(!self.subs_visible),
            SubPrevLine => self.player.mpv.command_async(&["sub-seek", "-1"]),
            SubNextLine => self.player.mpv.command_async(&["sub-seek", "1"]),
            SubDelayInc => self.shift_subs(0.1),
            SubDelayDec => self.shift_subs(-0.1),
            SubSizeInc => self.scale_subs(0.1),
            SubSizeDec => self.scale_subs(-0.1),
            SubPosUp => self.move_subs(-1.0),
            SubPosDown => self.move_subs(1.0),
            SubOverrideStyle => {
                self.settings.sub_override_style = !self.settings.sub_override_style;
                self.settings.save();
                self.apply_sub_style();
                self.show_osd(if self.settings.sub_override_style { "Override styles: On" } else { "Override styles: Off" });
            }
            ColorControls => self.dialogs.colors = true,
            BrightnessInc => self.set_color(0, self.video.colors[0] + 2.0),
            BrightnessDec => self.set_color(0, self.video.colors[0] - 2.0),
            ContrastInc => self.set_color(1, self.video.colors[1] + 2.0),
            ContrastDec => self.set_color(1, self.video.colors[1] - 2.0),
            HueInc => self.set_color(2, self.video.colors[2] + 2.0),
            HueDec => self.set_color(2, self.video.colors[2] - 2.0),
            SaturationInc => self.set_color(3, self.video.colors[3] + 2.0),
            SaturationDec => self.set_color(3, self.video.colors[3] - 2.0),
            ColorReset => self.reset_colors(),

            Next => self.next(),
            Previous => self.previous(),
            NextFile => self.next_file(),
            PreviousFile => self.previous_file(),
            AddFavorite => self.add_favorite(),
            OrganizeFavorites => self.dialogs.favorites = true,

            Shortcuts => self.dialogs.shortcuts = Some(String::new()),
            CommandLine => self.dialogs.command_line = true,
            About => self.dialogs.about = true,
        }
    }

    // ------------------------------------------------------------------ per-frame logic

    fn handle_notices(&mut self, ctx: &egui::Context) {
        for notice in self.player.process_events() {
            match notice {
                Notice::Ready => {
                    self.failures = 0;
                    let m = &self.player.mpv;
                    m.set_flag("sub-visibility", self.subs_visible);
                    m.set_f64("sub-delay", self.sub_delay);
                    m.set_f64("sub-scale", self.sub_scale);
                    m.set_f64("sub-pos", self.sub_pos);
                    m.set_f64("audio-delay", if self.audio_shift { self.audio_delay } else { 0.0 });
                    self.info_cache.0 = None;
                    self.apply_visualization();
                    self.stats_cache.0 = None;
                }
                Notice::VideoSize => {
                    if !self.sized_for_current {
                        self.sized_for_current = true;
                        self.zoom_on_open(ctx);
                    }
                }
                Notice::Ended => self.playback_ended(ctx),
                Notice::Failed(message) if self.archive.is_some() => {
                    self.status_override = Some(format!("Archive not available: {message}"));
                    self.force_osd("This programme is not in the archive");
                }
                Notice::Failed(message) => {
                    self.status_override = Some(format!("Cannot play: {message}"));
                    self.force_osd("Cannot play this file");
                    self.failures += 1;
                    if self.settings.next_on_error && self.failures < self.playlist.len() {
                        self.next_file();
                    }
                }
            }
        }
        if self.player.state() == State::Playing && self.last_resume_save.elapsed() > Duration::from_secs(5) {
            self.last_resume_save = Instant::now();
            self.save_resume();
        }
    }

    fn playback_ended(&mut self, ctx: &egui::Context) {
        if self.archive.is_some() {
            self.archive_continue();
            return;
        }
        if let Some(source) = self.player.source.clone() {
            self.settings.resume.remove(&source);
            self.settings.save();
        }
        if self.player.loop_mode == LoopMode::File {
            return;
        }
        if let Some(i) = self.playlist.next_index(self.player.loop_mode == LoopMode::Playlist) {
            self.play_index(i);
            return;
        }
        // End of the playlist.
        let action = self.after_once.unwrap_or(self.settings.after_playback);
        let next_in_folder = if action == AfterPlayback::PlayNextInFolder { self.next_in_folder() } else { None };
        if self.fullscreen && self.settings.exit_fullscreen_at_end && next_in_folder.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        self.status_override = Some("Finished".into());
        match action {
            AfterPlayback::DoNothing => {}
            AfterPlayback::PlayNextInFolder => {
                if let Some(next) = next_in_folder {
                    let folder = media::siblings(&next);
                    let index = folder.iter().position(|s| *s == next).unwrap_or(0);
                    self.playlist.set(folder);
                    self.play_index(index);
                }
            }
            AfterPlayback::Rewind => self.player.stop(),
            AfterPlayback::Close => self.close_media(),
            AfterPlayback::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
            system_action => {
                self.after_once = None;
                system_action.run_system();
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let (paths, shift) = ctx.input(|i| {
            let paths: Vec<String> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_string_lossy().into_owned())
                .filter(|p| !p.is_empty())
                .collect();
            (paths, i.modifiers.shift)
        });
        if !paths.is_empty() {
            self.open(paths, shift);
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let commands = ctx.input(|i| self.keymap.commands_for(&i.events));
        for cmd in commands {
            self.execute(ctx, cmd);
        }
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        if let Some(progress) = &self.thumbs {
            match progress.result.try_recv() {
                Ok(Ok(path)) => {
                    self.thumbs = None;
                    self.force_osd(format!("Thumbnails saved: {}", media::display_name(&path.to_string_lossy())));
                }
                Ok(Err(e)) => {
                    self.thumbs = None;
                    self.status_override = Some(format!("Thumbnails failed: {e}"));
                    self.force_osd("Thumbnails failed");
                }
                Err(mpsc::TryRecvError::Empty) => {
                    let done = progress.done.load(std::sync::atomic::Ordering::Relaxed);
                    let total = progress.total;
                    self.force_osd(format!("Saving thumbnails… {done}/{total}"));
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
                Err(mpsc::TryRecvError::Disconnected) => self.thumbs = None,
            }
        }
        if let Some(rx) = &self.guide_job {
            match rx.try_recv() {
                Ok(result) => {
                    self.guide_job = None;
                    self.guide_loading = false;
                    match result {
                        Ok(guide) => {
                            self.force_osd(format!("Program guide: {} channels", guide.channels()));
                            self.guide = Some(guide);
                            self.guide_error = None;
                            self.guide_scroll = true;
                        }
                        Err(e) => self.guide_error = Some(e),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(250)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.guide_job = None;
                    self.guide_loading = false;
                }
            }
        }
        if let Some(rx) = &self.playlist_job {
            match rx.try_recv() {
                Ok(job) => {
                    self.playlist_job = None;
                    if let Some(error) = job.errors.first() {
                        self.status_override = Some(format!("Cannot load playlist: {error}"));
                        self.force_osd("Cannot load playlist");
                    }
                    let channels = job.entries.len();
                    if channels > 0 {
                        self.open_entries(job.entries, job.epg, job.append);
                        if !job.lists.is_empty() {
                            self.force_osd(format!("Playlist: {channels} entries"));
                        }
                    }
                    for list in job.lists {
                        self.settings.add_recent(&list);
                    }
                    self.settings.save();
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => self.playlist_job = None,
            }
        }
        if let Some(rx) = &self.copy_job {
            match rx.try_recv() {
                Ok(Ok(name)) => {
                    self.copy_job = None;
                    self.force_osd(format!("Copied: {name}"));
                }
                Ok(Err(e)) => {
                    self.copy_job = None;
                    self.status_override = Some(format!("Copy failed: {e}"));
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(250)),
                Err(mpsc::TryRecvError::Disconnected) => self.copy_job = None,
            }
        }
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        let state = self.player.state();
        let top = match self.settings.on_top {
            OnTop::Default => false,
            OnTop::Always => true,
            OnTop::WhilePlaying => state == State::Playing,
            OnTop::WhilePlayingVideo => state == State::Playing && self.player.has_video(),
        };
        // A full screen window has its Space to itself; "on top" comes back after leaving it.
        let top = top && !self.fullscreen && !self.pending_fullscreen && !self.fullscreen_settling();
        self.set_on_top(ctx, top);
        // MPC's "Caption & Menu" toggle hides the title bar too.
        let decorations = self.settings.show_menu || self.fullscreen;
        if decorations != self.decorations {
            self.decorations = decorations;
            ctx.send_viewport_cmd(ViewportCommand::Decorations(decorations));
        }
        let title = match (self.settings.title_style, self.player.source.as_deref()) {
            (TitleStyle::FileName, Some(_)) => self.source_title().unwrap_or_default(),
            (TitleStyle::FullPath, Some(s)) => s.to_owned(),
            _ => "ClassicPlayer".into(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if !self.fullscreen {
            let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
            if let (Some(outer), Some(inner)) = (outer, inner) {
                self.window_rect = Some(egui::Rect::from_min_size(outer.min, inner.size()));
            }
        }
        if std::mem::take(&mut self.pending_fullscreen) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        }
        if std::mem::take(&mut self.pending_minimize) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }
}

pub(crate) fn track_kind_label(kind: &str) -> &'static str {
    match kind {
        "audio" => "Audio",
        "video" => "Video",
        _ => "Subtitles",
    }
}

impl eframe::App for PlayerApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        if fullscreen != self.fullscreen {
            // Also when switched by the OS (green button, Esc): see `fullscreen_settling`.
            self.fullscreen_switched = Some(Instant::now());
        }
        self.fullscreen = fullscreen;
        self.handle_notices(&ctx);
        self.handle_dropped_files(&ctx);
        #[cfg(target_os = "macos")]
        {
            let opened = crate::macos::take_opened();
            if !opened.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.open(opened, false);
            }
        }
        self.handle_keys(&ctx);
        self.poll_jobs(&ctx);
        self.layout(ui, frame);
        self.dialogs_ui(&ctx);
        self.update_window(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&glow::Context>) {
        self.save_resume();
        if self.settings.remember_window {
            if let Some(r) = self.window_rect {
                self.settings.window = Some([r.min.x, r.min.y, r.width(), r.height()]);
            }
        }
        self.settings.save();
        // The render context must go before mpv itself, while GL is still alive.
        self.render = None;
    }
}
