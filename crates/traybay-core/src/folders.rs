//! Where the host keeps things (spec section 2, plan 2.1).
//!
//! | | Windows | macOS | Linux |
//! |---|---|---|---|
//! | base | `%LOCALAPPDATA%\Traybay` | `~/Library/Application Support/Traybay` | `$XDG_DATA_HOME/traybay` |
//! | settings | `<base>\settings.json` | `<base>/settings.json` | `$XDG_CONFIG_HOME/traybay/settings.json` |
//! | logs, history, status | `<base>\logs`, `history`, `status.json` | same | under `$XDG_STATE_HOME/traybay` |
//!
//! `TRAYBAY_HOME` puts everything under one folder (tests, and trying a build
//! next to an installed tray); `TRAYBAY_RUN_DIR` and `TRAYBAY_MODULES_DIR`
//! override the two folders apps share (spec section 2).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    pub modules: PathBuf,
    /// `None` on Linux without `XDG_RUNTIME_DIR`: nothing can be hosted.
    pub run: Option<PathBuf>,
    pub apps: PathBuf,
    /// The host's private tools (`%TRAYBAY_TOOLS%`, contract 3 section 2).
    /// Traybay installs nothing here yet, but the contract names it, and a
    /// process an app's status names whose program is under it passes the
    /// location step of ownership (section 7.2, step 4; `host::location_ok`),
    /// as one inside the app's own `installDir` does. It stays: dropping it
    /// would refuse what contract 3 allows, and it is inside the user's own
    /// data folder, as `modules` is, while `installDir` may be any folder,
    /// so it trusts nothing a manifest could not already claim (D65).
    pub tools: PathBuf,
    pub history: PathBuf,
    pub logs: PathBuf,
    pub settings_file: PathBuf,
    /// The host's own status, rewritten every 10 s and on every level change.
    pub status_file: PathBuf,
    /// True when the folders are not the user's real ones (an override is
    /// set): tests, or a build tried next to the installed one.
    pub isolated: bool,
    /// The data folder from before the rename, which the first start moves
    /// from and then removes (`crate::migrate`, removed in R3): the user's
    /// own with the real folders, `TRAYBAY_OLD_HOME` in tests, none
    /// otherwise. Only with the host (feature `host`), which owns the move:
    /// a window without a host (the web demo) has no old folder.
    #[cfg(feature = "host")]
    pub old: Option<crate::migrate::OldFolders>,
}

impl Folders {
    /// Everything under one folder.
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
            #[cfg(feature = "host")]
            old: None,
        }
    }

    /// The folders for this user, with the environment's overrides.
    pub fn from_env() -> Option<Folders> {
        let env = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let mut folders = match env("TRAYBAY_HOME") {
            Some(home) => Folders::under(&home),
            None => Folders::default_for_user()?,
        };
        if let Some(run) = env("TRAYBAY_RUN_DIR") {
            folders.run = Some(run);
            folders.isolated = true;
        }
        if let Some(modules) = env("TRAYBAY_MODULES_DIR") {
            folders.modules = modules;
            folders.isolated = true;
        }
        #[cfg(feature = "host")]
        {
            folders.old = crate::migrate::OldFolders::from_env(folders.isolated);
        }
        Some(folders)
    }

    fn default_for_user() -> Option<Folders> {
        let modules = traybay_contract::paths::modules_dir()?;
        let run = traybay_contract::paths::run_dir();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)?;
        if cfg!(windows) || cfg!(target_os = "macos") {
            let base = modules.parent()?.to_path_buf();
            Some(Folders {
                modules,
                run,
                apps: base.join("apps"),
                tools: base.join("tools"),
                history: base.join("history"),
                logs: base.join("logs"),
                settings_file: base.join("settings.json"),
                status_file: base.join("status.json"),
                isolated: false,
                #[cfg(feature = "host")]
                old: None,
            })
        } else {
            let xdg = |name: &str, default: &str| {
                std::env::var_os(name)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(default))
                    .join("traybay")
            };
            let data = xdg("XDG_DATA_HOME", ".local/share");
            let state = xdg("XDG_STATE_HOME", ".local/state");
            let config = xdg("XDG_CONFIG_HOME", ".config");
            Some(Folders {
                modules,
                run,
                apps: data.join("apps"),
                tools: data.join("tools"),
                history: state.join("history"),
                logs: state.join("logs"),
                settings_file: config.join("settings.json"),
                status_file: state.join("status.json"),
                isolated: false,
                #[cfg(feature = "host")]
                old: None,
            })
        }
    }

    /// The base folder shown as "Open tray folder": where settings live.
    pub fn base(&self) -> &Path {
        self.settings_file.parent().unwrap_or(Path::new("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_one_folder() {
        let folders = Folders::under(Path::new("/t"));
        assert_eq!(folders.run.as_deref(), Some(Path::new("/t/run")));
        assert_eq!(folders.modules, Path::new("/t/modules"));
        assert_eq!(folders.base(), Path::new("/t"));
        assert!(folders.isolated);
    }
}
