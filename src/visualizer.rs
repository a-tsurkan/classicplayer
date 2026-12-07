//! Music visualizations (in the spirit of Winamp / Windows Media Player and modern music players),
//! drawn by FFmpeg's audio visualization filters inside mpv: the selected audio track is split,
//! one copy goes to the speakers, the other through the filter graph into the video output.
//!
//! Every graph is built for the shape of the video area ([`Visualization::size_for`]), so the
//! picture always fills the window; the pixel budget per group keeps the CPU cost flat and mpv
//! scales the result up on the GPU.
//!
//! - Classic: Winamp / WMP analyzers, scopes and spectrograms.
//! - Stylish: a cheap glow (blurred quarter-size copy screened over the picture), `lagfun`
//!   trails and a slowly drifting rainbow tint.
//! - Windows Media Player style: mpv draws a plain, audio-driven "seed" (scope, waveform, bars)
//!   and [`crate::feedback`] turns it into Ambience / Battery-like feedback effects on the GPU.

use serde::{Deserialize, Serialize};

use crate::feedback::Effect;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Visualization {
    /// No visualization: cover art if the file has one.
    Off,
    /// Winamp's classic segmented spectrum analyzer.
    #[default]
    Bars,
    /// Constant-Q spectrum with a scrolling sonogram.
    Spectrum,
    /// Oscilloscope, one lane per channel.
    Oscilloscope,
    /// Scrolling spectrogram.
    Spectrogram,
    /// Stereo vector scope.
    Scope,
    /// Glowing spectrum mirrored four ways, bass in the middle, colors drifting.
    NeonMirror,
    /// Spectrum bent into a ring of rays.
    Sunburst,
    /// Rotating stereo scope with trails.
    Ambience,
    /// Four-way mirrored rotating scope.
    Kaleidoscope,
    /// Waveform leaving glowing rainbow trails.
    Afterglow,
    /// Mirrored spectrogram curtain.
    Aurora,
    /// Stereo level meters.
    VuMeter,
    /// WMP Ambience-like: a scope swirling outwards through rainbow colors.
    Swirl,
    /// WMP Battery-like: a kaleidoscoped waveform flying out of a tunnel.
    Tunnel,
    /// WMP Alchemy-like: scope dots smeared by a pulsing, drifting zoom.
    Alchemy,
    /// WMP Bars and Waves "Fire Storm": spectrum bars burning upwards.
    FireStorm,
    /// WMP Bars and Waves "Ocean Mist": a waveform dissolving into blue mist.
    OceanMist,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Classic,
    Stylish,
    WindowsMediaPlayer,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Stylish => "Stylish",
            Self::WindowsMediaPlayer => "Windows Media Player Style",
        }
    }

    /// Pixels the filter graph renders (mpv scales the picture up to the window).
    fn budget(self) -> f32 {
        match self {
            Self::Classic => 1280.0 * 720.0,
            Self::Stylish => 640.0 * 360.0,
            // Only a seed: the GPU feedback pass smooths it at full window resolution.
            Self::WindowsMediaPlayer => 480.0 * 270.0,
        }
    }
}

/// Rounds down to a multiple of 8 (every half and quarter used below stays even).
fn r8(v: f32) -> u32 {
    ((v / 8.0).floor() as u32 * 8).max(8)
}

/// Screens a blurred quarter-size copy over a `w`×`h` picture.
fn glow(w: u32, h: u32) -> String {
    format!(
        "format=gbrp,split[glow_a][glow_b];[glow_b]scale={}:{}:flags=fast_bilinear,boxblur=2:1,\
         scale={w}:{h}:flags=bilinear[glow_c];[glow_a][glow_c]blend=all_mode=screen",
        w / 4,
        h / 4
    )
}

/// A slowly drifting horizontal rainbow of `w`×`h`, labelled `[label]`.
fn rainbow(w: u32, h: u32, label: &str) -> String {
    let channel = |phase: f64| format!("'150+105*sin(2*PI*X/W+T*0.6+{phase})'");
    format!(
        "color=c=black:s=32x2:r=30,format=rgb24,geq=r={}:g={}:b={},scale={w}:{h}:flags=fast_bilinear[{label}]",
        channel(0.0),
        channel(2.1),
        channel(4.2)
    )
}

/// White constant-Q bars (no sonogram) of `w`×`h`.
fn white_bars(w: u32, h: u32, base: u32, end: u32) -> String {
    format!(
        "showcqt=s={w}x{h}:fps=30:sono_h=0:bar_h={h}:axis_h=0:bar_g=1:bar_v=60:basefreq={base}:endfreq={end}:\
         cscheme=1|1|1|1|1|1,format=rgb24"
    )
}

