//! Main window: menus (MPC-HC's layout), seek bar, controls, information / statistics / status
//! bars, playlist panel, video surface and OSD.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, CursorIcon, Frame, Label, Layout, Panel, Pos2, Rect, RichText,
    Sense, Slider, Ui, Vec2, ViewportCommand,
};
use eframe::glow;

use crate::app::{ASPECTS, FPS_TARGETS, FrameMode, PlayerApp, SPEEDS, format_time, framebuffer_from_id};
use crate::commands::Cmd;
use crate::epg;
use crate::media;
use crate::player::{LoopMode, State};
use crate::settings::OnTop;
use crate::system::AfterPlayback;
use crate::visualizer::Visualization;

impl PlayerApp {
    pub(crate) fn layout(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let root = ui.max_rect();
        let fs = self.fullscreen;

        if !fs {
            if self.settings.show_menu {
                Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            }
            if self.settings.show_status {
                Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
            }
            if self.settings.show_stats {
                Panel::bottom("stats").show(ui, |ui| self.stats_bar(ui));
            }
            if self.settings.show_info {
                Panel::bottom("info").show(ui, |ui| self.info_bar(ui));
            }
            if self.settings.show_controls {
                Panel::bottom("controls").show(ui, |ui| self.controls(ui));
            }
            if self.settings.show_seekbar {
                Panel::bottom("seekbar").show(ui, |ui| self.seek_bar(ui));
            }
        }
        // In full screen the playlist is either pinned (Playlist toggled on there) or slides in
        // over the picture when the pointer reaches the right edge.
        let pinned = self.settings.show_playlist && !(fs && self.settings.hide_playlist_fullscreen);
        if pinned {
            Panel::right("playlist").resizable(true).default_size(280.0).show(ui, |ui| self.playlist_ui(ui));
        }
        if self.settings.show_guide && (!fs || pinned) && self.is_iptv() {
            Panel::right("guide").resizable(true).default_size(300.0).show(ui, |ui| self.guide_ui(ui));
        }
        let video = CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(ui, |ui| self.video_area(ui, frame))
            .inner;
        if !fs {
            self.chrome = root.size() - video.size();
        }

        // Full screen: seek bar and controls float over the video near the bottom edge.
        if fs {
            let near_bottom = ctx.pointer_latest_pos().is_some_and(|p| p.y > video.max.y - self.controls_height - 60.0);
            let moving = ctx.input(|i| i.pointer.time_since_last_movement()) < 2.5;
            if near_bottom && moving {
                let area = egui::Area::new(egui::Id::unique("fs-controls"))
                    .fixed_pos(Pos2::new(video.min.x, video.max.y - self.controls_height))
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        Frame::NONE.fill(Color32::from_black_alpha(210)).inner_margin(6).show(ui, |ui| {
                            ui.set_width(video.width() - 12.0);
                            self.seek_bar(ui);
                            self.controls(ui);
                        });
                    });
                self.controls_height = area.response.rect.height();
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        if fs && !pinned {
            self.fullscreen_side(&ctx, video);
        } else {
            self.fs_side = None;
        }
        self.osd_ui(&ctx, video);
    }

