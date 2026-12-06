//! Music visualizations (in the spirit of Winamp / Windows Media Player and modern music players),
//! drawn by FFmpeg's audio visualization filters inside mpv: the selected audio track is split,
//! one copy goes to the speakers, the other through the filter graph into the video output.
//!
//! The "stylish" modes are built at 640×360 (mpv scales them up on the GPU) with a cheap glow:
//! a blurred quarter-size copy screened over the picture, plus `lagfun` trails and a slowly
//! drifting rainbow tint. That keeps them around a third to half of one CPU core.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Visualization {
    /// No visualization: cover art if the file has one.
    Off,
    /// Winamp's classic segmented spectrum analyzer.
    #[default]
    Bars,
    /// Constant-Q spectrum with a scrolling sonogram (WMP "Bars and Waves"-like).
    Spectrum,
    /// Oscilloscope, one lane per channel.
    Oscilloscope,
    /// Scrolling spectrogram.
    Spectrogram,
    /// Stereo vector scope (WMP "Battery"-like).
    Scope,
    /// Glowing spectrum mirrored four ways, bass in the middle, colors drifting.
    NeonMirror,
    /// Spectrum bent into a ring of rays.
    Sunburst,
    /// Rotating stereo scope with trails (WMP "Ambience"-like).
    Ambience,
    /// Four-way mirrored rotating scope.
    Kaleidoscope,
    /// Waveform leaving glowing rainbow trails.
    Afterglow,
    /// Mirrored spectrogram curtain.
    Aurora,
    /// Stereo level meters.
    VuMeter,
}

/// Classic modes' size.
const W: u32 = 1280;
const H: u32 = 720;
/// Stylish modes' size (scaled up by mpv).
const SW: u32 = 640;
const SH: u32 = 360;

