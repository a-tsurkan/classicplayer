//! "Save Thumbnails": a contact sheet of evenly spaced frames with a file-info header, as in MPC-HC.
//!
//! Frames are grabbed by a second, headless libmpv instance (`vo=image`) on a worker thread, so the
//! player keeps running while the sheet is made.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::{Rgb, RgbImage, imageops};

use crate::mpv::{Event, Mpv};

#[derive(Clone)]
pub struct Job {
    pub source: String,
    pub output: PathBuf,
    pub rows: u32,
    pub columns: u32,
    pub width: u32,
    pub duration: f64,
    pub header: Vec<String>,
}

pub struct Progress {
    pub done: Arc<AtomicUsize>,
    pub total: usize,
    pub result: mpsc::Receiver<Result<PathBuf, String>>,
}

pub fn start(job: Job, on_update: impl Fn() + Send + 'static) -> Progress {
    let done = Arc::new(AtomicUsize::new(0));
    let total = (job.rows * job.columns) as usize;
    let (tx, rx) = mpsc::channel();
    let counter = done.clone();
    std::thread::spawn(move || {
        let result = run(&job, &counter, &on_update);
        let _ = tx.send(result);
        on_update();
    });
    Progress { done, total, result: rx }
}

fn run(job: &Job, done: &AtomicUsize, on_update: &dyn Fn()) -> Result<PathBuf, String> {
    if job.duration <= 0.0 {
        return Err("the file has no known duration".into());
    }
    let dir = std::env::temp_dir().join(format!("classicplayer-thumbs-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let frames = grab_frames(job, &dir, done, on_update);
    let sheet = frames.and_then(|frames| compose(job, &frames));
    let _ = std::fs::remove_dir_all(&dir);
    let sheet = sheet?;
    save(&sheet, &job.output)?;
    Ok(job.output.clone())
}

fn rand_suffix() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
}

fn grab_frames(job: &Job, dir: &Path, done: &AtomicUsize, on_update: &dyn Fn()) -> Result<Vec<(f64, RgbImage)>, String> {
    let outdir = dir.to_string_lossy().into_owned();
    let mpv = Mpv::new(&[
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("terminal", "no"),
        ("vo", "image"),
        ("vo-image-format", "png"),
        ("vo-image-png-compression", "1"),
        ("vo-image-outdir", &outdir),
        ("ao", "null"),
        ("aid", "no"),
        ("sid", "no"),
        ("hwdec", "auto-safe"),
        ("hr-seek", "yes"),
        ("frames", "1"),
        ("idle", "yes"),
        ("keep-open", "no"),
    ])?;
    let count = (job.rows * job.columns) as usize;
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let t = job.duration * (i as f64 + 0.5) / count as f64;
        mpv.set_str("start", &format!("{t:.3}"));
        if mpv.command(&["loadfile", &job.source, "replace"]) < 0 {
            return Err("cannot open the file".into());
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            match mpv.wait_event(0.5) {
                Some(Event::EndFile { .. }) | Some(Event::Shutdown) => break,
                _ if std::time::Instant::now() > deadline => break,
                _ => {}
            }
        }
        // The VO numbers images from 1 again for every file, so take what it wrote and clear the
        // folder before the next frame.
        let written: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "png"))
            .collect();
        if let Some(img) = written.iter().min().and_then(|p| image::open(p).ok()) {
            frames.push((t, img.to_rgb8()));
        }
        for path in written {
            let _ = std::fs::remove_file(path);
        }
        done.store(i + 1, Ordering::Relaxed);
        on_update();
    }
    if frames.is_empty() { Err("no frames could be decoded".into()) } else { Ok(frames) }
}

const MARGIN: u32 = 8;
const BACKGROUND: Rgb<u8> = Rgb([255, 255, 255]);

