//! Player commands and their default key bindings — the counterpart of MPC-HC's `wmcmd` table.
//!
//! Menus, the keyboard and the mouse all go through [`Cmd`], so a shortcut shown in a menu is
//! always the one that triggers it. Bindings follow MPC-HC's defaults, with Ctrl becoming ⌘ on
//! macOS and a few macOS conventions kept (⌘W close, ⌘Q quit, ⌘F full screen).

use eframe::egui::{Event, Key, Modifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Cmd {
    // File
    OpenFile,
    OpenFolder,
    OpenUrl,
    OpenDisc,
    Reopen,
    CloseFile,
    SaveCopy,
    SaveImage,
    SaveImageAuto,
    SaveImageSubs,
    SaveThumbnails,
    LoadSubtitles,
    LoadAudio,
    Properties,
    OpenLocation,
    MoveToTrash,
    Exit,
    // View
    ToggleMenuBar,
    ToggleSeekBar,
    ToggleControls,
    ToggleInfo,
    ToggleStats,
    ToggleStatus,
    TogglePlaylist,
    ToggleGuide,
    PresetMinimal,
    PresetCompact,
    PresetNormal,
    Fullscreen,
    ExitFullscreen,
    Zoom25,
    Zoom50,
    Zoom100,
    Zoom200,
    ZoomAutoFit,
    ZoomAutoFitLarger,
    OsdTime,
    OsdFileName,
    FrameHalf,
    FrameNormal,
    FrameDouble,
    FrameStretch,
    FrameInside,
    FrameZoom1,
    FrameZoom2,
    FrameOutside,
    AspectNext,
    PnsIncSize,
    PnsDecSize,
    PnsIncWidth,
    PnsDecWidth,
    PnsIncHeight,
    PnsDecHeight,
    PnsLeft,
    PnsRight,
    PnsUp,
    PnsDown,
    PnsCenter,
    RotateCw,
    RotateCcw,
    FlipVertical,
    Mirror,
    PnsReset,
    OnTopAlways,
    Deinterlace,
    HwDec,
    Visualization,
    Options,
    Boss,
    // Play
    PlayPause,
    Stop,
    FrameStep,
    FrameBack,
    SeekFwdSmall,
    SeekBackSmall,
    SeekFwdMed,
    SeekBackMed,
    SeekFwdLarge,
    SeekBackLarge,
    SeekKeyFwd,
    SeekKeyBack,
    SeekStart,
    GoTo,
    RateInc,
    RateDec,
    RateReset,
    AudioDelayInc,
    AudioDelayDec,
    AudioShiftToggle,
    AbMarkA,
    AbMarkB,
    AbReset,
    AbCycle,
    RepeatCycle,
    ShuffleToggle,
    VolumeUp,
    VolumeDown,
    Mute,
    BoostInc,
    BoostDec,
    Normalize,
    AudioNext,
    AudioPrev,
    SubNext,
    SubPrev,
    SubOnOff,
    SubPrevLine,
    SubNextLine,
    SubDelayInc,
    SubDelayDec,
    SubSizeInc,
    SubSizeDec,
    SubPosUp,
    SubPosDown,
    SubOverrideStyle,
    ColorControls,
    BrightnessInc,
    BrightnessDec,
    ContrastInc,
    ContrastDec,
    HueInc,
    HueDec,
    SaturationInc,
    SaturationDec,
    ColorReset,
    // Navigate
    Next,
    Previous,
    NextFile,
    PreviousFile,
    AddFavorite,
    OrganizeFavorites,
    // Help
    Shortcuts,
    CommandLine,
    About,
}

impl Cmd {
    /// Name shown in the keyboard shortcuts list.
    pub fn title(self) -> &'static str {
        use Cmd::*;
        match self {
            OpenFile => "Open File",
            OpenFolder => "Open Folder",
            OpenUrl => "Open URL",
            OpenDisc => "Open DVD/BD",
            Reopen => "Reopen File",
            CloseFile => "Close",
            SaveCopy => "Save a Copy",
            SaveImage => "Save Image…",
            SaveImageAuto => "Save Image (auto)",
            SaveImageSubs => "Save Image with Subtitles (auto)",
            SaveThumbnails => "Save Thumbnails",
            LoadSubtitles => "Load Subtitles",
            LoadAudio => "Load Audio Track",
            Properties => "Properties",
            OpenLocation => "Open File Location",
            MoveToTrash => "Move File to Trash",
            Exit => "Exit",
            ToggleMenuBar => "Toggle Caption & Menu",
            ToggleSeekBar => "Toggle Seek Bar",
            ToggleControls => "Toggle Controls",
            ToggleInfo => "Toggle Information",
            ToggleStats => "Toggle Statistics",
            ToggleStatus => "Toggle Status",
            TogglePlaylist => "Toggle Playlist",
            ToggleGuide => "Toggle Program Guide",
            PresetMinimal => "View Minimal",
            PresetCompact => "View Compact",
            PresetNormal => "View Normal",
            Fullscreen => "Full Screen",
            ExitFullscreen => "Exit Full Screen",
            Zoom25 => "Zoom 25%",
            Zoom50 => "Zoom 50%",
            Zoom100 => "Zoom 100%",
            Zoom200 => "Zoom 200%",
            ZoomAutoFit => "Zoom Auto Fit",
            ZoomAutoFitLarger => "Zoom Auto Fit (Larger Only)",
            OsdTime => "OSD: Display Current Time",
            OsdFileName => "OSD: Show File Name",
            FrameHalf => "Video Frame: Half Size",
            FrameNormal => "Video Frame: Normal Size",
            FrameDouble => "Video Frame: Double Size",
            FrameStretch => "Video Frame: Stretch to Window",
            FrameInside => "Video Frame: Touch Window from Inside",
            FrameZoom1 => "Video Frame: Zoom 1",
            FrameZoom2 => "Video Frame: Zoom 2",
            FrameOutside => "Video Frame: Touch Window from Outside",
            AspectNext => "Next Aspect Ratio",
            PnsIncSize => "PnS Increase Size",
            PnsDecSize => "PnS Decrease Size",
            PnsIncWidth => "PnS Increase Width",
            PnsDecWidth => "PnS Decrease Width",
            PnsIncHeight => "PnS Increase Height",
            PnsDecHeight => "PnS Decrease Height",
            PnsLeft => "PnS Move Left",
            PnsRight => "PnS Move Right",
            PnsUp => "PnS Move Up",
            PnsDown => "PnS Move Down",
            PnsCenter => "PnS Center",
            RotateCw => "Rotate Clockwise",
            RotateCcw => "Rotate Counter-Clockwise",
            FlipVertical => "Flip Vertically",
            Mirror => "Mirror",
            PnsReset => "PnS Reset",
            OnTopAlways => "Always on Top",
            Deinterlace => "Deinterlace",
            HwDec => "Hardware Decoding",
            Visualization => "Next Visualization",
            Options => "Options",
            Boss => "Boss Key (Pause & Hide)",
            PlayPause => "Play/Pause",
            Stop => "Stop",
            FrameStep => "Frame Step",
            FrameBack => "Frame Step Back",
            SeekFwdSmall => "Jump Forward (small)",
            SeekBackSmall => "Jump Backward (small)",
            SeekFwdMed => "Jump Forward (medium)",
            SeekBackMed => "Jump Backward (medium)",
            SeekFwdLarge => "Jump Forward (large)",
            SeekBackLarge => "Jump Backward (large)",
            SeekKeyFwd => "Jump Forward (keyframe)",
            SeekKeyBack => "Jump Backward (keyframe)",
            SeekStart => "Jump to Beginning",
            GoTo => "Go To",
            RateInc => "Increase Rate",
            RateDec => "Decrease Rate",
            RateReset => "Reset Rate",
            AudioDelayInc => "Audio Delay +10 ms",
            AudioDelayDec => "Audio Delay −10 ms",
            AudioShiftToggle => "Audio Time Shift On/Off",
            AbMarkA => "A-B Repeat: Mark A",
            AbMarkB => "A-B Repeat: Mark B",
            AbReset => "A-B Repeat: Reset",
            AbCycle => "A-B Repeat: Set A / Set B / Clear",
            RepeatCycle => "Repeat: Cycle Modes",
            ShuffleToggle => "Shuffle Playlist",
            VolumeUp => "Volume Up",
            VolumeDown => "Volume Down",
            Mute => "Mute",
            BoostInc => "Volume Boost Increase",
            BoostDec => "Volume Boost Decrease",
            Normalize => "Normalize Volume",
            AudioNext => "Next Audio Track",
            AudioPrev => "Previous Audio Track",
            SubNext => "Next Subtitle Track",
            SubPrev => "Previous Subtitle Track",
            SubOnOff => "Subtitles On/Off",
            SubPrevLine => "Go to Previous Subtitle",
            SubNextLine => "Go to Next Subtitle",
            SubDelayInc => "Subtitle Delay +",
            SubDelayDec => "Subtitle Delay −",
            SubSizeInc => "Subtitle Size Increase",
            SubSizeDec => "Subtitle Size Decrease",
            SubPosUp => "Subtitle Position Up",
            SubPosDown => "Subtitle Position Down",
            SubOverrideStyle => "Override Subtitle Styles",
            ColorControls => "Color Controls",
            BrightnessInc => "Brightness Increase",
            BrightnessDec => "Brightness Decrease",
            ContrastInc => "Contrast Increase",
            ContrastDec => "Contrast Decrease",
            HueInc => "Hue Increase",
            HueDec => "Hue Decrease",
            SaturationInc => "Saturation Increase",
            SaturationDec => "Saturation Decrease",
            ColorReset => "Reset Color Settings",
            Next => "Next (Chapter / File)",
            Previous => "Previous (Chapter / File)",
            NextFile => "Next File",
            PreviousFile => "Previous File",
            AddFavorite => "Quick Add Favorite",
            OrganizeFavorites => "Organize Favorites",
            Shortcuts => "Keyboard Shortcuts",
            CommandLine => "Command Line Switches",
            About => "About",
        }
    }
}