/// Screens a blurred quarter-size copy over the picture.
fn glow() -> String {
    format!(
        "format=gbrp,split[glow_a][glow_b];[glow_b]scale={}:{}:flags=fast_bilinear,boxblur=2:1,\
         scale={SW}:{SH}:flags=bilinear[glow_c];[glow_a][glow_c]blend=all_mode=screen",
        SW / 4,
        SH / 4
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

/// White constant-Q bars (no sonogram) of `w`×`h`, tinted with the rainbow.
fn rainbow_bars(w: u32, h: u32, base: u32, end: u32) -> String {
    format!(
        "showcqt=s={w}x{h}:fps=30:sono_h=0:bar_h={h}:axis_h=0:bar_g=1:bar_v=60:basefreq={base}:endfreq={end}:\
         cscheme=1|1|1|1|1|1,format=rgb24[bars_w];{};[bars_w][bars_tint]blend=all_mode=multiply",
        rainbow(w, h, "bars_tint")
    )
}

/// Upper half + its mirror image below.
fn mirror_down() -> &'static str {
    "split[mir_t][mir_m];[mir_m]vflip[mir_b];[mir_t][mir_b]vstack"
}

impl Visualization {
    pub const ALL: [Visualization; 13] = [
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
        }
    }

    /// Glowing, animated modes (shown in their own group in the menu).
    pub fn is_stylish(self) -> bool {
        matches!(
            self,
            Self::NeonMirror | Self::Sunburst | Self::Ambience | Self::Kaleidoscope | Self::Afterglow | Self::Aurora
                | Self::VuMeter
        )
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// The filter turning audio (`[a]`) into the picture; its output is unlabelled.
    fn filter(self) -> Option<String> {
        let glow = glow();
        Some(match self {
            Self::Off => return None,
            Self::Bars => {
                // A 40×20 analyzer, tinted green→yellow→red, blown up into segmented blocks.
                let (cols, rows) = (40, 20);
                format!(
                    "aformat=channel_layouts=mono,showfreqs=s={cols}x{rows}:rate=30:mode=bar:ascale=cbrt:fscale=log:\
                     win_size=2048:averaging=2:colors=white,format=rgb24[bars];\
                     color=c=black:s={cols}x{rows}:r=30,format=rgb24,\
                     geq=r='255*min(1\\,2*(1-Y/(H-1)))':g='255*min(1\\,2*Y/(H-1))':b=30[tint];\
                     [bars][tint]blend=all_mode=multiply,scale={W}x{H}:flags=neighbor,\
                     drawgrid=w={}:h={}:t=4:c=black",
                    W / cols,
                    H / rows
                )
            }
            Self::Spectrum => format!("showcqt=s={W}x{H}:fps=30:axis=0:bar_g=2:sono_g=4"),
            Self::Oscilloscope => {
                format!("showwaves=s={W}x{H}:rate=30:mode=p2p:split_channels=1:draw=full:colors=0x40ff80|0x40c0ff")
            }
            Self::Spectrogram => format!(
                "showspectrum=s={W}x{H}:slide=scroll:mode=combined:color=intensity:scale=cbrt:fscale=log:\
                 overlap=0.75:legend=0,fps=30"
            ),
            Self::Scope => format!(
                "avectorscope=s={W}x{H}:rate=30:zoom=1.5:draw=line:scale=sqrt:rc=80:gc=200:bc=255:rf=25:gf=8:bf=4"
            ),
            Self::NeonMirror => format!(
                // Quarter: bass at the left edge → flipped copy on the left puts bass in the middle.
                "{},split[nm_r][nm_l];[nm_l]hflip[nm_lf];[nm_lf][nm_r]hstack,{},{glow}",
                rainbow_bars(SW / 2, SH / 2, 30, 8000),
                mirror_down()
            ),
            Self::Sunburst => {
                // Bars of 360×180 wrapped around a ring (radius 50…178) with a precomputed polar map:
                // bass at the top, highs at the bottom, mirrored left and right.
                let r = "hypot(X-180\\,Y-180)";
                let ring = format!("between({r}\\,50\\,178)");
                let map = |expr: String, label: &str| {
                    format!(
                        "nullsrc=s=360x360:r=30:d=0.04,format=gray16le,geq=lum='if({ring}\\,{expr}\\,65535)',\
                         loop=loop=-1:size=1[{label}]"
                    )
                };
                format!(
                    "{}[sb_src];{};{};[sb_src][sb_x][sb_y]remap,lagfun=decay=0.85,pad={SW}:{SH}:140:0,{glow}",
                    rainbow_bars(360, 180, 40, 4000),
                    map("abs(atan2(X-180\\,180-Y))/PI*359".into(), "sb_x"),
                    map(format!("179-({r}-50)*179/128"), "sb_y"),
                )
            }
            Self::Ambience => format!(
                "avectorscope=s=360x360:rate=30:zoom=2:draw=line:scale=sqrt:rc=255:gc=255:bc=255:rf=60:gf=60:bf=60,\
                 rotate=a=t*0.3:c=black,format=gbrp,lagfun=decay=0.88,pad={SW}:{SH}:140:0[amb];{};\
                 [amb][amb_tint]blend=all_mode=multiply,{glow}",
                rainbow(SW, SH, "amb_tint")
            ),
            Self::Kaleidoscope => format!(
                // The top-left quarter of a rotating scope, mirrored so all four meet in the middle.
                "avectorscope=s={SW}x{SH}:rate=30:zoom=1.6:draw=line:scale=sqrt:rc=255:gc=255:bc=255:rf=40:gf=40:bf=40,\
                 rotate=a=t*0.5:c=black,crop={}:{}:0:0,format=gbrp,lagfun=decay=0.85,\
                 split[k_a][k_b];[k_b]hflip[k_bf];[k_a][k_bf]hstack,{}[kal];{};[kal][kal_tint]blend=all_mode=multiply,{glow}",
                SW / 2,
                SH / 2,
                mirror_down(),
                rainbow(SW, SH, "kal_tint")
            ),
            Self::Afterglow => format!(
                "showwaves=s={SW}x{SH}:rate=30:mode=line:scale=sqrt:colors=white:draw=full,format=gbrp,\
                 lagfun=decay=0.8[ag];{};[ag][ag_tint]blend=all_mode=multiply,{glow}",
                rainbow(SW, SH, "ag_tint")
            ),
            Self::Aurora => format!(
                "showspectrum=s={SW}x{}:slide=scroll:mode=combined:color=plasma:scale=sqrt:gain=0.6:fscale=log:overlap=0.5:\
                 legend=0,fps=30,{},{glow}",
                SH / 2,
                mirror_down()
            ),
            Self::VuMeter => format!(
                "showvolume=r=30:w=560:h=28:f=0.9:b=5:t=0:v=0:dm=1:dmc=white:ds=log:p=0.4,\
                 pad={SW}:{SH}:(ow-iw)/2:(oh-ih)/2,{glow}"
            ),
        })
    }

    /// mpv `lavfi-complex` graph for audio track `aid`, or `None` when off.
    pub fn graph(self, aid: i64) -> Option<String> {
        // The classic filters (showwaves, avectorscope, ...) draw on a transparent
        // background, which the VO would show as a checkerboard: flatten to RGB.
        // The stylish chains already end in an opaque gbrp blend.
        let flatten = if self.is_stylish() { "" } else { ",format=rgb24" };
        self.filter().map(|f| format!("[aid{aid}]asplit[ao][a];[a]{f}{flatten}[vo]"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mpv::{Event, Mpv};

    #[test]
    fn graphs() {
        assert_eq!(Visualization::Off.graph(1), None);
        let g = Visualization::Bars.graph(2).unwrap();
        assert!(g.starts_with("[aid2]asplit[ao][a];[a]") && g.ends_with("[vo]"));
        assert_eq!(Visualization::VuMeter.next(), Visualization::Off);
    }

    /// Every graph must be accepted by FFmpeg and produce video (fed with a generated tone).
    #[test]
    fn every_graph_builds() {
        for mode in Visualization::ALL.into_iter().skip(1) {
            let graph = mode.graph(1).unwrap();
            let mpv = Mpv::new(&[("vo", "null"), ("ao", "null"), ("lavfi-complex", &graph)]).unwrap();
            mpv.command(&["loadfile", "av://lavfi:sine=f=440:d=2"]);
            let mut result = None;
            for _ in 0..100 {
                match mpv.wait_event(0.1) {
                    Some(Event::FileLoaded) => {
                        // Let a few frames through the graph.
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        result = Some(mpv.get_i64("dwidth").unwrap_or(0) > 0);
                        break;
                    }
                    Some(Event::EndFile { error: Some(e) }) => panic!("{mode:?}: {e}"),
                    _ => {}
                }
            }
            assert_eq!(result, Some(true), "{mode:?} produced no video");
        }
    }
}

#[cfg(test)]
mod dump {
    /// `VIS_DUMP=/path cargo test dump_graphs -- --ignored` writes "name|filter" lines for previews.
    #[test]
    #[ignore]
    fn dump_graphs() {
        let path = std::env::var("VIS_DUMP").unwrap();
        let lines: Vec<String> = super::Visualization::ALL
            .into_iter()
            .filter_map(|m| m.filter().map(|f| format!("{m:?}|{f}")))
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }
}
