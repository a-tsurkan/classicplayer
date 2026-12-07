//! Dialog windows: Go To, Open URL, Properties, Options, Color Controls, Favorites, Thumbnails,
//! Move to Trash, Keyboard Shortcuts, Command Line and About.

use eframe::egui::{self, Align2, Button, ComboBox, DragValue, Key, Label, RichText, Slider, Ui, Vec2};

use crate::app::{COLOR_NAMES, PlayerApp, ThumbsDialog};
use crate::cli;
use crate::commands::Cmd;
use crate::media;
use crate::settings::{OnTop, TitleStyle, ZoomOnOpen};
use crate::system::AfterPlayback;

fn window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title).collapsible(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO)
}

fn escape(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum OptionsPage {
    #[default]
    Player,
    Playback,
    AudioSubtitles,
    Screenshots,
    Formats,
}

impl PlayerApp {
    pub(crate) fn dialogs_ui(&mut self, ctx: &egui::Context) {
        self.goto_dialog(ctx);
        self.url_dialog(ctx);
        self.properties_dialog(ctx);
        self.options_dialog(ctx);
        self.colors_dialog(ctx);
        self.favorites_dialog(ctx);
        self.thumbnails_dialog(ctx);
        self.trash_dialog(ctx);
        self.shortcuts_dialog(ctx);
        self.command_line_dialog(ctx);
        self.about_dialog(ctx);
    }

    fn goto_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.dialogs.goto.take() else { return };
        let fps = self.player.fps();
        let (mut open, mut close) = (true, false);
        let mut target = None;
        window("Go To").resizable(false).open(&mut open).show(ctx, |ui| {
            egui::Grid::new("goto").num_columns(3).show(ui, |ui| {
                ui.label("Time:");
                let field = ui.add(egui::TextEdit::singleline(&mut state.time).desired_width(120.0).hint_text("hh:mm:ss"));
                if !ui.memory(|m| m.focused().is_some()) {
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("Go").clicked() || enter {
                    target = cli::parse_time(&state.time);
                }
                ui.end_row();
                if let Some(fps) = fps {
                    ui.label("Frame:");
                    let field = ui.add(egui::TextEdit::singleline(&mut state.frame).desired_width(120.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.button("Go").clicked() || enter {
                        target = state.frame.trim().parse::<f64>().ok().map(|f| f / fps);
                    }
                    ui.end_row();
                }
            });
            if let Some(fps) = fps {
                ui.label(RichText::new(format!("{fps:.3} fps")).small().weak());
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
        if let Some(t) = target {
            self.player.seek_to(t, true);
            self.show_osd(format!("Go to {}", crate::app::format_time(t)));
        } else if open && !close && !escape(ctx) {
            self.dialogs.goto = Some(state);
        }
    }

    fn url_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.dialogs.url.take() else { return };
        let (mut open, mut close, mut go, mut append) = (true, false, false, false);
        window("Open URL").resizable(false).open(&mut open).show(ctx, |ui| {
            ui.label("Address (http, https, HLS, rtmp, rtsp …; video sites need yt-dlp).");
            ui.label("An IPTV playlist (m3u) link opens as a channel list.");
            let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(460.0).hint_text("https://…"));
            field.request_focus();
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                go = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Open").clicked() {
                    go = true;
                }
                if ui.add_enabled(!self.playlist.is_empty(), Button::new("Add to Playlist")).clicked() {
                    go = true;
                    append = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        let url = text.trim().to_owned();
        if go && media::is_url(&url) {
            self.open(vec![url], append);
        } else if open && !close && !escape(ctx) {
            self.dialogs.url = Some(text);
        }
    }

    fn properties_dialog(&mut self, ctx: &egui::Context) {
        let Some(info) = self.dialogs.properties.take() else { return };
        let (mut open, mut close) = (true, false);
        window("Properties").open(&mut open).default_width(540.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.add(Label::new(RichText::new(&info).monospace().size(11.0)).selectable(true));
            });
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(info.clone());
                }
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
        });
        if open && !close && !escape(ctx) {
            self.dialogs.properties = Some(info);
        }
    }

    fn options_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.options {
            return;
        }
        let (mut open, mut close) = (true, false);
        window("Options").open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
            let id = egui::Id::unique("options-page");
            let mut page: OptionsPage = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut page, OptionsPage::Player, "Player");
                ui.selectable_value(&mut page, OptionsPage::Playback, "Playback");
                ui.selectable_value(&mut page, OptionsPage::AudioSubtitles, "Audio & Subtitles");
                ui.selectable_value(&mut page, OptionsPage::Screenshots, "Screenshots");
                ui.selectable_value(&mut page, OptionsPage::Formats, "Formats");
            });
            ui.data_mut(|d| d.insert_temp(id, page));
            ui.separator();
            let before = serde_json::to_string(&self.settings).unwrap_or_default();
            match page {
                OptionsPage::Player => self.options_player(ui),
                OptionsPage::Playback => self.options_playback(ui),
                OptionsPage::AudioSubtitles => self.options_audio_subs(ui),
                OptionsPage::Screenshots => self.options_screenshots(ui),
                OptionsPage::Formats => self.options_formats(ui),
            }
            if serde_json::to_string(&self.settings).unwrap_or_default() != before {
                self.settings.save();
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    close = true;
                }
                ui.label(RichText::new("Changes apply immediately").small().weak());
            });
        });
        self.dialogs.options = open && !close && !escape(ctx);
    }

    fn options_player(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        egui::Grid::new("opt-player").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Window title:");
            ComboBox::from_id_salt("title").selected_text(match s.title_style {
                TitleStyle::FileName => "File name",
                TitleStyle::FullPath => "Full path",
                TitleStyle::AppName => "Application name only",
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.title_style, TitleStyle::FileName, "File name");
                ui.selectable_value(&mut s.title_style, TitleStyle::FullPath, "Full path");
                ui.selectable_value(&mut s.title_style, TitleStyle::AppName, "Application name only");
            });
            ui.end_row();

            ui.label("Auto-zoom on open:");
            let zooms = [
                (ZoomOnOpen::Off, "Off"),
                (ZoomOnOpen::Half, "50%"),
                (ZoomOnOpen::Normal, "100%"),
                (ZoomOnOpen::Double, "200%"),
                (ZoomOnOpen::AutoFit, "Auto Fit"),
                (ZoomOnOpen::AutoFitLarger, "Auto Fit (Larger Only)"),
            ];
            let current = zooms.iter().find(|(z, _)| *z == s.zoom_on_open).map(|(_, l)| *l).unwrap_or("");
            ComboBox::from_id_salt("zoom").selected_text(current).show_ui(ui, |ui| {
                for (z, label) in zooms {
                    ui.selectable_value(&mut s.zoom_on_open, z, label);
                }
            });
            ui.end_row();

            ui.label("Auto Fit screen share:");
            ui.add(Slider::new(&mut s.autofit_percent, 20..=100).suffix(" %"));
            ui.end_row();

            ui.label("On top:");
            let tops = [
                (OnTop::Default, "Default"),
                (OnTop::Always, "Always"),
                (OnTop::WhilePlaying, "While playing"),
                (OnTop::WhilePlayingVideo, "While playing video"),
            ];
            let current = tops.iter().find(|(t, _)| *t == s.on_top).map(|(_, l)| *l).unwrap_or("");
            ComboBox::from_id_salt("ontop").selected_text(current).show_ui(ui, |ui| {
                for (t, label) in tops {
                    ui.selectable_value(&mut s.on_top, t, label);
                }
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.checkbox(&mut s.remember_window, "Remember window position and size");
        ui.checkbox(&mut s.remember_position, "Remember playback position (resume files)");
        ui.checkbox(&mut s.auto_add_folder, "Opening one file adds the other media files of its folder");
        ui.checkbox(&mut s.exit_fullscreen_at_end, "Exit full screen when playback ends");
        ui.checkbox(&mut s.hide_playlist_fullscreen, "Hide the playlist in full screen");
        ui.checkbox(&mut s.osd, "Show OSD messages");
        if ui.button("Clear Resume Positions and Recent Files").clicked() {
            s.resume.clear();
            s.recent.clear();
        }
    }

    fn options_playback(&mut self, ui: &mut Ui) {
        let (hwdec_before, boost_before, normalize_before) =
            (self.settings.hwdec, self.settings.volume_boost, self.settings.normalize);
        let s = &mut self.settings;
        egui::Grid::new("opt-playback").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Small jump:");
            ui.add(DragValue::new(&mut s.jump_small).range(0.1..=600.0).speed(0.1).suffix(" s"));
            ui.end_row();
            ui.label("Medium jump:");
            ui.add(DragValue::new(&mut s.jump_medium).range(0.5..=1800.0).speed(0.5).suffix(" s"));
            ui.end_row();
            ui.label("Large jump:");
            ui.add(DragValue::new(&mut s.jump_large).range(1.0..=3600.0).speed(1.0).suffix(" s"));
            ui.end_row();
            ui.label("Volume step:");
            ui.add(DragValue::new(&mut s.volume_step).range(1.0..=25.0).speed(0.5).suffix(" %"));
            ui.end_row();
            ui.label("Volume boost:");
            ui.add(Slider::new(&mut s.volume_boost, 0.0..=300.0).suffix(" %"));
            ui.end_row();
            ui.label("After playback:");
            ComboBox::from_id_salt("after").selected_text(s.after_playback.label()).show_ui(ui, |ui| {
                for a in AfterPlayback::ALL.into_iter().filter(|a| a.available() && !a.is_system()) {
                    ui.selectable_value(&mut s.after_playback, a, a.label());
                }
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.checkbox(&mut s.normalize, "Normalize volume (dynamic range compression)");
        ui.checkbox(&mut s.next_on_error, "Skip to the next file when one cannot be played");
        ui.checkbox(&mut s.hwdec, "Hardware decoding");

        if self.settings.hwdec != hwdec_before {
            self.video.hwdec = self.settings.hwdec;
            self.player.mpv.set_str("hwdec", if self.settings.hwdec { "auto-safe" } else { "no" });
        }
        if self.settings.volume_boost != boost_before {
            self.player.set_boost(self.settings.volume_boost);
        }
        if self.settings.normalize != normalize_before {
            self.apply_audio_filters();
        }
    }

    fn options_audio_subs(&mut self, ui: &mut Ui) {
        let before = (self.settings.audio_lang.clone(), self.settings.sub_lang.clone(), self.settings.sub_auto_load);
        let style_before = serde_json::to_string(&(
            &self.settings.sub_font,
            self.settings.sub_font_size,
            self.settings.sub_color,
            self.settings.sub_border_color,
            self.settings.sub_border_size,
            self.settings.sub_override_style,
        ))
        .unwrap_or_default();
        let s = &mut self.settings;
        egui::Grid::new("opt-subs").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Preferred audio languages:");
            ui.add(egui::TextEdit::singleline(&mut s.audio_lang).hint_text("e.g. rus,eng").desired_width(200.0));
            ui.end_row();
            ui.label("Preferred subtitle languages:");
            ui.add(egui::TextEdit::singleline(&mut s.sub_lang).hint_text("e.g. rus,eng").desired_width(200.0));
            ui.end_row();
            ui.label("Subtitle font:");
            ui.add(egui::TextEdit::singleline(&mut s.sub_font).hint_text("system default").desired_width(200.0));
            ui.end_row();
            ui.label("Font size:");
            ui.add(Slider::new(&mut s.sub_font_size, 20.0..=120.0));
            ui.end_row();
            ui.label("Text color:");
            ui.color_edit_button_srgb(&mut s.sub_color);
            ui.end_row();
            ui.label("Outline color:");
            ui.color_edit_button_srgb(&mut s.sub_border_color);
            ui.end_row();
            ui.label("Outline width:");
            ui.add(Slider::new(&mut s.sub_border_size, 0.0..=10.0));
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.checkbox(&mut s.sub_auto_load, "Load subtitle files found next to the video");
        ui.checkbox(&mut s.sub_override_style, "Apply this style to styled (ASS/SSA) subtitles too");

        let after = (self.settings.audio_lang.clone(), self.settings.sub_lang.clone(), self.settings.sub_auto_load);
        if after != before {
            let m = &self.player.mpv;
            m.set_str("alang", after.0.trim());
            m.set_str("slang", after.1.trim());
            m.set_str("sub-auto", if after.2 { "fuzzy" } else { "no" });
        }
        let style_after = serde_json::to_string(&(
            &self.settings.sub_font,
            self.settings.sub_font_size,
            self.settings.sub_color,
            self.settings.sub_border_color,
            self.settings.sub_border_size,
            self.settings.sub_override_style,
        ))
        .unwrap_or_default();
        if style_after != style_before {
            self.apply_sub_style();
        }
    }

    fn options_formats(&mut self, ui: &mut Ui) {
        use crate::formats::Formats;
        ui.label("Make ClassicPlayer the default player for:");
        ui.horizontal(|ui| {
            for formats in [Formats::Video, Formats::Audio, Formats::All] {
                if ui.button(formats.label()).clicked() {
                    let message = match formats.register() {
                        Ok(m) | Err(m) => m,
                    };
                    self.show_osd(message);
                }
            }
        });
        let note = if cfg!(target_os = "macos") {
            "Same as the --regvid / --regaud / --regall switches. Finder → Get Info → Open with changes it back."
        } else if cfg!(windows) {
            "Windows only lets you choose default apps yourself: this opens Settings → Default apps."
        } else {
            "Uses xdg-mime with classicplayer.desktop (installed by install.sh)."
        };
        ui.label(RichText::new(note).small().weak());
    }

    fn options_screenshots(&mut self, ui: &mut Ui) {
        let format_before = self.settings.screenshot_format.clone();
        let dir = self.settings.screenshot_dir();
        ui.horizontal(|ui| {
            ui.label("Save images to:");
            ui.add(Label::new(RichText::new(dir.to_string_lossy()).monospace().small()).truncate());
        });
        ui.horizontal(|ui| {
            if ui.button("Choose…").clicked() {
                if let Some(d) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                    self.settings.screenshot_dir = Some(d.to_string_lossy().into_owned());
                }
            }
            if ui.add_enabled(self.settings.screenshot_dir.is_some(), Button::new("Default (Desktop)")).clicked() {
                self.settings.screenshot_dir = None;
            }
        });
        let s = &mut self.settings;
        egui::Grid::new("opt-shots").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            ui.label("Image format:");
            ComboBox::from_id_salt("shotfmt").selected_text(s.screenshot_format.to_uppercase()).show_ui(ui, |ui| {
                for f in ["png", "jpg", "webp"] {
                    ui.selectable_value(&mut s.screenshot_format, f.to_string(), f.to_uppercase());
                }
            });
            ui.end_row();
            ui.label("Thumbnails grid:");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut s.thumb_columns).range(1..=20));
                ui.label("×");
                ui.add(DragValue::new(&mut s.thumb_rows).range(1..=20));
            });
            ui.end_row();
            ui.label("Thumbnails width:");
            ui.add(DragValue::new(&mut s.thumb_width).range(256..=8192).speed(16).suffix(" px"));
            ui.end_row();
        });
        if self.settings.screenshot_format != format_before {
            self.player.mpv.set_str("screenshot-format", &self.settings.screenshot_format);
        }
        ui.add_space(4.0);
        let auto = self.keymap.label(Cmd::SaveImageAuto);
        ui.label(RichText::new(format!("{auto} saves an image here without asking.")).small().weak());
    }

    fn colors_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.colors {
            return;
        }
        let (mut open, mut close) = (true, false);
        window("Color Controls").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.spacing_mut().slider_width = 240.0;
            for (i, (label, _)) in COLOR_NAMES.iter().enumerate() {
                let mut value = self.video.colors[i];
                ui.horizontal(|ui| {
                    ui.add_sized([80.0, 18.0], Label::new(*label));
                    if ui.add(Slider::new(&mut value, -100.0..=100.0).step_by(1.0)).changed() {
                        self.set_color(i, value);
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.button("Reset").clicked() {
                    self.reset_colors();
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        self.dialogs.colors = open && !close && !escape(ctx);
    }

    fn favorites_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.favorites {
            return;
        }
        let (mut open, mut close) = (true, false);
        let mut changed = false;
        let mut play = None;
        window("Organize Favorites").open(&mut open).default_width(520.0).show(ctx, |ui| {
            if self.settings.favorites.is_empty() {
                let key = self.keymap.label(Cmd::AddFavorite);
                ui.label(format!("No favorites yet. Use Favorites → Add to Favorites ({key})."));
            }
            let mut action: Option<(usize, i32)> = None; // -1 up, 1 down, 0 delete
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                let count = self.settings.favorites.len();
                for (i, fav) in self.settings.favorites.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::TextEdit::singleline(&mut fav.name).desired_width(300.0)).changed();
                        if ui.small_button("▶").on_hover_text("Play").clicked() {
                            play = Some(fav.clone());
                        }
                        if ui.add_enabled(i > 0, Button::new("↑").small()).clicked() {
                            action = Some((i, -1));
                        }
                        if ui.add_enabled(i + 1 < count, Button::new("↓").small()).clicked() {
                            action = Some((i, 1));
                        }
                        if ui.small_button("Delete").clicked() {
                            action = Some((i, 0));
                        }
                    })
                    .response
                    .on_hover_text(&fav.source);
                }
            });
            if let Some((i, op)) = action {
                let favs = &mut self.settings.favorites;
                match op {
                    0 => {
                        favs.remove(i);
                    }
                    -1 => favs.swap(i, i - 1),
                    _ => favs.swap(i, i + 1),
                }
                changed = true;
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
        if changed {
            self.settings.save();
        }
        if let Some(fav) = play {
            self.open_favorite(&fav);
        }
        self.dialogs.favorites = open && !close && !escape(ctx);
    }

    fn thumbnails_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.dialogs.thumbnails.take() else { return };
        let (mut open, mut close, mut go) = (true, false, false);
        window("Save Thumbnails").open(&mut open).resizable(false).show(ctx, |ui| {
            egui::Grid::new("thumbs").num_columns(2).show(ui, |ui| {
                ui.label("Columns:");
                ui.add(DragValue::new(&mut state.columns).range(1..=20));
                ui.end_row();
                ui.label("Rows:");
                ui.add(DragValue::new(&mut state.rows).range(1..=20));
                ui.end_row();
                ui.label("Image width:");
                ui.add(DragValue::new(&mut state.width).range(256..=8192).speed(16).suffix(" px"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("Save…").clicked() {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            let ThumbsDialog { rows, columns, width } = state;
            self.settings.thumb_rows = rows;
            self.settings.thumb_columns = columns;
            self.settings.thumb_width = width;
            self.settings.save();
            self.start_thumbnails(ctx, rows, columns, width);
        } else if open && !close && !escape(ctx) {
            self.dialogs.thumbnails = Some(state);
        }
    }

    fn trash_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = self.dialogs.trash.take() else { return };
        let (mut open, mut close, mut confirm) = (true, false, false);
        window("Move to Trash").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.label(format!("Move “{}” to the Trash?", media::display_name(&path)));
            ui.label(RichText::new(&path).small().weak());
            ui.horizontal(|ui| {
                if ui.button("Move to Trash").clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if confirm {
            self.trash_confirmed(path);
        } else if open && !close && !escape(ctx) {
            self.dialogs.trash = Some(path);
        }
    }

    fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut filter) = self.dialogs.shortcuts.take() else { return };
        let (mut open, mut close) = (true, false);
        window("Keyboard Shortcuts").open(&mut open).default_size([520.0, 520.0]).show(ctx, |ui| {
            ui.add(egui::TextEdit::singleline(&mut filter).hint_text("Filter…").desired_width(f32::INFINITY));
            ui.separator();
            // One row per command, all of its shortcuts together, in table order.
            let mut rows: Vec<(Cmd, Vec<String>)> = Vec::new();
            for (cmd, shortcut) in self.keymap.all() {
                match rows.iter_mut().find(|(c, _)| c == cmd) {
                    Some((_, keys)) => keys.push(shortcut.label()),
                    None => rows.push((*cmd, vec![shortcut.label()])),
                }
            }
            let needle = filter.to_lowercase();
            egui::ScrollArea::vertical().max_height(440.0).show(ui, |ui| {
                egui::Grid::new("keys").num_columns(2).striped(true).spacing([24.0, 3.0]).show(ui, |ui| {
                    for (cmd, keys) in rows {
                        let keys = keys.join(",  ");
                        if !needle.is_empty()
                            && !cmd.title().to_lowercase().contains(&needle)
                            && !keys.to_lowercase().contains(&needle)
                        {
                            continue;
                        }
                        ui.label(cmd.title());
                        ui.label(RichText::new(keys).monospace());
                        ui.end_row();
                    }
                });
            });
            ui.label(RichText::new("Mouse: click — play/pause, double-click — full screen, wheel — volume, \
                                    middle click — mute, right click — menu, drag — move window").small().weak());
            if ui.button("Close").clicked() {
                close = true;
            }
        });
        if open && !close && !escape(ctx) {
            self.dialogs.shortcuts = Some(filter);
        }
    }

    fn command_line_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.command_line {
            return;
        }
        let (mut open, mut close) = (true, false);
        window("Command Line Switches").open(&mut open).default_width(620.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.add(Label::new(RichText::new(cli::HELP).monospace().size(11.5)).selectable(true));
            });
            if ui.button("Close").clicked() {
                close = true;
            }
        });
        self.dialogs.command_line = open && !close && !escape(ctx);
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.about {
            return;
        }
        let (mut open, mut close) = (true, false);
        let mpv = self.player.mpv.get_str("mpv-version").unwrap_or_default();
        let ffmpeg = self.player.mpv.get_str("ffmpeg-version").unwrap_or_default();
        window("About ClassicPlayer").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("ClassicPlayer");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label("A Media Player Classic–style player built on libmpv and egui.");
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{mpv}\nFFmpeg {ffmpeg}")).small().weak());
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
        });
        self.dialogs.about = open && !close && !escape(ctx);
    }
}