    /// Full screen: the playlist (and the program guide of an IPTV list) over the right side of
    /// the picture while the pointer is at the right edge or over them.
    fn fullscreen_side(&mut self, ctx: &egui::Context, video: Rect) {
        let pointer = ctx.pointer_latest_pos();
        let moving = ctx.input(|i| i.pointer.time_since_last_movement()) < 2.5;
        let at_edge = moving && pointer.is_some_and(|p| p.x >= video.max.x - 12.0 && video.contains(p));
        let over = pointer.zip(self.fs_side).is_some_and(|(p, r)| r.expand(12.0).contains(p));
        let busy = ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx);
        if !(at_edge || self.fs_side.is_some() && (over || busy)) {
            self.fs_side = None;
            return;
        }
        let guide = self.settings.show_guide && self.is_iptv();
        let playlist_width = 300.0_f32.min(video.width() * 0.45);
        let guide_width = if guide { 320.0_f32.min(video.width() * 0.4) } else { 0.0 };
        let height = (video.height() - self.controls_height - 24.0).max(200.0);
        let width = playlist_width + guide_width + if guide { 12.0 } else { 0.0 };
        let margin = 8.0;
        let origin = Pos2::new(video.max.x - width - 2.0 * margin, video.min.y);
        let area = egui::Area::new(egui::Id::unique("fs-side"))
            .fixed_pos(origin)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::NONE.fill(Color32::from_black_alpha(225)).inner_margin(margin).show(ui, |ui| {
                    ui.set_width(width);
                    ui.set_height(height);
                    ui.horizontal_top(|ui| {
                        if guide {
                            ui.allocate_ui_with_layout(Vec2::new(guide_width, height), Layout::top_down(Align::Min), |ui| {
                                ui.set_min_size(Vec2::new(guide_width, height));
                                self.guide_ui(ui);
                            });
                            ui.separator();
                        }
                        ui.allocate_ui_with_layout(Vec2::new(playlist_width, height), Layout::top_down(Align::Min), |ui| {
                            ui.set_min_size(Vec2::new(playlist_width, height));
                            self.playlist_ui(ui);
                        });
                    });
                });
            });
        self.fs_side = Some(area.response.rect);
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    // ------------------------------------------------------------------ menu helpers

    /// A menu entry bound to a command: its shortcut and enabled state come from the command.
    fn item(&mut self, ui: &mut Ui, cmd: Cmd, text: &str) {
        let shortcut = self.keymap.label(cmd);
        if ui.add_enabled(self.enabled(cmd), Button::new(text).shortcut_text(shortcut)).clicked() {
            let ctx = ui.ctx().clone();
            self.execute(&ctx, cmd);
        }
    }

    fn check(&mut self, ui: &mut Ui, cmd: Cmd, text: &str, checked: bool) {
        self.item(ui, cmd, &checked_label(text, checked));
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| self.file_menu(ui));
            ui.menu_button("View", |ui| self.view_menu(ui));
            ui.menu_button("Play", |ui| self.play_menu(ui));
            ui.menu_button("Navigate", |ui| self.navigate_menu(ui));
            ui.menu_button("Favorites", |ui| self.favorites_menu(ui));
            ui.menu_button("Help", |ui| self.help_menu(ui));
        });
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Cmd::OpenFile, "Open File…");
        self.item(ui, Cmd::OpenFolder, "Open Folder…");
        self.item(ui, Cmd::OpenDisc, "Open DVD/BD…");
        self.item(ui, Cmd::OpenUrl, "Open URL…");
        ui.menu_button("Recent Files", |ui| {
            if self.settings.recent.is_empty() {
                ui.add_enabled(false, Button::new("No Recent Files"));
            }
            for (i, source) in self.settings.recent.clone().into_iter().enumerate() {
                let label = format!("{}  {}", i + 1, media::display_name(&source));
                if ui.button(label).on_hover_text(&source).clicked() {
                    self.open(vec![source], false);
                }
            }
            ui.separator();
            if ui.button("Clear List").clicked() {
                self.settings.recent.clear();
                self.settings.save();
            }
        });
        self.item(ui, Cmd::Reopen, "Reopen File");
        ui.separator();
        if ui.button("Open Playlist…").clicked() {
            self.open_playlist_dialog();
        }
        if ui.add_enabled(!self.playlist.is_empty(), Button::new("Save Playlist…")).clicked() {
            self.save_playlist_dialog();
        }
        ui.separator();
        self.item(ui, Cmd::SaveCopy, "Save a Copy…");
        self.item(ui, Cmd::SaveImage, "Save Image…");
        self.item(ui, Cmd::SaveImageAuto, "Save Image (Auto)");
        self.item(ui, Cmd::SaveImageSubs, "Save Image with Subtitles (Auto)");
        self.item(ui, Cmd::SaveThumbnails, "Save Thumbnails…");
        ui.separator();
        self.item(ui, Cmd::LoadSubtitles, "Load Subtitles…");
        self.item(ui, Cmd::LoadAudio, "Load External Audio…");
        ui.separator();
        self.item(ui, Cmd::Properties, "Properties…");
        self.item(ui, Cmd::OpenLocation, if cfg!(target_os = "macos") { "Show in Finder" } else { "Open File Location" });
        self.item(ui, Cmd::MoveToTrash, "Move to Trash…");
        ui.separator();
        self.item(ui, Cmd::CloseFile, "Close");
        self.item(ui, Cmd::Exit, "Exit");
    }

    fn view_menu(&mut self, ui: &mut Ui) {
        let s = &self.settings;
        let (menu, seek, controls, info, stats, status, playlist) =
            (s.show_menu, s.show_seekbar, s.show_controls, s.show_info, s.show_stats, s.show_status, s.show_playlist);
        self.check(ui, Cmd::ToggleMenuBar, "Caption & Menu", menu);
        self.check(ui, Cmd::ToggleSeekBar, "Seek Bar", seek);
        self.check(ui, Cmd::ToggleControls, "Controls", controls);
        self.check(ui, Cmd::ToggleInfo, "Information", info);
        self.check(ui, Cmd::ToggleStats, "Statistics", stats);
        self.check(ui, Cmd::ToggleStatus, "Status", status);
        self.check(ui, Cmd::TogglePlaylist, "Playlist", playlist);
        let guide = self.settings.show_guide;
        self.check(ui, Cmd::ToggleGuide, "Program Guide (IPTV)", guide);
        ui.separator();
        ui.menu_button("Presets", |ui| {
            self.item(ui, Cmd::PresetMinimal, "Minimal");
            self.item(ui, Cmd::PresetCompact, "Compact");
            self.item(ui, Cmd::PresetNormal, "Normal");
        });
        ui.separator();
        let fs_label = if self.fullscreen { "Exit Full Screen" } else { "Full Screen" };
        self.item(ui, Cmd::Fullscreen, fs_label);
        ui.menu_button("Zoom", |ui| {
            self.item(ui, Cmd::Zoom25, "25%");
            self.item(ui, Cmd::Zoom50, "50%");
            self.item(ui, Cmd::Zoom100, "100%");
            self.item(ui, Cmd::Zoom200, "200%");
            self.item(ui, Cmd::ZoomAutoFit, "Auto Fit");
            self.item(ui, Cmd::ZoomAutoFitLarger, "Auto Fit (Larger Only)");
        });
        ui.separator();
        ui.menu_button("Video Frame", |ui| self.video_frame_menu(ui));
        ui.menu_button("Visualization", |ui| self.visualization_menu(ui));
        ui.menu_button("Color Controls", |ui| {
            self.item(ui, Cmd::ColorControls, "Adjust…");
            ui.separator();
            self.item(ui, Cmd::BrightnessInc, "Brightness +");
            self.item(ui, Cmd::BrightnessDec, "Brightness −");
            self.item(ui, Cmd::ContrastInc, "Contrast +");
            self.item(ui, Cmd::ContrastDec, "Contrast −");
            self.item(ui, Cmd::HueInc, "Hue +");
            self.item(ui, Cmd::HueDec, "Hue −");
            self.item(ui, Cmd::SaturationInc, "Saturation +");
            self.item(ui, Cmd::SaturationDec, "Saturation −");
            ui.separator();
            self.item(ui, Cmd::ColorReset, "Reset");
        });
        ui.menu_button("On Top", |ui| {
            for (mode, label) in [
                (OnTop::Default, "Default"),
                (OnTop::Always, "Always"),
                (OnTop::WhilePlaying, "While Playing"),
                (OnTop::WhilePlayingVideo, "While Playing Video"),
            ] {
                let shortcut = if mode == OnTop::Always { self.keymap.label(Cmd::OnTopAlways) } else { String::new() };
                let label = checked_label(label, self.settings.on_top == mode);
                if ui.add(Button::new(label).shortcut_text(shortcut)).clicked() {
                    self.settings.on_top = mode;
                    self.settings.save();
                }
            }
        });
        ui.separator();
        let (deint, hw) = (self.video.deinterlace, self.video.hwdec);
        self.check(ui, Cmd::Deinterlace, "Deinterlace", deint);
        self.check(ui, Cmd::HwDec, "Hardware Decoding", hw);
        ui.separator();
        self.item(ui, Cmd::Options, "Options…");
    }

    fn visualization_menu(&mut self, ui: &mut Ui) {
        let mut group = Visualization::Off.group();
        for mode in Visualization::ALL {
            if mode.group() != group {
                group = mode.group();
                ui.separator();
                ui.label(RichText::new(group.label()).small().weak());
            }
            if ui.button(checked_label(mode.label(), self.settings.visualization == mode)).clicked() {
                self.set_visualization(mode);
            }
        }
        ui.separator();
        self.item(ui, Cmd::Visualization, "Next");
        ui.label(RichText::new("Shown for music and other files without video").small().weak());
    }

    fn video_frame_menu(&mut self, ui: &mut Ui) {
        for (mode, cmd, label) in FrameMode::ALL {
            let checked = self.video.frame == mode;
            self.check(ui, cmd, label, checked);
        }
        ui.separator();
        ui.menu_button("Override Aspect Ratio", |ui| {
            for (i, (label, _)) in ASPECTS.iter().enumerate() {
                if ui.button(checked_label(label, self.video.aspect == i)).clicked() {
                    self.set_aspect(i);
                }
            }
            ui.separator();
            self.item(ui, Cmd::AspectNext, "Next");
        });
        ui.menu_button("Pan & Scan", |ui| {
            self.item(ui, Cmd::PnsIncSize, "Zoom In");
            self.item(ui, Cmd::PnsDecSize, "Zoom Out");
            self.item(ui, Cmd::PnsIncWidth, "Wider");
            self.item(ui, Cmd::PnsDecWidth, "Narrower");
            self.item(ui, Cmd::PnsIncHeight, "Taller");
            self.item(ui, Cmd::PnsDecHeight, "Shorter");
            ui.separator();
            self.item(ui, Cmd::PnsLeft, "Move Left");
            self.item(ui, Cmd::PnsRight, "Move Right");
            self.item(ui, Cmd::PnsUp, "Move Up");
            self.item(ui, Cmd::PnsDown, "Move Down");
            self.item(ui, Cmd::PnsCenter, "Center");
            ui.separator();
            self.item(ui, Cmd::PnsReset, "Reset");
        });
        ui.menu_button("Rotate & Flip", |ui| {
            for degrees in [0, 90, 180, 270] {
                if ui.button(checked_label(&format!("{degrees}°"), self.video.rotation == degrees)).clicked() {
                    self.set_rotation(degrees);
                }
            }
            ui.separator();
            self.item(ui, Cmd::RotateCw, "Rotate Clockwise");
            self.item(ui, Cmd::RotateCcw, "Rotate Counter-Clockwise");
            let (flip, mirror) = (self.video.flip, self.video.mirror);
            self.check(ui, Cmd::FlipVertical, "Flip Vertically", flip);
            self.check(ui, Cmd::Mirror, "Mirror", mirror);
        });
    }

    fn play_menu(&mut self, ui: &mut Ui) {
        let playing = self.player.state() == State::Playing;
        self.item(ui, Cmd::PlayPause, if playing { "Pause" } else { "Play" });
        self.item(ui, Cmd::Stop, "Stop");
        self.item(ui, Cmd::FrameStep, "Frame Step");
        self.item(ui, Cmd::FrameBack, "Frame Step Back");
        ui.separator();
        self.item(ui, Cmd::GoTo, "Go To…");
        ui.menu_button("Jump", |ui| {
            let s = &self.settings;
            let (small, med, large) = (s.jump_small, s.jump_medium, s.jump_large);
            self.item(ui, Cmd::SeekFwdSmall, &format!("Forward {}", seconds_label(small)));
            self.item(ui, Cmd::SeekBackSmall, &format!("Backward {}", seconds_label(small)));
            self.item(ui, Cmd::SeekFwdMed, &format!("Forward {}", seconds_label(med)));
            self.item(ui, Cmd::SeekBackMed, &format!("Backward {}", seconds_label(med)));
            self.item(ui, Cmd::SeekFwdLarge, &format!("Forward {}", seconds_label(large)));
            self.item(ui, Cmd::SeekBackLarge, &format!("Backward {}", seconds_label(large)));
            self.item(ui, Cmd::SeekKeyFwd, "Forward (Keyframe)");
            self.item(ui, Cmd::SeekKeyBack, "Backward (Keyframe)");
            self.item(ui, Cmd::SeekStart, "To Beginning");
        });
        ui.menu_button("A-B Repeat", |ui| {
            let (a, b) = self.ab;
            self.item(ui, Cmd::AbMarkA, &format!("Set A{}", a.map(|t| format!("  ({})", format_time(t))).unwrap_or_default()));
            self.item(ui, Cmd::AbMarkB, &format!("Set B{}", b.map(|t| format!("  ({})", format_time(t))).unwrap_or_default()));
            self.item(ui, Cmd::AbCycle, "Set A / Set B / Clear");
            self.item(ui, Cmd::AbReset, "Clear");
        });
        ui.separator();
        ui.menu_button("Playback Rate", |ui| {
            self.item(ui, Cmd::RateInc, "Increase");
            self.item(ui, Cmd::RateDec, "Decrease");
            self.item(ui, Cmd::RateReset, "Reset");
            ui.separator();
            let media = self.has_media();
            for speed in SPEEDS {
                let label = checked_label(&format!("{speed}×"), (self.player.speed - speed).abs() < 1e-3);
                if ui.add_enabled(media, Button::new(label)).clicked() {
                    self.set_speed(speed);
                }
            }
            ui.separator();
            for (label, fps) in FPS_TARGETS {
                if ui.add_enabled(media && self.player.has_video(), Button::new(format!("Play at {label}"))).clicked() {
                    self.set_speed_for_fps(fps);
                }
            }
        });
        ui.separator();
        ui.menu_button("Audio", |ui| self.audio_menu(ui));
        ui.menu_button("Subtitles", |ui| self.subtitles_menu(ui));
        ui.menu_button("Video Track", |ui| self.tracks_menu(ui, "video"));
        ui.separator();
        ui.menu_button("Volume", |ui| {
            self.item(ui, Cmd::VolumeUp, "Up");
            self.item(ui, Cmd::VolumeDown, "Down");
            let muted = self.player.muted;
            self.check(ui, Cmd::Mute, "Mute", muted);
            ui.separator();
            let boost = self.player.boost;
            self.item(ui, Cmd::BoostInc, &format!("Boost Increase (now {}%)", boost.round()));
            self.item(ui, Cmd::BoostDec, "Boost Decrease");
            let normalize = self.settings.normalize;
            self.check(ui, Cmd::Normalize, "Normalize", normalize);
        });
        ui.menu_button("Repeat", |ui| {
            for (label, mode) in [("Off", LoopMode::Off), ("Repeat File", LoopMode::File), ("Repeat Playlist", LoopMode::Playlist)] {
                if ui.button(checked_label(label, self.player.loop_mode == mode)).clicked() {
                    self.set_loop(mode);
                }
            }
            ui.separator();
            self.item(ui, Cmd::RepeatCycle, "Cycle");
            let shuffle = self.playlist.shuffle;
            self.check(ui, Cmd::ShuffleToggle, "Shuffle", shuffle);
        });
        ui.menu_button("After Playback", |ui| {
            let current = self.after_once.unwrap_or(self.settings.after_playback);
            for action in AfterPlayback::ALL.into_iter().filter(|a| a.available()) {
                if action == AfterPlayback::MonitorOff {
                    ui.separator();
                }
                if ui.button(checked_label(action.label(), current == action)).clicked() {
                    self.after_once = Some(action);
                }
            }
            ui.separator();
            ui.label(RichText::new("Applies to this session; the default is in Options").small().weak());
        });
    }

    fn audio_menu(&mut self, ui: &mut Ui) {
        self.tracks_menu(ui, "audio");
        ui.separator();
        self.item(ui, Cmd::AudioNext, "Next Track");
        self.item(ui, Cmd::AudioPrev, "Previous Track");
        self.item(ui, Cmd::LoadAudio, "Load External Audio…");
        ui.separator();
        self.item(ui, Cmd::AudioDelayInc, &format!("Delay +10 ms (now {} ms)", (self.audio_delay * 1000.0).round()));
        self.item(ui, Cmd::AudioDelayDec, "Delay −10 ms");
        let shift = self.audio_shift;
        self.check(ui, Cmd::AudioShiftToggle, "Audio Time Shift", shift);
    }

    fn subtitles_menu(&mut self, ui: &mut Ui) {
        let visible = self.subs_visible;
        self.check(ui, Cmd::SubOnOff, "Show Subtitles", visible);
        ui.separator();
        self.tracks_menu(ui, "sub");
        ui.menu_button("Secondary Subtitles", |ui| {
            let tracks = self.player.tracks_of("sub");
            if ui.button(checked_label("Off", self.player.secondary_sub.is_none())).clicked() {
                self.player.select_secondary_sub(None);
            }
            for t in tracks {
                if ui.button(checked_label(&format!("{}. {}", t.id, t.label()), self.player.secondary_sub == Some(t.id))).clicked() {
                    self.player.select_secondary_sub(Some(t.id));
                }
            }
        });
        ui.separator();
        self.item(ui, Cmd::SubNext, "Next Track");
        self.item(ui, Cmd::SubPrev, "Previous Track");
        self.item(ui, Cmd::LoadSubtitles, "Load Subtitles…");
        ui.separator();
        self.item(ui, Cmd::SubPrevLine, "Go to Previous Line");
        self.item(ui, Cmd::SubNextLine, "Go to Next Line");
        self.item(ui, Cmd::SubDelayInc, &format!("Delay +100 ms (now {} ms)", (self.sub_delay * 1000.0).round()));
        self.item(ui, Cmd::SubDelayDec, "Delay −100 ms");
        self.item(ui, Cmd::SubSizeInc, "Bigger");
        self.item(ui, Cmd::SubSizeDec, "Smaller");
        self.item(ui, Cmd::SubPosUp, "Move Up");
        self.item(ui, Cmd::SubPosDown, "Move Down");
        let over = self.settings.sub_override_style;
        self.check(ui, Cmd::SubOverrideStyle, "Override Embedded Styles", over);
    }

    fn tracks_menu(&mut self, ui: &mut Ui, kind: &str) {
        let tracks = self.player.tracks_of(kind);
        if kind == "sub" && ui.button(checked_label("Off", !tracks.iter().any(|t| t.selected))).clicked() {
            self.select_track(kind, None);
        }
        if tracks.is_empty() && kind != "sub" {
            ui.add_enabled(false, Button::new("No Tracks"));
        }
        for track in tracks {
            if ui.button(checked_label(&format!("{}. {}", track.id, track.label()), track.selected)).clicked() {
                self.select_track(kind, Some(track.id));
            }
        }
    }

    fn navigate_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Cmd::Previous, "Previous");
        self.item(ui, Cmd::Next, "Next");
        self.item(ui, Cmd::PreviousFile, "Previous File");
        self.item(ui, Cmd::NextFile, "Next File");
        ui.separator();
        ui.menu_button("Chapters", |ui| {
            if self.player.chapters.is_empty() {
                ui.add_enabled(false, Button::new("No Chapters"));
            }
            for (i, chapter) in self.player.chapters.clone().iter().enumerate() {
                let label = format!("{}  {}", format_time(chapter.time), chapter.title);
                if ui.button(checked_label(&label, self.player.current_chapter == i as i64)).clicked() {
                    self.go_to_chapter(i);
                }
            }
        });
        ui.menu_button("Editions", |ui| {
            if self.player.editions.len() < 2 {
                ui.add_enabled(false, Button::new("No Editions"));
            }
            for edition in self.player.editions.clone() {
                if self.player.editions.len() < 2 {
                    break;
                }
                if ui.button(checked_label(&edition.title, self.player.current_edition == edition.id)).clicked() {
                    self.player.set_edition(edition.id);
                    self.show_osd(format!("Edition: {}", edition.title));
                }
            }
        });
    }

    fn favorites_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Cmd::AddFavorite, "Add to Favorites");
        self.item(ui, Cmd::OrganizeFavorites, "Organize Favorites…");
        if !self.settings.favorites.is_empty() {
            ui.separator();
        }
        for favorite in self.settings.favorites.clone() {
            if ui.button(&favorite.name).on_hover_text(&favorite.source).clicked() {
                self.open_favorite(&favorite);
            }
        }
        if !self.settings.favorite_channels.is_empty() {
            ui.separator();
            ui.menu_button("Channels", |ui| {
                for channel in self.settings.favorite_channels.clone() {
                    if ui.button(format!("★ {}", channel.title)).on_hover_text(&channel.source).clicked() {
                        self.open_favorite_channel(&channel);
                    }
                }
            });
        }
    }

    fn help_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Cmd::Shortcuts, "Keyboard Shortcuts");
        self.item(ui, Cmd::CommandLine, "Command Line Switches");
        ui.separator();
        self.item(ui, Cmd::About, "About ClassicPlayer");
    }

    fn context_menu(&mut self, ui: &mut Ui) {
        let playing = self.player.state() == State::Playing;
        self.item(ui, Cmd::PlayPause, if playing { "Pause" } else { "Play" });
        self.item(ui, Cmd::Stop, "Stop");
        ui.separator();
        ui.menu_button("File", |ui| self.file_menu(ui));
        ui.menu_button("Play", |ui| self.play_menu(ui));
        ui.menu_button("Navigate", |ui| self.navigate_menu(ui));
        ui.menu_button("Favorites", |ui| self.favorites_menu(ui));
        ui.menu_button("View", |ui| self.view_menu(ui));
        ui.separator();
        ui.menu_button("Audio", |ui| self.audio_menu(ui));
        ui.menu_button("Subtitles", |ui| self.subtitles_menu(ui));
        ui.menu_button("Video Frame", |ui| self.video_frame_menu(ui));
        ui.menu_button("Visualization", |ui| self.visualization_menu(ui));
        ui.separator();
        self.item(ui, Cmd::Properties, "Properties…");
        let fs_label = if self.fullscreen { "Exit Full Screen" } else { "Full Screen" };
        self.item(ui, Cmd::Fullscreen, fs_label);
        ui.menu_button("Help", |ui| self.help_menu(ui));
        self.item(ui, Cmd::Exit, "Exit");
    }

    // ------------------------------------------------------------------ seek bar & controls

    fn seek_bar(&mut self, ui: &mut Ui) {
        let (playing_at, duration) = self.timeline();
        let enabled = self.has_media() && duration > 0.0;
        let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), sense);
        let painter = ui.painter_at(rect);
        let track = rect.shrink2(Vec2::new(6.0, 6.0));
        painter.rect_filled(track, 3.0, Color32::from_gray(48));
        if !enabled {
            return;
        }
        let accent = ui.visuals().selection.bg_fill;
        let x_of = |t: f64| track.left() + track.width() * (t / duration).clamp(0.0, 1.0) as f32;
        let time_at = |x: f32| ((x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * duration;

        if let (Some(a), b) = self.ab {
            let b = b.unwrap_or(duration);
            let r = Rect::from_min_max(Pos2::new(x_of(a), rect.top() + 2.0), Pos2::new(x_of(b), rect.bottom() - 2.0));
            painter.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(230, 170, 40, 70));
        }
        let position = self.seek_drag.unwrap_or(playing_at);
        painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(x_of(position), track.max.y)), 3.0, accent);
        for chapter in self.player.chapters.iter().filter(|c| c.time > 0.5) {
            let x = x_of(chapter.time);
            painter.line_segment(
                [Pos2::new(x, track.top() - 3.0), Pos2::new(x, track.bottom() + 3.0)],
                egui::Stroke::new(1.5, Color32::from_gray(210)),
            );
        }
        let thumb = Pos2::new(x_of(position), track.center().y);
        painter.circle_filled(thumb, if response.hovered() || response.dragged() { 7.0 } else { 5.5 }, Color32::WHITE);

        if let Some(p) = response.interact_pointer_pos() {
            let t = time_at(p.x);
            if response.dragged() {
                if self.seek_drag.is_none_or(|old| (old - t).abs() > 0.05) {
                    self.seek_timeline(t, false);
                }
                self.seek_drag = Some(t);
            }
            if response.drag_stopped() || response.clicked() {
                self.seek_drag = None;
                self.seek_timeline(t, true);
            }
        }
        if let Some(p) = response.hover_pos() {
            let t = time_at(p.x);
            let chapter = self.player.chapters.iter().rev().find(|c| c.time <= t).map(|c| c.title.clone());
            let clock = self.archive.as_ref().map(|a| epg::clock(a.start + t as i64));
            response.on_hover_ui_at_pointer(|ui| {
                ui.label(RichText::new(format_time(t)).monospace());
                if let Some(clock) = clock {
                    ui.label(RichText::new(clock).small());
                }
                if let Some(c) = chapter {
                    ui.label(RichText::new(c).small());
                }
            });
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let tip = |app: &Self, text: &str, cmd: Cmd| {
            let key = app.keymap.label(cmd);
            if key.is_empty() { text.to_owned() } else { format!("{text} ({key})") }
        };
        let response = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // Fit the bar to the window: groups are dropped by priority and the volume slider
            // shrinks, so the right-aligned volume never overlaps the buttons.
            const BUTTON: f32 = 28.0; // icon + spacing
            const SEPARATOR: f32 = 8.0;
            const SLIDER_MIN: f32 = 44.0;
            const SLIDER_MAX: f32 = 90.0;
            let available = ui.available_width();
            let boost = self.player.boost > 0.0;
            let right_min = BUTTON + SLIDER_MIN + 8.0;
            let mut left = 3.0 * BUTTON;
            let mut fits = |width: f32| {
                let ok = left + width + right_min <= available;
                if ok {
                    left += width;
                }
                ok
            };
            let show_nav = fits(SEPARATOR + 4.0 * BUTTON);
            let show_tools = fits(SEPARATOR + 2.0 * BUTTON);
            let show_frame = fits(SEPARATOR + 2.0 * BUTTON);
            let show_boost = boost && fits(40.0);
            let slider_width = (available - left - BUTTON - 10.0).clamp(0.0, SLIDER_MAX);

            let state = self.player.state();
            let buttons = [
                (Glyph::Play, "Play", Cmd::PlayPause, state == State::Playing),
                (Glyph::Pause, "Pause", Cmd::PlayPause, state == State::Paused),
                (Glyph::Stop, "Stop", Cmd::Stop, state == State::Stopped),
            ];
            for (glyph, text, cmd, active) in buttons {
                if icon(ui, glyph, &tip(self, text, cmd), active) {
                    match glyph {
                        Glyph::Play if state == State::Playing => {}
                        Glyph::Pause if state != State::Playing => {}
                        _ => self.execute(&ctx, cmd),
                    }
                }
            }
            if show_nav {
                ui.separator();
                for (glyph, text, cmd) in [
                    (Glyph::Previous, "Previous", Cmd::Previous),
                    (Glyph::Rewind, "Jump Backward", Cmd::SeekBackMed),
                    (Glyph::Forward, "Jump Forward", Cmd::SeekFwdMed),
                    (Glyph::Next, "Next", Cmd::Next),
                ] {
                    if icon(ui, glyph, &tip(self, text, cmd), false) {
                        self.execute(&ctx, cmd);
                    }
                }
            }
            if show_frame {
                ui.separator();
                for (glyph, text, cmd) in
                    [(Glyph::StepBack, "Frame Step Back", Cmd::FrameBack), (Glyph::StepForward, "Frame Step", Cmd::FrameStep)]
                {
                    if icon(ui, glyph, &tip(self, text, cmd), false) {
                        self.execute(&ctx, cmd);
                    }
                }
            }
            if show_tools {
                ui.separator();
                let playlist = self.settings.show_playlist;
                if icon(ui, Glyph::Playlist, &tip(self, "Playlist", Cmd::TogglePlaylist), playlist) {
                    self.execute(&ctx, Cmd::TogglePlaylist);
                }
                let pinned = self.settings.on_top == OnTop::Always;
                if icon(ui, Glyph::Pin(pinned), &tip(self, "Always on Top", Cmd::OnTopAlways), pinned) {
                    self.execute(&ctx, Cmd::OnTopAlways);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if show_boost {
                    ui.label(RichText::new(format!("+{}%", self.player.boost.round())).small().weak())
                        .on_hover_text("Volume boost");
                }
                if slider_width >= SLIDER_MIN {
                    ui.spacing_mut().slider_width = slider_width;
                    let mut volume = self.player.volume;
                    let slider = ui.add(Slider::new(&mut volume, 0.0..=1.0).show_value(false));
                    if slider.on_hover_text(format!("Volume {}%", (self.player.volume * 100.0).round())).changed() {
                        self.set_volume(volume, false);
                    }
                }
                let speaker = if self.player.muted || self.player.volume == 0.0 {
                    Glyph::Speaker(0)
                } else {
                    Glyph::Speaker(1 + (self.player.volume * 2.99) as u8)
                };
                if icon(ui, speaker, &tip(self, "Mute", Cmd::Mute), false) {
                    self.toggle_mute();
                }
            });
        });
        if !self.fullscreen {
            self.controls_height = response.response.rect.height() + 30.0;
        }
    }

    fn status_text(&self) -> String {
        let mut status = match self.player.state() {
            State::Idle => format!("Ready — drop files here or press {}", self.keymap.label(Cmd::OpenFile)),
            State::Stopped => "Stopped".into(),
            State::Paused => "Paused".into(),
            State::Playing if self.player.buffering => "Buffering…".into(),
            State::Playing => "Playing".into(),
        };
        if let Some(over) = &self.status_override {
            if self.player.state() != State::Playing {
                status = over.clone();
            }
        }
        if (self.player.speed - 1.0).abs() > 1e-3 {
            status.push_str(&format!("   [{}×]", (self.player.speed * 1000.0).round() / 1000.0));
        }
        match self.player.loop_mode {
            LoopMode::File => status.push_str("   [Repeat File]"),
            LoopMode::Playlist => status.push_str("   [Repeat Playlist]"),
            LoopMode::Off => {}
        }
        if self.playlist.shuffle {
            status.push_str("   [Shuffle]");
        }
        if self.ab.0.is_some() || self.ab.1.is_some() {
            status.push_str("   [A-B]");
        }
        if let Some(chapter) = self.player.current_chapter_title() {
            status.push_str(&format!("   •   {chapter}"));
        }
        status
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add(Label::new(RichText::new(self.status_text()).small().weak()).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (position, duration) = self.timeline();
                let t = self.seek_drag.unwrap_or(position);
                let text = if !self.has_media() {
                    "--:--:-- / --:--:--".to_string()
                } else if duration <= 0.0 {
                    format_time(t)
                } else if self.settings.show_remaining {
                    format!("- {} / {}", format_time(duration - t), format_time(duration))
                } else {
                    format!("{} / {}", format_time(t), format_time(duration))
                };
                let label = ui.add(Label::new(RichText::new(text).small().monospace()).sense(Sense::click()));
                if label.on_hover_text("Click: elapsed / remaining").clicked() {
                    self.settings.show_remaining = !self.settings.show_remaining;
                    self.settings.save();
                }
                if self.has_media() {
                    let tracks = self.player.tracks_of("audio").len();
                    let subs = self.player.tracks_of("sub").len();
                    let mut info = Vec::new();
                    if tracks > 1 {
                        info.push(format!("{tracks} audio"));
                    }
                    if subs > 0 {
                        info.push(format!("{subs} subs"));
                    }
                    if !info.is_empty() {
                        ui.label(RichText::new(info.join(" · ")).small().weak());
                    }
                }
            });
        });
    }

    fn info_bar(&mut self, ui: &mut Ui) {
        if self.info_cache.0.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            let mut rows = Vec::new();
            if let Some(source) = &self.player.source {
                match (&self.archive, self.playlist.meta_of(source).and_then(|m| m.title.clone())) {
                    (Some(_), _) => rows.push(("Archive", self.source_title().unwrap_or_default())),
                    (None, Some(title)) => {
                        rows.push(("Channel", title));
                        if let Some(p) = self.playlist.current.and_then(|i| self.programme_now(i)) {
                            rows.push(("Now", format!("{}–{} {}", epg::clock(p.start), epg::clock(p.stop), p.title)));
                        }
                    }
                    (None, None) => rows.push(("File", media::display_name(source))),
                }
                rows.extend(self.player.info());
                if self.player.duration > 0.0 {
                    rows.push(("Duration", format_time(self.player.duration)));
                }
            }
            self.info_cache = (Some(Instant::now()), rows);
        }
        key_value_grid(ui, "info-grid", &self.info_cache.1, "No file loaded");
        ui.ctx().request_repaint_after(Duration::from_secs(2));
    }

    fn stats_bar(&mut self, ui: &mut Ui) {
        if self.stats_cache.0.is_none_or(|t| t.elapsed() > Duration::from_millis(1000)) {
            let rows = if self.has_media() { self.player.stats() } else { Vec::new() };
            self.stats_cache = (Some(Instant::now()), rows);
        }
        key_value_grid(ui, "stats-grid", &self.stats_cache.1, "No statistics");
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    // ------------------------------------------------------------------ playlist panel

    fn playlist_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Playlist");
            ui.label(RichText::new(format!("{}", self.playlist.len())).small().weak());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("⋯", |ui| {
                    if ui.button("Add Files…").clicked() {
                        self.open_files_dialog(true);
                    }
                    if ui.button("Add Folder…").clicked() {
                        self.open_folder_dialog(true);
                    }
                    ui.separator();
                    if ui.button("Open Playlist…").clicked() {
                        self.open_playlist_dialog();
                    }
                    if ui.button("Open Playlist URL (IPTV)…").clicked() {
                        self.dialogs.url = Some(String::new());
                    }
                    if ui.add_enabled(!self.playlist.is_empty(), Button::new("Save Playlist…")).clicked() {
                        self.save_playlist_dialog();
                    }
                    ui.separator();
                    if ui.button("Sort by Name").clicked() {
                        self.playlist.sort_by_name();
                    }
                    if ui.button("Sort by Path").clicked() {
                        self.playlist.sort_by_path();
                    }
                    if ui.button("Randomize").clicked() {
                        self.playlist.randomize();
                    }
                    if ui.button("Restore Original Order").clicked() {
                        self.playlist.restore_order();
                    }
                    let shuffle = self.playlist.shuffle;
                    self.check(ui, Cmd::ShuffleToggle, "Shuffle", shuffle);
                    ui.separator();
                    let auto = self.settings.auto_add_folder;
                    if ui.button(checked_label("Auto-add Files from Folder", auto)).clicked() {
                        self.settings.auto_add_folder = !auto;
                        self.settings.save();
                    }
                    ui.separator();
                    if ui.button("Clear").clicked() {
                        self.playlist.clear();
                        self.playlist_selection = None;
                        self.close_media();
                    }
                });
                if ui.small_button("+").on_hover_text("Add files (⇧ while dropping also appends)").clicked() {
                    self.open_files_dialog(true);
                }
            });
        });
        ui.separator();

        enum Action {
            Play(usize),
            Remove(usize),
            Move(usize, bool),
            Reveal(usize),
            Favorite(usize),
            Guide(usize),
        }
        let mut action = None;
        // Search, IPTV groups and favorite channels, once the list is long enough to need them.
        let has_groups = !self.playlist.groups.is_empty();
        let iptv = self.is_iptv();
        if has_groups || iptv || self.playlist.len() > 30 || !self.playlist_filter.is_empty() {
            ui.horizontal(|ui| {
                if has_groups || iptv {
                    let label = if self.playlist_favorites {
                        "★ Favorites".to_owned()
                    } else {
                        self.playlist_group.clone().unwrap_or_else(|| "All channels".into())
                    };
                    egui::ComboBox::from_id_salt("playlist-group")
                        .selected_text(label)
                        .width(ui.available_width().min(140.0))
                        .truncate()
                        .show_ui(ui, |ui| {
                            let all = !self.playlist_favorites && self.playlist_group.is_none();
                            if ui.selectable_label(all, "All channels").clicked() {
                                self.playlist_favorites = false;
                                self.playlist_group = None;
                            }
                            if ui.selectable_label(self.playlist_favorites, "★ Favorites").clicked() {
                                self.playlist_favorites = true;
                                self.playlist_group = None;
                            }
                            if has_groups {
                                ui.separator();
                            }
                            for group in &self.playlist.groups {
                                let selected = !self.playlist_favorites && self.playlist_group.as_ref() == Some(group);
                                if ui.selectable_label(selected, group).clicked() {
                                    self.playlist_favorites = false;
                                    self.playlist_group = Some(group.clone());
                                }
                            }
                        });
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.playlist_filter)
                        .hint_text("Search")
                        .desired_width(ui.available_width()),
                );
            });
            if self.playlist_group.as_ref().is_some_and(|g| !self.playlist.groups.contains(g)) {
                self.playlist_group = None;
            }
        }
        // Rows shown: indices into the playlist, cached until the list, search, group or favorites change.
        let key = (
            self.playlist.revision,
            self.playlist_filter.clone(),
            self.playlist_group.clone(),
            self.playlist_favorites,
            self.favorites_revision,
        );
        if self.playlist_view.0 != key {
            let needle = self.playlist_filter.trim().to_lowercase();
            let group = self.playlist_group.as_deref();
            let rows = (0..self.playlist.len())
                .filter(|&i| group.is_none() || self.playlist.group_of(i) == group)
                .filter(|&i| !self.playlist_favorites || self.is_favorite_channel(&self.playlist.items[i]))
                .filter(|&i| needle.is_empty() || self.playlist.title(&self.playlist.items[i]).to_lowercase().contains(&needle))
                .collect();
            self.playlist_view = (key, rows);
        }
        let rows = std::mem::take(&mut self.playlist_view.1);

        let scroll = std::mem::take(&mut self.scroll_playlist);
        let current = self.playlist.current;
        let selection = self.playlist_selection;
        let row_height = ui.spacing().interact_size.y;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if scroll {
            if let Some(pos) = current.and_then(|c| rows.iter().position(|&i| i == c)) {
                let spacing = ui.spacing().item_spacing.y;
                let offset = pos as f32 * (row_height + spacing) - ui.available_height() / 2.0;
                area = area.vertical_scroll_offset(offset.max(0.0));
            }
        }
        area.show_rows(ui, row_height, rows.len(), |ui, range| {
            for &i in &rows[range] {
                let source = &self.playlist.items[i];
                let is_current = current == Some(i);
                let title = self.playlist.title(source);
                let favorite = iptv && self.is_favorite_channel(source);
                let text = format!(
                    "{}{}. {}{}",
                    if is_current { "▶ " } else { "" },
                    i + 1,
                    if favorite { "★ " } else { "" },
                    title
                );
                let mut rich = RichText::new(text);
                if is_current {
                    rich = rich.strong();
                }
                let button = Button::selectable(selection == Some(i) || is_current && selection.is_none(), rich)
                    .truncate()
                    .min_size(egui::vec2(0.0, row_height));
                let response = ui.add(button);
                let response = if iptv {
                    let mut tip = title.clone();
                    if let Some(group) = self.playlist.meta_of(source).and_then(|m| m.group.as_deref()) {
                        tip.push_str(&format!("\n{group}"));
                    }
                    if let Some(p) = self.programme_now(i) {
                        tip.push_str(&format!("\n\nNow: {}–{} {}", epg::clock(p.start), epg::clock(p.stop), p.title));
                    }
                    response.on_hover_text(tip)
                } else {
                    response.on_hover_text(source)
                };
                if response.clicked() {
                    self.playlist_selection = Some(i);
                }
                if response.double_clicked() {
                    action = Some(Action::Play(i));
                }
                response.context_menu(|ui| {
                    if ui.button("Play").clicked() {
                        action = Some(Action::Play(i));
                    }
                    if ui.button("Move Up").clicked() {
                        action = Some(Action::Move(i, true));
                    }
                    if ui.button("Move Down").clicked() {
                        action = Some(Action::Move(i, false));
                    }
                    if !media::is_url(source) {
                        let label = if cfg!(target_os = "macos") { "Show in Finder" } else { "Open File Location" };
                        if ui.button(label).clicked() {
                            action = Some(Action::Reveal(i));
                        }
                    }
                    if ui.button("Copy Path").clicked() {
                        ui.ctx().copy_text(source.clone());
                    }
                    if iptv {
                        ui.separator();
                        let label = if favorite { "Remove from Favorite Channels" } else { "Add to Favorite Channels" };
                        if ui.button(label).clicked() {
                            action = Some(Action::Favorite(i));
                        }
                        if ui.button("Program Guide").clicked() {
                            action = Some(Action::Guide(i));
                        }
                    }
                    ui.separator();
                    if ui.button("Remove").clicked() {
                        action = Some(Action::Remove(i));
                    }
                });
            }
        });
        self.playlist_view.1 = rows;

        // Keyboard inside the playlist: Delete removes, Enter plays, ⌥↑/⌥↓ reorder.
        if ui.ui_contains_pointer() && !ui.ctx().egui_wants_keyboard_input() {
            if let Some(i) = self.playlist_selection {
                ui.input(|input| {
                    if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) && !input.modifiers.command {
                        action = Some(Action::Remove(i));
                    }
                });
            }
        }

        match action {
            Some(Action::Play(i)) => {
                self.playlist_selection = Some(i);
                self.play_index(i);
            }
            Some(Action::Remove(i)) => {
                let was_current = self.playlist.current == Some(i);
                self.playlist.remove(i);
                self.playlist_selection = None;
                if was_current {
                    self.close_media();
                }
            }
            Some(Action::Move(i, up)) => self.playlist_selection = self.playlist.move_item(i, up),
            Some(Action::Reveal(i)) => crate::system::reveal(&self.playlist.items[i]),
            Some(Action::Favorite(i)) => {
                let source = self.playlist.items[i].clone();
                self.toggle_favorite_channel(&source);
            }
            Some(Action::Guide(i)) => {
                self.playlist_selection = Some(i);
                self.settings.show_guide = true;
                self.settings.save();
            }
            None => {}
        }
    }

    // ------------------------------------------------------------------ program guide panel

    fn guide_ui(&mut self, ui: &mut Ui) {
        let index = self.playlist_selection.filter(|&i| i < self.playlist.len()).or(self.playlist.current);
        let Some(index) = index else {
            ui.weak("Choose a channel in the playlist");
            return;
        };
        if self.guide_channel != Some(index) {
            self.guide_channel = Some(index);
            self.guide_day = 0;
            self.guide_scroll = true;
        }
        let source = self.playlist.items[index].clone();
        let (meta, origin) = self.channel_meta(&source);
        let now = epg::now();
        let live = self.playlist.current == Some(index) && self.archive.is_none() && self.has_media();

        ui.horizontal(|ui| {
            let favorite = self.is_favorite_channel(&source);
            let star = ui
                .add(Button::new(if favorite { "★" } else { "☆" }).frame(false))
                .on_hover_text(if favorite { "Remove from favorite channels" } else { "Add to favorite channels" });
            if star.clicked() {
                self.toggle_favorite_channel(&source);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = Button::new(RichText::new("● Live").color(if live { Color32::from_rgb(230, 70, 60) } else { Color32::GRAY }));
                if ui.add_enabled(!live, button).on_hover_text("Watch the channel live").clicked() {
                    self.play_index(index);
                }
                ui.add(Label::new(RichText::new(self.playlist.title(&source)).strong()).truncate());
            });
        });
        let days = epg::archive_days(&meta);
        ui.horizontal(|ui| {
            let mode = meta.catchup.as_deref().unwrap_or("");
            let note = match origin {
                _ if days == 0 => "No archive".to_owned(),
                Some(crate::app::ArchiveOrigin::Guessed) => format!("Archive: {days} days ({mode}, guessed)"),
                Some(crate::app::ArchiveOrigin::Manual) => format!("Archive: {days} days ({mode}, set here)"),
                _ => format!("Archive: {days} days ({mode})"),
            };
            ui.label(RichText::new(note).small().weak());
            if let Some(host) = epg::host(&source) {
                ui.menu_button(RichText::new("⚙").small(), |ui| self.archive_menu(ui, &host, days));
            }
        });
        ui.separator();

        let Some(programmes) = self.programmes(index).map(<[_]>::to_vec) else {
            if self.guide_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading program guide…");
                });
            } else {
                let text = match (&self.guide_error, &self.guide) {
                    (Some(e), _) => format!("No program guide: {e}"),
                    (None, Some(_)) => "The program guide has nothing for this channel.".into(),
                    (None, None) => "This playlist names no program guide.".into(),
                };
                ui.label(RichText::new(text).weak());
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Program guide (XMLTV) address:").small());
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.settings.epg_url)
                    .hint_text("https://…/guide.xml.gz")
                    .desired_width(ui.available_width()),
            );
            // The address is kept in the settings and used for every IPTV playlist.
            if field.changed() {
                self.settings.save();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.add_enabled(!self.guide_loading, Button::new("Load Guide")).clicked() || enter {
                self.settings.save();
                self.load_guide();
            }
            return;
        };

        // Days the guide covers.
        let today = epg::day_start(0);
        let day_of = |t: i64| (t - today).div_euclid(86_400);
        let first = programmes.first().map_or(0, |p| day_of(p.start)).min(0);
        let last = programmes.last().map_or(0, |p| day_of(p.start)).max(0);
        self.guide_day = self.guide_day.clamp(first, last);
        ui.horizontal(|ui| {
            if ui.add_enabled(self.guide_day > first, Button::new("◀")).clicked() {
                self.guide_day -= 1;
            }
            if ui.add_enabled(self.guide_day < last, Button::new("▶")).clicked() {
                self.guide_day += 1;
            }
            let today_button = ui.add_enabled(self.guide_day != 0, Button::new("Now"));
            if today_button.clicked() {
                self.guide_day = 0;
                self.guide_scroll = true;
            }
            ui.label(epg::day_label(self.guide_day));
        });
        let (from, to) = (epg::day_start(self.guide_day), epg::day_start(self.guide_day + 1));
        let day: Vec<epg::Programme> =
            programmes.iter().filter(|p| p.stop > from && p.start < to).cloned().collect();
        let scroll = std::mem::take(&mut self.guide_scroll) && self.guide_day == 0;
        let row_height = ui.spacing().interact_size.y;
        let accent = ui.visuals().selection.bg_fill;

        enum Pick {
            Live,
            Archive(epg::Programme),
        }
        let mut pick = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if day.is_empty() {
                ui.weak("No programmes this day");
            }
            for p in &day {
                let on_air = p.is_on(now);
                let archived = epg::in_archive(&meta, p, now);
                let playing = self.archive.as_ref().is_some_and(|a| a.index == index && a.start == p.start)
                    || on_air && live;
                let mut text = RichText::new(format!("{}  {}", epg::clock(p.start), p.title));
                if on_air {
                    text = text.strong();
                } else if p.start > now || !archived {
                    text = text.weak();
                }
                let response = ui.add(Button::selectable(playing, text).truncate().min_size(egui::vec2(ui.available_width(), row_height)));
                if on_air {
                    // How far the programme on air has got.
                    let done = ((now - p.start) as f32 / (p.stop - p.start).max(1) as f32).clamp(0.0, 1.0);
                    let r = response.rect;
                    let bar = Rect::from_min_size(Pos2::new(r.left(), r.bottom() - 2.0), Vec2::new(r.width() * done, 2.0));
                    ui.painter().rect_filled(bar, 0.0, accent);
                }
                if on_air && scroll {
                    response.scroll_to_me(Some(Align::Center));
                }
                let hint = if on_air {
                    if archived { "Click: live · right-click: from the beginning" } else { "Click: live" }
                } else if p.start > now {
                    "Not on air yet"
                } else if archived {
                    "Click: watch from the archive"
                } else {
                    "Not in the archive"
                };
                let mut tip = format!("{}–{}  {}", epg::clock(p.start), epg::clock(p.stop), p.title);
                if let Some(desc) = &p.desc {
                    tip.push_str(&format!("\n\n{desc}"));
                }
                tip.push_str(&format!("\n\n{hint}"));
                let response = response.on_hover_text(tip);
                if response.clicked() {
                    if on_air {
                        pick = Some(Pick::Live);
                    } else if archived {
                        pick = Some(Pick::Archive(p.clone()));
                    }
                }
                if archived {
                    response.context_menu(|ui| {
                        let label = if on_air { "Watch from the Beginning" } else { "Watch from the Archive" };
                        if ui.button(label).clicked() {
                            pick = Some(Pick::Archive(p.clone()));
                        }
                        if on_air && ui.button("Watch Live").clicked() {
                            pick = Some(Pick::Live);
                        }
                    });
                }
            }
        });
        match pick {
            Some(Pick::Live) => self.play_index(index),
            Some(Pick::Archive(p)) => self.play_archive(index, p.start, p.stop, &p.title, 0.0),
            None => {}
        }
        if self.guide_day == 0 {
            ui.ctx().request_repaint_after(Duration::from_secs(30));
        }
    }

    /// Archive mode for a provider's server, when its playlist does not say (or says wrong).
    fn archive_menu(&mut self, ui: &mut Ui, host: &str, days: i64) {
        ui.label(RichText::new(format!("Archive on {host}")).strong());
        let current = self.settings.archive_modes.get(host).map(|a| a.mode.clone());
        let mut choice: Option<Option<&str>> = None;
        if ui.selectable_label(current.is_none(), "Automatic (playlist or address)").clicked() {
            choice = Some(None);
        }
        for (mode, label) in [
            ("flussonic", "Flussonic (…/archive-start-duration.m3u8)"),
            ("shift", "Shift (?utc=…&lutc=…)"),
            ("xc", "Xtream Codes (/timeshift/…)"),
            ("off", "No archive"),
        ] {
            if ui.selectable_label(current.as_deref() == Some(mode), label).clicked() {
                choice = Some(Some(mode));
            }
        }
        if let Some(choice) = choice {
            match choice {
                None => {
                    self.settings.archive_modes.remove(host);
                }
                Some(mode) => {
                    let days = self.settings.archive_modes.get(host).map_or(days.max(1) as u32, |a| a.days);
                    self.settings.archive_modes.insert(
                        host.to_owned(),
                        crate::settings::ArchiveSetting { mode: mode.to_owned(), days: days.max(1) },
                    );
                }
            }
            self.settings.save();
        }
        if let Some(setting) = self.settings.archive_modes.get_mut(host) {
            if setting.mode != "off" {
                ui.separator();
                let changed = ui
                    .add(egui::Slider::new(&mut setting.days, 1..=14).text("days back"))
                    .changed();
                if changed {
                    self.settings.save();
                }
            }
        }
    }

    // ------------------------------------------------------------------ video area

    fn video_area(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) -> Rect {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        self.follow_video_area(ui.ctx(), rect);

        if self.has_media() && self.player.has_video() {
            self.paint_video(ui, rect, frame);
        } else if self.has_media() {
            let source = self.player.source.as_deref().unwrap_or_default();
            let name = self.source_title().unwrap_or_default();
            let name = if media::is_audio_only(source) { format!("♪  {name}") } else { name };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, egui::FontId::proportional(18.0),
                              Color32::from_gray(150));
        } else {
            let text = format!("ClassicPlayer\n\nDrop files or folders here, or press {}", self.keymap.label(Cmd::OpenFile));
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0),
                              Color32::from_gray(140));
        }

        let ctx = ui.ctx().clone();
        // Click acts immediately; the second click of a double click undoes it and toggles full screen.
        if self.fullscreen_settling() {
            // A stray click from the full screen transition.
        } else if response.double_clicked() {
            if self.has_media() {
                self.player.toggle_pause();
                self.toggle_fullscreen(&ctx);
            } else {
                self.open_files_dialog(false);
            }
        } else if response.clicked() && self.has_media() {
            self.player.toggle_pause();
        }
        if response.middle_clicked() {
            self.toggle_mute();
        }
        if response.drag_started_by(egui::PointerButton::Primary) && !self.fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if response.hovered() {
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.set_volume(self.player.volume + scroll as f64 * 0.002, true);
            }
            if self.fullscreen && ctx.input(|i| i.pointer.time_since_last_movement()) > 2.5 {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        }
        response.context_menu(|ui| self.context_menu(ui));

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(160));
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Drop to play  (⇧ — add to playlist)",
                              egui::FontId::proportional(20.0), Color32::WHITE);
        }
        rect
    }

    /// Keeps the visualization built for the video area's shape: after a resize, the graph is
    /// rebuilt once the size has stayed put for a moment (rebuilding restarts the audio chain).
    fn follow_video_area(&mut self, ctx: &egui::Context, rect: Rect) {
        let ppp = ctx.pixels_per_point();
        let area = (rect.width() * ppp, rect.height() * ppp);
        self.vis_area = Some(area);
        if std::mem::take(&mut self.vis_deferred) {
            self.apply_visualization();
            return;
        }
        let (Some(current), true) = (self.vis_size, self.visualizing) else {
            self.vis_pending = None;
            return;
        };
        let wanted = self.settings.visualization.size_for(area);
        let aspect = |(w, h): (u32, u32)| w as f32 / h as f32;
        let area = |(w, h): (u32, u32)| (w * h) as f32;
        let changed = (aspect(wanted) / aspect(current) - 1.0).abs() > 0.02
            || (area(wanted) / area(current) - 1.0).abs() > 0.15;
        if !changed {
            self.vis_pending = None;
            return;
        }
        let now = Instant::now();
        let due = match self.vis_pending {
            Some((size, due)) if size == wanted => due,
            _ => now + Duration::from_millis(350),
        };
        self.vis_pending = Some((wanted, due));
        if now >= due {
            self.apply_visualization();
        } else {
            ctx.request_repaint_after(due - now);
        }
    }

    fn paint_video(&mut self, ui: &mut Ui, rect: Rect, frame: &mut eframe::Frame) {
        use eframe::glow::HasContext;
        let Some(render) = self.render.clone() else { return };
        let surface = self.surface.clone();
        let effect = if self.visualizing { self.settings.visualization.effect() } else { None };
        // Paused: the effect holds its last picture instead of animating on every repaint.
        let paused = self.player.state() != State::Playing;
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            let viewport = info.viewport_in_pixels();
            let (w, h) = (viewport.width_px.max(1), viewport.height_px.max(1));
            let gl = painter.gl();
            let Ok(mut surface) = surface.lock() else { return };
            unsafe {
                let previous = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
                if surface.size != (w, h) {
                    gl.bind_texture(glow::TEXTURE_2D, Some(surface.texture));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA,
                                    glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                    gl.bind_texture(glow::TEXTURE_2D, None);
                    surface.size = (w, h);
                }
                let output = surface.fbo;
                // WMP-style effects: mpv draws the seed, the feedback pass draws the picture.
                let feedback = effect.and_then(|e| surface.feedback.get(gl).map(|f| (e, f)));
                match feedback.and_then(|(e, f)| f.seed_framebuffer(gl, w, h).map(|seed| (e, f, seed))) {
                    Some((effect, feedback, _)) if paused => feedback.hold(gl, effect, output),
                    Some((effect, feedback, seed)) => {
                        render.render(seed.0.get() as i32, w, h, false);
                        feedback.run(gl, effect, output);
                    }
                    None => render.render(output.0.get() as i32, w, h, false),
                }
                gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer_from_id(previous));
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(callback) });
        let native = self.native_texture;
        let texture_id = *self.texture_id.get_or_insert_with(|| frame.register_native_glow_texture(native));
        ui.painter().image(texture_id, rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }

    fn osd_ui(&mut self, ctx: &egui::Context, video: Rect) {
        let Some((text, since)) = &self.osd else { return };
        if since.elapsed() > Duration::from_millis(1800) {
            self.osd = None;
            return;
        }
        egui::Area::new(egui::Id::unique("osd"))
            .fixed_pos(video.min + Vec2::new(12.0, 12.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(Color32::from_black_alpha(160))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        // One line: the area would otherwise wrap to the width of an earlier, shorter message.
                        ui.add(egui::Label::new(RichText::new(text).color(Color32::WHITE).strong().size(15.0)).extend())
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

pub(crate) fn checked_label(text: &str, checked: bool) -> String {
    format!("{} {}", if checked { "✔" } else { "   " }, text)
}

fn seconds_label(seconds: f64) -> String {
    if seconds >= 60.0 && seconds % 60.0 == 0.0 {
        format!("{} min", seconds / 60.0)
    } else {
        format!("{seconds} s")
    }
}

fn key_value_grid(ui: &mut Ui, id: &str, rows: &[(&'static str, String)], empty: &str) {
    if rows.is_empty() {
        ui.label(RichText::new(empty).small().weak());
        return;
    }
    egui::Grid::new(id).num_columns(2).spacing([12.0, 1.0]).show(ui, |ui| {
        for (label, value) in rows {
            ui.label(RichText::new(*label).small().weak());
            ui.add(Label::new(RichText::new(value).small()).truncate());
            ui.end_row();
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Rewind,
    Forward,
    StepBack,
    StepForward,
    Playlist,
    /// Always on Top; `true` when pinned.
    Pin(bool),
    /// 0 = muted, 1..=3 = number of sound waves.
    Speaker(u8),
}

/// Transport-bar button drawn with vector shapes, so it never depends on font coverage.
fn icon(ui: &mut Ui, glyph: Glyph, tip: &str, active: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
    let visuals = ui.style().interact(&response);
    if active {
        ui.painter().rect_filled(rect.shrink(1.0), 4.0, ui.visuals().selection.bg_fill.gamma_multiply(0.5));
    } else if response.hovered() {
        ui.painter().rect_filled(rect.shrink(1.0), 4.0, visuals.weak_bg_fill);
    }
    let color = if response.hovered() || active { Color32::WHITE } else { Color32::from_gray(200) };
    paint_glyph(ui.painter(), rect.center(), glyph, color);
    response.on_hover_text(tip).clicked()
}

fn paint_glyph(painter: &egui::Painter, c: Pos2, glyph: Glyph, color: Color32) {
    use egui::{Shape, Stroke, epaint::PathShape};
    let tri = |pts: [Pos2; 3]| Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE);
    let right = |x: f32, w: f32, h: f32| tri([Pos2::new(x, c.y - h), Pos2::new(x + w, c.y), Pos2::new(x, c.y + h)]);
    let left = |x: f32, w: f32, h: f32| tri([Pos2::new(x + w, c.y - h), Pos2::new(x, c.y), Pos2::new(x + w, c.y + h)]);
    let bar = |x: f32, w: f32, h: f32| {
        Shape::rect_filled(Rect::from_min_max(Pos2::new(x, c.y - h), Pos2::new(x + w, c.y + h)), 0.0, color)
    };
    let shapes: Vec<Shape> = match glyph {
        Glyph::Play => vec![right(c.x - 4.5, 10.0, 6.0)],
        Glyph::Pause => vec![bar(c.x - 5.0, 3.5, 6.0), bar(c.x + 1.5, 3.5, 6.0)],
        Glyph::Stop => vec![bar(c.x - 5.5, 11.0, 5.5)],
        Glyph::Previous => vec![bar(c.x - 6.0, 2.0, 5.5), left(c.x - 4.0, 5.0, 5.5), left(c.x + 1.0, 5.0, 5.5)],
        Glyph::Next => vec![right(c.x - 6.0, 5.0, 5.5), right(c.x - 1.0, 5.0, 5.5), bar(c.x + 4.0, 2.0, 5.5)],
        Glyph::Rewind => vec![left(c.x - 7.0, 7.0, 5.5), left(c.x, 7.0, 5.5)],
        Glyph::Forward => vec![right(c.x - 7.0, 7.0, 5.5), right(c.x, 7.0, 5.5)],
        Glyph::StepBack => vec![left(c.x - 5.0, 7.0, 5.5), bar(c.x + 3.0, 2.0, 5.5)],
        Glyph::StepForward => vec![bar(c.x - 5.0, 2.0, 5.5), right(c.x - 2.0, 7.0, 5.5)],
        Glyph::Playlist => (0..3)
            .map(|i| {
                let y = c.y + (i as f32 - 1.0) * 4.0;
                Shape::rect_filled(Rect::from_min_max(Pos2::new(c.x - 6.0, y - 0.9), Pos2::new(c.x + 6.0, y + 0.9)), 0.0, color)
            })
            .collect(),
        Glyph::Pin(pinned) => {
            // Push pin, tilted when off and upright when pinned.
            let (dx, dy) = if pinned { (0.0, 1.0) } else { (0.55, 0.85) };
            let axis = Vec2::new(dx, dy);
            let side = Vec2::new(axis.y, -axis.x);
            let head = c - axis * 4.0;
            let stroke = Stroke::new(1.6, color);
            vec![
                Shape::convex_polygon(
                    vec![head - axis * 3.0 - side * 2.5, head - axis * 3.0 + side * 2.5,
                         head + axis * 1.5 + side * 2.0, head + axis * 1.5 - side * 2.0],
                    color,
                    Stroke::NONE,
                ),
                Shape::line_segment([head + axis * 1.5 - side * 4.5, head + axis * 1.5 + side * 4.5], stroke),
                Shape::line_segment([head + axis * 1.5, head + axis * 8.5], Stroke::new(1.2, color)),
            ]
        }
        Glyph::Speaker(level) => {
            let x = c.x - 7.0;
            let mut v = vec![
                bar(x, 3.0, 2.5),
                Shape::convex_polygon(
                    vec![Pos2::new(x + 3.0, c.y - 2.5), Pos2::new(x + 7.5, c.y - 6.0),
                         Pos2::new(x + 7.5, c.y + 6.0), Pos2::new(x + 3.0, c.y + 2.5)],
                    color,
                    Stroke::NONE,
                ),
            ];
            let stroke = Stroke::new(1.4, color);
            if level == 0 {
                let o = Pos2::new(x + 12.0, c.y);
                v.push(Shape::line_segment([o + Vec2::new(-2.5, -2.5), o + Vec2::new(2.5, 2.5)], stroke));
                v.push(Shape::line_segment([o + Vec2::new(-2.5, 2.5), o + Vec2::new(2.5, -2.5)], stroke));
            }
            for wave in 1..=level.min(3) {
                let r = 2.5 + wave as f32 * 2.5;
                let points: Vec<Pos2> = (0..=8)
                    .map(|i| {
                        let a = -0.8 + 1.6 * i as f32 / 8.0;
                        Pos2::new(x + 7.5 + r * a.cos(), c.y + r * a.sin())
                    })
                    .collect();
                v.push(Shape::Path(PathShape::line(points, stroke)));
            }
            v
        }
    };
    painter.extend(shapes);
}