pub const NONE: u8 = 0;
pub const CMD: u8 = 1;
pub const SHIFT: u8 = 2;
pub const ALT: u8 = 4;
/// The real Control key on macOS (elsewhere Ctrl is [`CMD`]).
pub const CTRL: u8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub key: Key,
    pub mods: u8,
}

impl Shortcut {
    pub fn label(&self) -> String {
        let mut s = String::new();
        if cfg!(target_os = "macos") {
            for (bit, sym) in [(CTRL, "⌃"), (ALT, "⌥"), (SHIFT, "⇧"), (CMD, "⌘")] {
                if self.mods & bit != 0 {
                    s.push_str(sym);
                }
            }
        } else {
            for (bit, name) in [(CMD, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
                if self.mods & bit != 0 {
                    s.push_str(name);
                }
            }
        }
        s.push_str(&key_label(self.key));
        s
    }
}

fn key_label(key: Key) -> String {
    let mac = cfg!(target_os = "macos");
    match key {
        Key::ArrowRight => "→".into(),
        Key::ArrowLeft => "←".into(),
        Key::ArrowUp => "↑".into(),
        Key::ArrowDown => "↓".into(),
        Key::PageUp => "PgUp".into(),
        Key::PageDown => "PgDn".into(),
        Key::Space => "Space".into(),
        Key::Enter => if mac { "↩".into() } else { "Enter".into() },
        Key::Escape => "Esc".into(),
        Key::Backspace => if mac { "⌫".into() } else { "Backspace".into() },
        Key::Delete => if mac { "⌦".into() } else { "Del".into() },
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::Backtick => "`".into(),
        Key::Plus => "+".into(),
        Key::Minus => "-".into(),
        Key::Equals => "=".into(),
        Key::Period => ".".into(),
        Key::Comma => ",".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::Slash => "/".into(),
        k => k.name().into(),
    }
}

fn mods_of(m: Modifiers) -> u8 {
    let mut bits = 0;
    if m.command {
        bits |= CMD;
    }
    if m.shift {
        bits |= SHIFT;
    }
    if m.alt {
        bits |= ALT;
    }
    if cfg!(target_os = "macos") && m.ctrl {
        bits |= CTRL;
    }
    bits
}

/// Keys whose character already implies Shift on common layouts.
fn shift_implied(key: Key) -> bool {
    matches!(
        key,
        Key::Plus | Key::Colon | Key::Pipe | Key::Questionmark | Key::Exclamationmark | Key::OpenCurlyBracket | Key::CloseCurlyBracket
    )
}

pub struct Keymap {
    bindings: Vec<(Cmd, Shortcut)>,
}

impl Keymap {
    pub fn new() -> Self {
        Self { bindings: default_bindings() }
    }

