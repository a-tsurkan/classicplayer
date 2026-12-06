//! OS integration: reveal in the file manager, Trash, and MPC-HC's "After Playback" actions.

use std::process::Command;

use serde::{Deserialize, Serialize};

/// Shows the file selected in Finder / Explorer / the file manager.
pub fn reveal(path: &str) {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").args(["-R", path]).spawn()
    } else if cfg!(windows) {
        Command::new("explorer").arg(format!("/select,{path}")).spawn()
    } else {
        let dir = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        Command::new("xdg-open").arg(dir).spawn()
    };
    let _ = result;
}

/// Moves a file to the Trash / Recycle Bin (recoverable).
pub fn move_to_trash(path: &str) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum AfterPlayback {
    #[default]
    DoNothing,
    PlayNextInFolder,
    Rewind,
    Close,
    Exit,
    MonitorOff,
    Lock,
    Sleep,
    Hibernate,
    LogOff,
    Shutdown,
}

impl AfterPlayback {
    pub const ALL: [AfterPlayback; 11] = [
        Self::DoNothing,
        Self::PlayNextInFolder,
        Self::Rewind,
        Self::Close,
        Self::Exit,
        Self::MonitorOff,
        Self::Lock,
        Self::Sleep,
        Self::Hibernate,
        Self::LogOff,
        Self::Shutdown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DoNothing => "Do Nothing",
            Self::PlayNextInFolder => "Play Next File in the Folder",
            Self::Rewind => "Rewind",
            Self::Close => "Close File",
            Self::Exit => "Exit",
            Self::MonitorOff => "Turn Off the Monitor",
            Self::Lock => "Lock",
            Self::Sleep => "Sleep",
            Self::Hibernate => "Hibernate",
            Self::LogOff => "Log Off",
            Self::Shutdown => "Shut Down",
        }
    }

    /// Whether this OS offers the action.
    pub fn available(self) -> bool {
        !(cfg!(target_os = "macos") && self == Self::Hibernate)
    }

    /// Actions handled by the OS rather than the player.
    pub fn is_system(self) -> bool {
        matches!(self, Self::MonitorOff | Self::Lock | Self::Sleep | Self::Hibernate | Self::LogOff | Self::Shutdown)
    }

    /// Runs a system action (see [`Self::is_system`]).
    pub fn run_system(self) {
        let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
            match self {
                Self::MonitorOff | Self::Lock => ("pmset", vec!["displaysleepnow"]),
                Self::Sleep => ("pmset", vec!["sleepnow"]),
                Self::LogOff => ("osascript", vec!["-e", "tell application \"System Events\" to log out"]),
                Self::Shutdown => ("osascript", vec!["-e", "tell application \"System Events\" to shut down"]),
                _ => return,
            }
        } else if cfg!(windows) {
            match self {
                Self::MonitorOff => (
                    "powershell",
                    vec![
                        "-NoProfile",
                        "-Command",
                        "(Add-Type '[DllImport(\"user32.dll\")] public static extern int SendMessage(int h, int m, int w, int l);' -Name U -PassThru)::SendMessage(-1, 0x0112, 0xF170, 2)",
                    ],
                ),
                Self::Lock => ("rundll32.exe", vec!["user32.dll,LockWorkStation"]),
                Self::Sleep => ("rundll32.exe", vec!["powrprof.dll,SetSuspendState", "0,1,0"]),
                Self::Hibernate => ("shutdown", vec!["/h"]),
                Self::LogOff => ("shutdown", vec!["/l"]),
                Self::Shutdown => ("shutdown", vec!["/s", "/t", "0"]),
                _ => return,
            }
        } else {
            match self {
                Self::MonitorOff => ("xset", vec!["dpms", "force", "off"]),
                Self::Lock => ("loginctl", vec!["lock-session"]),
                Self::Sleep => ("systemctl", vec!["suspend"]),
                Self::Hibernate => ("systemctl", vec!["hibernate"]),
                Self::LogOff => ("loginctl", vec!["terminate-user", ""]),
                Self::Shutdown => ("systemctl", vec!["poweroff"]),
                _ => return,
            }
        };
        let mut command = Command::new(program);
        if program == "loginctl" && args.first() == Some(&"terminate-user") {
            command.arg("terminate-user").arg(std::env::var("USER").unwrap_or_default());
        } else {
            command.args(args);
        }
        let _ = command.spawn();
    }
}
