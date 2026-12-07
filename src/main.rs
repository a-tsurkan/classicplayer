//! ClassicPlayer — a Media Player Classic–style video player on libmpv (Rust / egui).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cli;
mod commands;
mod dialogs;
mod epg;
mod feedback;
mod formats;
#[cfg(target_os = "macos")]
mod macos;
mod media;
mod mpv;
mod player;
mod playlist;
mod settings;
mod system;
mod thumbnails;
mod ui;
mod visualizer;

use eframe::egui;

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    macos::install();
    let cli = cli::parse(std::env::args().skip(1));
    if cli.help {
        println!("{}", cli::HELP);
        return Ok(());
    }
    if let Some(formats) = cli.register {
        match formats.register() {
            Ok(message) => println!("{message}"),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([960.0, 600.0])
        .with_min_inner_size([320.0, 200.0])
        .with_title("ClassicPlayer")
        .with_drag_and_drop(true);
    // Window / taskbar icon. macOS takes it from the app bundle: an empty icon stops eframe from
    // replacing the Dock icon with its own logo at startup.
    #[cfg(target_os = "macos")]
    {
        viewport = viewport.with_icon(egui::IconData::default());
    }
    #[cfg(not(target_os = "macos"))]
    if let Ok(icon) = image::load_from_memory(include_bytes!("../packaging/linux/classicplayer.png")) {
        let icon = icon.into_rgba8();
        let (width, height) = icon.dimensions();
        viewport = viewport.with_icon(egui::IconData { rgba: icon.into_raw(), width, height });
    }
    let settings = settings::Settings::load();
    if settings.remember_window {
        if let Some([x, y, w, h]) = settings.window {
            viewport = viewport.with_position([x, y]).with_inner_size([w.max(320.0), h.max(200.0)]);
        }
    }
    if !settings.show_menu {
        viewport = viewport.with_decorations(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native(
        "ClassicPlayer",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            install_fallback_fonts(&cc.egui_ctx);
            #[cfg(target_os = "macos")]
            macos::set_context(&cc.egui_ctx);
            match app::PlayerApp::new(cc, cli) {
                Ok(app) => Ok(Box::new(app)),
                Err(e) => Err(e.into()),
            }
        }),
    )
}

/// egui's bundled fonts lack ⌘ ⌥ ⇧ ✔ and CJK; append system fonts as fallbacks so menus and
/// file names in any script render.
fn install_fallback_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Apple Symbols.ttf",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ]
    } else if cfg!(windows) {
        &["C:\\Windows\\Fonts\\seguisym.ttf", "C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\arialuni.ttf"]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        ]
    };
    let mut fonts = egui::FontDefinitions::default();
    for (i, path) in candidates.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let name = format!("fallback-{i}");
        fonts.font_data.insert(name.clone(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.clone());
        }
    }
    ctx.set_fonts(fonts);
}