    /// The first (primary) shortcut of a command, for menus.
    pub fn label(&self, cmd: Cmd) -> String {
        self.bindings.iter().find(|(c, _)| *c == cmd).map(|(_, s)| s.label()).unwrap_or_default()
    }

    pub fn all(&self) -> &[(Cmd, Shortcut)] {
        &self.bindings
    }

    /// Commands triggered by this frame's key presses (exact modifier match, repeats included).
    pub fn commands_for(&self, events: &[Event]) -> Vec<Cmd> {
        let mut out = Vec::new();
        for event in events {
            let Event::Key { key, pressed: true, modifiers, .. } = event else { continue };
            let mut mods = mods_of(*modifiers);
            if shift_implied(*key) {
                mods &= !SHIFT;
            }
            if let Some((cmd, _)) = self.bindings.iter().find(|(_, s)| s.key == *key && s.mods == mods) {
                out.push(*cmd);
            }
        }
        out
    }
}

fn default_bindings() -> Vec<(Cmd, Shortcut)> {
    use Cmd::*;
    let mac = cfg!(target_os = "macos");
    let b = |cmd: Cmd, key: Key, mods: u8| (cmd, Shortcut { key, mods });
    let mut v = vec![
        // File
        b(OpenFile, Key::O, CMD),
        b(OpenFolder, Key::O, CMD | ALT),
        b(OpenUrl, Key::U, CMD),
        b(OpenDisc, Key::D, CMD),
        b(Reopen, Key::E, CMD),
        b(SaveImage, Key::I, ALT),
        b(SaveImageAuto, Key::F5, NONE),
        b(SaveImageAuto, Key::S, CMD | SHIFT),
        b(SaveImageSubs, Key::S, CMD | SHIFT | ALT),
        b(LoadSubtitles, Key::L, CMD),
        b(CloseFile, Key::W, CMD),
        b(CloseFile, Key::C, CMD),
        b(Properties, Key::I, CMD),
        b(Properties, Key::F1, SHIFT),
        b(OpenLocation, Key::R, CMD | SHIFT),
        b(Exit, Key::Q, CMD),
        b(Exit, Key::X, ALT),
        // View
        b(ToggleMenuBar, Key::Num0, CMD),
        b(ToggleSeekBar, Key::Num1, CMD),
        b(ToggleControls, Key::Num2, CMD),
        b(ToggleInfo, Key::Num3, CMD),
        b(ToggleStats, Key::Num4, CMD),
        b(ToggleStats, Key::J, CMD),
        b(ToggleStatus, Key::Num5, CMD),
        b(TogglePlaylist, Key::Num7, CMD),
        b(ToggleGuide, Key::Num8, CMD),
        b(PresetMinimal, Key::Num1, NONE),
        b(PresetCompact, Key::Num2, NONE),
        b(PresetNormal, Key::Num3, NONE),
        b(Fullscreen, Key::F, CMD),
        b(Fullscreen, Key::Enter, ALT),
        b(Fullscreen, Key::Enter, NONE),
        b(Fullscreen, Key::F11, NONE),
        b(ExitFullscreen, Key::Escape, NONE),
        b(Zoom25, Key::Backtick, ALT),
        b(Zoom50, Key::Num1, ALT),
        b(Zoom100, Key::Num2, ALT),
        b(Zoom200, Key::Num3, ALT),
        b(ZoomAutoFit, Key::Num4, ALT),
        b(ZoomAutoFitLarger, Key::Num5, ALT),
        b(OsdTime, Key::I, NONE),
        b(OsdFileName, Key::N, NONE),
        b(PnsIncSize, Key::Equals, ALT),
        b(PnsDecSize, Key::Minus, ALT),
        b(PnsReset, Key::Num0, ALT),
        b(PnsLeft, Key::ArrowLeft, CMD | ALT),
        b(PnsRight, Key::ArrowRight, CMD | ALT),
        b(PnsUp, Key::ArrowUp, CMD | ALT),
        b(PnsDown, Key::ArrowDown, CMD | ALT),
        b(PnsCenter, Key::Num5, CMD | ALT),
        b(OnTopAlways, Key::A, CMD),
        b(OnTopAlways, Key::T, CMD | SHIFT),
        b(Deinterlace, Key::D, SHIFT),
        b(Visualization, Key::V, NONE),
        b(Options, Key::O, NONE),
        b(Options, Key::Comma, CMD),
        b(Boss, Key::B, NONE),
        // Play
        b(PlayPause, Key::Space, NONE),
        b(Stop, Key::Period, NONE),
        b(FrameStep, Key::ArrowRight, CMD),
        b(FrameBack, Key::ArrowLeft, CMD),
        b(SeekFwdMed, Key::ArrowRight, NONE),
        b(SeekBackMed, Key::ArrowLeft, NONE),
        b(SeekKeyFwd, Key::ArrowRight, SHIFT),
        b(SeekKeyBack, Key::ArrowLeft, SHIFT),
        b(SeekFwdLarge, Key::ArrowRight, ALT),
        b(SeekBackLarge, Key::ArrowLeft, ALT),
        b(SeekFwdSmall, Key::ArrowRight, ALT | SHIFT),
        b(SeekBackSmall, Key::ArrowLeft, ALT | SHIFT),
        b(SeekStart, Key::Home, NONE),
        b(GoTo, Key::G, CMD),
        b(RateInc, Key::ArrowUp, CMD),
        b(RateDec, Key::ArrowDown, CMD),
        b(RateReset, Key::R, CMD),
        b(AudioDelayInc, Key::Plus, NONE),
        b(AudioDelayInc, Key::Equals, NONE),
        b(AudioDelayDec, Key::Minus, NONE),
        b(AbMarkA, Key::OpenBracket, NONE),
        b(AbMarkB, Key::CloseBracket, NONE),
        b(AbCycle, Key::L, NONE),
        b(RepeatCycle, Key::R, NONE),
        b(VolumeUp, Key::ArrowUp, NONE),
        b(VolumeDown, Key::ArrowDown, NONE),
        b(Mute, Key::M, NONE),
        b(Mute, Key::M, CTRL),
        b(AudioNext, Key::A, NONE),
        b(AudioPrev, Key::A, SHIFT),
        b(SubNext, Key::S, NONE),
        b(SubPrev, Key::S, SHIFT),
        b(SubOnOff, Key::W, NONE),
        b(SubPrevLine, Key::Y, NONE),
        b(SubNextLine, Key::U, NONE),
        b(SubDelayDec, Key::F1, NONE),
        b(SubDelayInc, Key::F2, NONE),
        b(SubDelayDec, Key::Z, NONE),
        b(SubDelayInc, Key::X, NONE),
        b(SubSizeInc, Key::Equals, CMD),
        b(SubSizeDec, Key::Minus, CMD),
        b(SubPosUp, Key::ArrowUp, CMD | SHIFT),
        b(SubPosDown, Key::ArrowDown, CMD | SHIFT),
        // Navigate
        b(Next, Key::PageDown, NONE),
        b(Previous, Key::PageUp, NONE),
        b(NextFile, Key::PageDown, CMD),
        b(PreviousFile, Key::PageUp, CMD),
        b(NextFile, Key::PageDown, SHIFT),
        b(PreviousFile, Key::PageUp, SHIFT),
        b(AddFavorite, Key::Q, SHIFT),
        // Help
        b(Shortcuts, Key::Questionmark, CMD),
        b(Shortcuts, Key::Slash, CMD | SHIFT),
    ];
    // Move to Trash: ⌘⌫ as in Finder on macOS, Delete elsewhere (MPC-HC's binding).
    v.push(if mac { b(MoveToTrash, Key::Backspace, CMD) } else { b(MoveToTrash, Key::Delete, NONE) });
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_shortcuts() {
        let keymap = Keymap::new();
        let all = keymap.all();
        for (i, (cmd, s)) in all.iter().enumerate() {
            for (other, t) in &all[i + 1..] {
                assert!(s != t, "{cmd:?} and {other:?} share {}", s.label());
            }
        }
    }

    #[test]
    fn exact_modifiers() {
        let keymap = Keymap::new();
        let press = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let shift = Modifiers { shift: true, ..Default::default() };
        let cmd = Modifiers::COMMAND;
        assert_eq!(keymap.commands_for(&[press(Key::ArrowRight, Modifiers::NONE)]), [Cmd::SeekFwdMed]);
        assert_eq!(keymap.commands_for(&[press(Key::ArrowRight, shift)]), [Cmd::SeekKeyFwd]);
        assert_eq!(keymap.commands_for(&[press(Key::ArrowRight, cmd)]), [Cmd::FrameStep]);
        assert_eq!(keymap.commands_for(&[press(Key::A, shift)]), [Cmd::AudioPrev]);
        assert_eq!(keymap.commands_for(&[press(Key::Plus, shift)]), [Cmd::AudioDelayInc]);
        assert!(keymap.commands_for(&[press(Key::K, Modifiers::NONE)]).is_empty());
    }
}