/// White bars tinted with the rainbow.
fn rainbow_bars(w: u32, h: u32, base: u32, end: u32) -> String {
    format!(
        "{}[bars_w];{};[bars_w][bars_tint]blend=all_mode=multiply",
        white_bars(w, h, base, end),
        rainbow(w, h, "bars_tint")
    )
}

/// Upper half + its mirror image below.
fn mirror_down() -> &'static str {
    "split[mir_t][mir_m];[mir_m]vflip[mir_b];[mir_t][mir_b]vstack"
}

/// Centers a `iw`×`ih` picture on a black `w`×`h` one.
fn pad(w: u32, h: u32) -> String {
    format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black")
}

impl Visualization {
    pub const ALL: [Visualization; 18] = [
        Self::Off,
        Self::Bars,
        Self::Spectrum,
        Self::Oscilloscope,
        Self::Spectrogram,
        Self::Scope,
        Self::NeonMirror,
        Self::Sunburst,
        Self::Ambience,
        Self::Kaleidoscope,
        Self::Afterglow,
        Self::Aurora,
        Self::VuMeter,
        Self::Swirl,
        Self::Tunnel,
        Self::Alchemy,
        Self::FireStorm,
        Self::OceanMist,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off (Album Art)",
            Self::Bars => "Spectrum Analyzer",
            Self::Spectrum => "Bars and Waves",
            Self::Oscilloscope => "Oscilloscope",
            Self::Spectrogram => "Spectrogram",
            Self::Scope => "Vector Scope",
            Self::NeonMirror => "Neon Mirror",
            Self::Sunburst => "Sunburst",
            Self::Ambience => "Ambience",
            Self::Kaleidoscope => "Kaleidoscope",
            Self::Afterglow => "Afterglow",
            Self::Aurora => "Aurora",
            Self::VuMeter => "VU Meter",
            Self::Swirl => "Swirl",
            Self::Tunnel => "Tunnel",
            Self::Alchemy => "Alchemy",
            Self::FireStorm => "Fire Storm",
            Self::OceanMist => "Ocean Mist",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::NeonMirror
            | Self::Sunburst
            | Self::Ambience
            | Self::Kaleidoscope
            | Self::Afterglow
            | Self::Aurora
            | Self::VuMeter => Group::Stylish,
            Self::Swirl | Self::Tunnel | Self::Alchemy | Self::FireStorm | Self::OceanMist => {
                Group::WindowsMediaPlayer
            }
            _ => Group::Classic,
        }
    }

    /// The GPU feedback effect drawn over mpv's picture, if any.
    pub fn effect(self) -> Option<Effect> {
        Some(match self {
            Self::Swirl => Effect::Swirl,
            Self::Tunnel => Effect::Tunnel,
            Self::Alchemy => Effect::Alchemy,
            Self::FireStorm => Effect::FireStorm,
            Self::OceanMist => Effect::OceanMist,
            _ => return None,
        })
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Graph size for a video area of `area` pixels: same shape, at most the group's pixel budget.
    pub fn size_for(self, area: (f32, f32)) -> (u32, u32) {
        let (w, h) = (area.0.max(96.0), area.1.max(96.0));
        let scale = (self.group().budget() / (w * h)).sqrt().min(1.0);
        (r8(w * scale).max(96), r8(h * scale).max(96))
    }

    /// The filter turning audio (`[a]`) into a `w`×`h` picture; its output is unlabelled.
    /// `w` and `h` must be multiples of 8 (see [`Self::size_for`]).
    fn filter(self, w: u32, h: u32) -> Option<String> {
        let glow = glow(w, h);
        Some(match self {
            Self::Off => return None,
            Self::Bars => {
                // A small analyzer, tinted green→yellow→red, blown up into segmented blocks.
                let cols = (w / 32).clamp(16, 64);
                let rows = (h / 32).clamp(12, 28);
                let (cw, ch) = (w / cols, h / rows);
                format!(
                    "aformat=channel_layouts=mono,showfreqs=s={cols}x{rows}:rate=30:mode=bar:ascale=cbrt:fscale=log:\
                     win_size=2048:averaging=2:colors=white,format=rgb24[bars];\
                     color=c=black:s={cols}x{rows}:r=30,format=rgb24,\
                     geq=r='255*min(1\\,2*(1-Y/(H-1)))':g='255*min(1\\,2*Y/(H-1))':b=30[tint];\
                     [bars][tint]blend=all_mode=multiply,scale={}:{}:flags=neighbor,\
                     drawgrid=w={cw}:h={ch}:t={}:c=black,{}",
                    cols * cw,
                    rows * ch,
                    (cw.min(ch) / 6).max(2),
                    pad(w, h)
                )
            }
            Self::Spectrum => format!("showcqt=s={w}x{h}:fps=30:axis=0:bar_g=2:sono_g=4"),
            Self::Oscilloscope => {
                format!("showwaves=s={w}x{h}:rate=30:mode=p2p:split_channels=1:draw=full:colors=0x40ff80|0x40c0ff")
            }
            Self::Spectrogram => format!(
                "showspectrum=s={w}x{h}:slide=scroll:mode=combined:color=intensity:scale=cbrt:fscale=log:\
                 overlap=0.75:legend=0,fps=30"
            ),
            Self::Scope => format!(
                "avectorscope=s={w}x{h}:rate=30:zoom=1.5:draw=line:scale=sqrt:rc=80:gc=200:bc=255:rf=25:gf=8:bf=4"
            ),
            Self::NeonMirror => format!(
                // Quarter: bass at the left edge → flipped copy on the left puts bass in the middle.
                "{},split[nm_r][nm_l];[nm_l]hflip[nm_lf];[nm_lf][nm_r]hstack,{},{glow}",
                rainbow_bars(w / 2, h / 2, 30, 8000),
                mirror_down()
            ),
            Self::Sunburst => {
                // Bars wrapped around a ring in a centered square of side `s` with a precomputed
                // polar map: bass at the top, highs at the bottom, mirrored left and right.
                let s = w.min(h);
                let c = s / 2;
                let (r0, r1) = (s * 14 / 100, s * 49 / 100);
                let (bw, bh) = (s, ((r1 - r0) & !1).max(8)); // showcqt wants even sizes
                let r = format!("hypot(X-{c}\\,Y-{c})");
                let ring = format!("between({r}\\,{r0}\\,{r1})");
                let map = |expr: String, label: &str| {
                    format!(
                        "nullsrc=s={s}x{s}:r=30:d=0.04,format=gray16le,geq=lum='if({ring}\\,{expr}\\,65535)',\
                         loop=loop=-1:size=1[{label}]"
                    )
                };
                format!(
                    "{}[sb_src];{};{};[sb_src][sb_x][sb_y]remap,lagfun=decay=0.85,{},{glow}",
                    rainbow_bars(bw, bh, 40, 4000),
                    map(format!("abs(atan2(X-{c}\\,{c}-Y))/PI*{}", bw - 1), "sb_x"),
                    map(format!("{}-({r}-{r0})*{}/{}", bh - 1, bh - 1, r1 - r0), "sb_y"),
                    pad(w, h)
                )
            }
            Self::Ambience => {
                let s = w.min(h);
                format!(
                    "avectorscope=s={s}x{s}:rate=30:zoom=2:draw=line:scale=sqrt:rc=255:gc=255:bc=255:rf=60:gf=60:bf=60,\
                     rotate=a=t*0.3:c=black,format=gbrp,lagfun=decay=0.88,{}[amb];{};\
                     [amb][amb_tint]blend=all_mode=multiply,{glow}",
                    pad(w, h),
                    rainbow(w, h, "amb_tint")
                )
            }
            Self::Kaleidoscope => format!(
                // The top-left quarter of a rotating scope, mirrored so all four meet in the middle.
                "avectorscope=s={w}x{h}:rate=30:zoom=1.6:draw=line:scale=sqrt:rc=255:gc=255:bc=255:rf=40:gf=40:bf=40,\
                 rotate=a=t*0.5:c=black,crop={}:{}:0:0,format=gbrp,lagfun=decay=0.85,\
                 split[k_a][k_b];[k_b]hflip[k_bf];[k_a][k_bf]hstack,{}[kal];{};[kal][kal_tint]blend=all_mode=multiply,{glow}",
                w / 2,
                h / 2,
                mirror_down(),
                rainbow(w, h, "kal_tint")
            ),
            Self::Afterglow => format!(
                "showwaves=s={w}x{h}:rate=30:mode=line:scale=sqrt:colors=white:draw=full,format=gbrp,\
                 lagfun=decay=0.8[ag];{};[ag][ag_tint]blend=all_mode=multiply,{glow}",
                rainbow(w, h, "ag_tint")
            ),
            Self::Aurora => format!(
                "showspectrum=s={w}x{}:slide=scroll:mode=combined:color=plasma:scale=sqrt:gain=0.6:fscale=log:overlap=0.5:\
                 legend=0,fps=30,{},{glow}",
                h / 2,
                mirror_down()
            ),
            Self::VuMeter => {
                let bar = (h / 14).clamp(12, 48);
                format!(
                    "showvolume=r=30:w={}:h={bar}:f=0.9:b=5:t=0:v=0:dm=1:dmc=white:ds=log:p=0.4,{},{glow}",
                    w * 85 / 100,
                    pad(w, h)
                )
            }
            // Seeds for the feedback effects: plain white, audio-driven shapes.
            Self::Swirl => format!(
                "avectorscope=s={w}x{h}:rate=30:zoom=1.4:draw=line:scale=sqrt:rc=255:gc=255:bc=255:rf=255:gf=255:bf=255"
            ),
            // `volume` only scales this copy of the audio (the picture), not what is heard.
            Self::Tunnel => format!("volume=0.5,showwaves=s={w}x{h}:rate=30:mode=line:colors=white:draw=full"),
            Self::Alchemy => format!(
                "avectorscope=s={w}x{h}:rate=30:zoom=1.2:draw=dot:scale=cbrt:rc=255:gc=255:bc=255:rf=255:gf=255:bf=255"
            ),
            Self::FireStorm => format!(
                "aformat=channel_layouts=mono,showfreqs=s={w}x{h}:rate=30:mode=bar:ascale=cbrt:fscale=log:\
                 win_size=2048:averaging=2:colors=white"
            ),
            Self::OceanMist => format!("volume=0.4,showwaves=s={w}x{h}:rate=30:mode=line:colors=white:draw=full"),
        })
    }

    /// mpv `lavfi-complex` graph for audio track `aid` drawn at `size` (from [`Self::size_for`]),
    /// or `None` when off.
    pub fn graph(self, aid: i64, size: (u32, u32)) -> Option<String> {
        // The classic filters and the seeds draw on a transparent background, which the VO would
        // show as a checkerboard: flatten to RGB. The stylish chains end in an opaque gbrp blend.
        // `scale` keeps the source's display aspect by changing the pixel aspect: reset it, so
        // the picture is exactly the window's shape.
        let flatten = if self.group() == Group::Stylish { "" } else { ",format=rgb24" };
        self.filter(size.0, size.1).map(|f| format!("[aid{aid}]asplit[ao][a];[a]{f}{flatten},setsar=1[vo]"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mpv::{Event, Mpv};

    #[test]
    fn graphs() {
        assert_eq!(Visualization::Off.graph(1, (640, 360)), None);
        let g = Visualization::Bars.graph(2, (640, 360)).unwrap();
        assert!(g.starts_with("[aid2]asplit[ao][a];[a]") && g.ends_with("[vo]"));
        assert_eq!(Visualization::OceanMist.next(), Visualization::Off);
    }

    #[test]
    fn sizes_follow_the_window() {
        // Small windows render 1:1, large ones are scaled down to the budget, the shape is kept.
        assert_eq!(Visualization::Bars.size_for((800.0, 600.0)), (800, 600));
        let (w, h) = Visualization::NeonMirror.size_for((2560.0, 1440.0));
        assert!(w * h <= 640 * 360 && (w as f32 / h as f32 - 16.0 / 9.0).abs() < 0.05);
        let (w, h) = Visualization::Swirl.size_for((700.0, 1400.0));
        assert!(h > w && w % 8 == 0 && h % 8 == 0);
    }

    /// Every graph must be accepted by FFmpeg and produce video (fed with a generated tone),
    /// in landscape, portrait and very wide windows.
    #[test]
    fn every_graph_builds() {
        for area in [(1280.0, 720.0), (500.0, 900.0), (1400.0, 260.0)] {
            for mode in Visualization::ALL.into_iter().skip(1) {
                let size = mode.size_for(area);
                let graph = mode.graph(1, size).unwrap();
                let mpv = Mpv::new(&[("vo", "null"), ("ao", "null"), ("lavfi-complex", &graph)]).unwrap();
                mpv.command(&["loadfile", "av://lavfi:sine=f=440:d=2"]);
                let mut result = None;
                for _ in 0..100 {
                    match mpv.wait_event(0.1) {
                        Some(Event::FileLoaded) => {
                            // Let a few frames through the graph.
                            std::thread::sleep(std::time::Duration::from_millis(300));
                            result = Some((mpv.get_i64("dwidth").unwrap_or(0), mpv.get_i64("dheight").unwrap_or(0)));
                            break;
                        }
                        Some(Event::EndFile { error: Some(e) }) => panic!("{mode:?} {size:?}: {e}"),
                        _ => {}
                    }
                }
                assert_eq!(result, Some((size.0 as i64, size.1 as i64)), "{mode:?} at {size:?}");
            }
        }
    }
}

#[cfg(test)]
mod dump {
    /// `VIS_DUMP=/path cargo test dump_graphs -- --ignored` writes "name|filter" lines for previews
    /// (VIS_W / VIS_H pick the area, 1280×720 by default).
    #[test]
    #[ignore]
    fn dump_graphs() {
        let path = std::env::var("VIS_DUMP").unwrap();
        let num = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let area = (num("VIS_W", 1280.0), num("VIS_H", 720.0));
        let lines: Vec<String> = super::Visualization::ALL
            .into_iter()
            .filter_map(|m| {
                let (w, h) = m.size_for(area);
                m.filter(w, h).map(|f| format!("{m:?}|{f}"))
            })
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }
}