fn compose(job: &Job, frames: &[(f64, RgbImage)]) -> Result<RgbImage, String> {
    let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).map_err(|e| e.to_string())?;
    let cols = job.columns.max(1);
    let rows = (frames.len() as u32).div_ceil(cols);
    let cell_w = (job.width.saturating_sub(MARGIN * (cols + 1)) / cols).max(16);
    let (fw, fh) = frames[0].1.dimensions();
    let cell_h = ((cell_w as f64) * fh as f64 / fw.max(1) as f64).round().max(9.0) as u32;
    let line_h = 18;
    let header_h = MARGIN * 2 + line_h * job.header.len() as u32;
    let width = MARGIN * (cols + 1) + cell_w * cols;
    let height = header_h + rows * (cell_h + MARGIN);
    let mut sheet = RgbImage::from_pixel(width, height, BACKGROUND);

    for (i, line) in job.header.iter().enumerate() {
        draw_text(&mut sheet, &font, 14.0, MARGIN as f32, (MARGIN + line_h * i as u32) as f32, line, Rgb([0, 0, 0]));
    }
    for (i, (t, frame)) in frames.iter().enumerate() {
        let (col, row) = (i as u32 % cols, i as u32 / cols);
        let x = MARGIN + col * (cell_w + MARGIN);
        let y = header_h + row * (cell_h + MARGIN);
        let thumb = imageops::resize(frame, cell_w, cell_h, imageops::FilterType::Triangle);
        imageops::replace(&mut sheet, &thumb, x as i64, y as i64);
        let stamp = crate::app::format_time(*t);
        let size = (cell_h as f32 / 9.0).clamp(11.0, 22.0);
        let text_w = text_width(&font, size, &stamp);
        let tx = x as f32 + cell_w as f32 - text_w - 6.0;
        let ty = y as f32 + cell_h as f32 - size - 6.0;
        draw_text(&mut sheet, &font, size, tx + 1.0, ty + 1.0, &stamp, Rgb([0, 0, 0]));
        draw_text(&mut sheet, &font, size, tx, ty, &stamp, Rgb([255, 255, 255]));
    }
    Ok(sheet)
}

fn text_width(font: &FontRef, px: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum()
}

fn draw_text(img: &mut RgbImage, font: &FontRef, px: f32, x: f32, y: f32, text: &str, color: Rgb<u8>) {
    let scale = PxScale::from(px);
    let scaled = font.as_scaled(scale);
    let baseline = y + scaled.ascent();
    let mut caret = x;
    let mut previous = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(prev) = previous {
            caret += scaled.kern(prev, id);
        }
        let glyph = id.with_scale_and_position(scale, point(caret, baseline));
        caret += scaled.h_advance(id);
        previous = Some(id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, coverage| {
            let px = bounds.min.x as i32 + gx as i32;
            let py = bounds.min.y as i32 + gy as i32;
            if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                return;
            }
            let pixel = img.get_pixel_mut(px as u32, py as u32);
            for ch in 0..3 {
                let blended = pixel[ch] as f32 * (1.0 - coverage) + color[ch] as f32 * coverage;
                pixel[ch] = blended.round() as u8;
            }
        });
    }
}

fn save(img: &RgbImage, path: &Path) -> Result<(), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "png" {
        img.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())
    } else {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 90);
        encoder.encode_image(img).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `THUMB_SOURCE=/path/video.mkv cargo test contact_sheet -- --ignored`
    #[test]
    #[ignore]
    fn contact_sheet() {
        let source = std::env::var("THUMB_SOURCE").expect("THUMB_SOURCE");
        let output = std::env::temp_dir().join("classicplayer-thumbs-test.jpg");
        let mpv = Mpv::new(&[("vo", "null"), ("ao", "null"), ("pause", "yes")]).unwrap();
        mpv.command(&["loadfile", &source]);
        let mut duration = 0.0;
        for _ in 0..50 {
            if let Some(Event::FileLoaded) = mpv.wait_event(0.2) {
                duration = mpv.get_f64("duration").unwrap_or(0.0);
                break;
            }
        }
        drop(mpv);
        let job = Job { source, output: output.clone(), rows: 3, columns: 3, width: 900, duration,
                        header: vec!["test".into(), "details".into()] };
        let progress = start(job, || {});
        let result = progress.result.recv().unwrap();
        assert_eq!(result.unwrap(), output);
        let img = image::open(&output).unwrap();
        assert!(img.width() <= 900 && img.width() > 850);
        assert!(img.height() > 3 * 100);
        println!("{}", output.display());
    }
}
