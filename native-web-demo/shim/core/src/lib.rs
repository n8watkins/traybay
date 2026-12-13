//! traybay-core's window-facing half, compiled from the same files.
//!
//! Included as they are: `model`, `settings`, `util`, `history`, `alerts`,
//! `update`, `pins`. Stood in for (the only lines here that are not the
//! app's): `PRODUCT_NAME`, `host::Command` (it lives in `host.rs`, which is
//! the supervisor), `folders` (`Folders::under` only; the real file reaches
//! the PowerShell-tray migration) and `supervisor::round1`.
#![allow(dead_code, unused_imports, clippy::all)]

/// As traybay-core's `PRODUCT_NAME`.
pub const PRODUCT_NAME: &str = "Traybay";

#[path = "../../../../crates/traybay-core/src/alerts.rs"]
pub mod alerts;
#[path = "../../../../crates/traybay-core/src/history.rs"]
pub mod history;
#[path = "../../../../crates/traybay-core/src/model.rs"]
pub mod model;
#[path = "../../../../crates/traybay-core/src/pins.rs"]
pub mod pins;
#[path = "../../../../crates/traybay-core/src/settings.rs"]
pub mod settings;
#[path = "../../../../crates/traybay-core/src/update.rs"]
pub mod update;
#[path = "../../../../crates/traybay-core/src/util.rs"]
pub mod util;

pub mod supervisor {
    /// As traybay-core's `supervisor::round1`.
    pub fn round1(value: f64) -> f64 {
        (value * 10.0).round() / 10.0 + 0.0
    }
}

pub mod folders {
    use std::path::{Path, PathBuf};

    /// traybay-core's `Folders` (the fields the window reads) and `under`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Folders {
        pub modules: PathBuf,
        pub run: Option<PathBuf>,
        pub apps: PathBuf,
        pub tools: PathBuf,
        pub history: PathBuf,
        pub logs: PathBuf,
        pub settings_file: PathBuf,
        pub status_file: PathBuf,
        pub isolated: bool,
    }

    impl Folders {
        pub fn under(base: &Path) -> Folders {
            Folders {
                modules: base.join("modules"),
                run: Some(base.join("run")),
                apps: base.join("apps"),
                tools: base.join("tools"),
                history: base.join("history"),
                logs: base.join("logs"),
                settings_file: base.join("settings.json"),
                status_file: base.join("status.json"),
                isolated: true,
            }
        }

        pub fn base(&self) -> &Path {
            self.settings_file.parent().unwrap_or(Path::new("."))
        }
    }
}

pub mod host {
    use crate::settings::{self, Channel};
    use crate::update;

    /// A copy of traybay-core's `host::Command` (the full job moves it out
    /// of `host.rs` so both include one file).
    #[derive(Debug, Clone, PartialEq)]
    pub enum Command {
        Action {
            app: String,
            action: String,
            component: Option<String>,
        },
        SetEnabled {
            app: String,
            enabled: bool,
        },
        SetAutoStart {
            app: String,
            on: bool,
        },
        SetOwnIcon {
            app: String,
            on: bool,
        },
        SetPinned {
            app: String,
            pinned: bool,
        },
        SetMemoryWarning {
            app: String,
            mb: Option<u64>,
        },
        SetLaunchAtSignIn(bool),
        SetNotifications(bool),
        SetUpdateChannel(Channel),
        SetCheckUpdates(bool),
        SetCompact(bool),
        SetWindowHeight(settings::WindowHeight),
        ReloadSettings,
        CheckUpdates,
        UpdateInstall(update::Install),
        WindowOpen(bool),
        Shutdown,
        #[doc(hidden)]
        FailForTest,
    }
}
