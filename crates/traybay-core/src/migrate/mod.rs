//! The move from N8 Tray to Traybay on a user's PC (docs/NATIVE-SWITCH.md,
//! "The data folder, on Windows" and "The install itself, on Windows";
//! removed in R3). The installer does the files and the Installed-apps
//! entry; the first start of `traybay.exe` does what the host owns:
//!
//! - [`ask_old_copies_to_exit`]: an N8 Tray still running (the native shell's
//!   or the Tauri app's single-instance names) is asked to exit;
//! - [`data`]: Traybay's own files move to `%LOCALAPPDATA%\Traybay`,
//!   journaled so a crash is finished by the next start;
//! - [`old_folder`]: once that move is done, the old data folder goes to the
//!   Recycle Bin when it holds only N8 Tray's own files, or stays, with a
//!   line in Details naming what is left;
//! - [`install::sign_in`]: the sign-in value `N8 Tray` goes when it starts
//!   our old exe (the host then writes `Traybay` as the user's setting says);
//! - [`leftovers`]: the old install folder, when only our files are left in
//!   it, and the Tauri app's WebView folders are deleted.
//!
//! Every old name the migration looks for is here, so ending it (R3) is
//! deleting this folder and its calls.

pub mod data;
pub mod install;
pub mod leftovers;
pub mod old_folder;

use std::path::{Path, PathBuf};
use std::time::Duration;

use tracing::{info, warn};

use crate::discovery::{Problem, ProblemKind};
use crate::folders::Folders;

/// The product's old name: the Installed-apps entry, the Start menu shortcut
/// and the sign-in value N8 Tray used.
pub const OLD_PRODUCT: &str = "N8 Tray";
/// The old exe names: the native shell's and the Tauri bundle's.
pub const OLD_EXES: [&str; 2] = ["n8tray.exe", "n8 tray.exe"];
/// The old install folder under `%LOCALAPPDATA%`.
pub const OLD_INSTALL_FOLDER: &str = "N8 Tray";
/// The folder N8 Tray kept its data in, under `%LOCALAPPDATA%`.
pub const OLD_FOLDER: &str = "N8Tray";
/// The Tauri app's identifier: its WebView data folder and its
/// single-instance objects are named after it.
pub const TAURI_IDENTIFIER: &str = "com.n8watkins.n8tray";
/// The old native shell's single-instance names: `N8TrayNative-<hash>`.
pub const OLD_INSTANCE_PREFIX: &str = "N8TrayNative-";
/// The PowerShell N8 Tray's single-instance mutex (D13). While it exists the
/// PowerShell tray may still write to the old folder: nothing is moved or
/// removed until it is gone (no PowerShell tray is known to still start).
pub const POWERSHELL_TRAY_MUTEX: &str = "Local\\N8Tray_SingleInstance";
/// Points the move at an old data folder other than the user's, for tests
/// (with `TRAYBAY_HOME`).
pub const OLD_HOME_ENV: &str = "TRAYBAY_OLD_HOME";

/// N8 Tray's data folder, and the runtime and modules folders contract 2
/// kept in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldFolders {
    pub base: PathBuf,
    pub modules: PathBuf,
    pub run: PathBuf,
}

impl OldFolders {
    /// The folders under one old data folder.
    pub fn under(base: &Path) -> OldFolders {
        OldFolders {
            base: base.to_path_buf(),
            modules: base.join("modules"),
            run: base.join("run"),
        }
    }

    /// The user's old folder, `%LOCALAPPDATA%\N8Tray` (N8 Tray had no
    /// install outside Windows that Traybay replaces, D46).
    pub fn for_user() -> Option<OldFolders> {
        if !cfg!(windows) {
            return None;
        }
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(|d| OldFolders::under(&PathBuf::from(d).join(OLD_FOLDER)))
    }

    /// The old folder for these folders: the user's when Traybay's folders
    /// are the user's own; in a home of its own (tests) only
    /// `TRAYBAY_OLD_HOME`, so a test never touches the real one.
    pub fn from_env(isolated: bool) -> Option<OldFolders> {
        if !isolated {
            return OldFolders::for_user();
        }
        std::env::var_os(OLD_HOME_ENV)
            .filter(|v| !v.is_empty())
            .map(|home| OldFolders::under(Path::new(&home)))
    }

    pub fn exists(&self) -> bool {
        self.base.is_dir()
    }
}

/// Whether the PowerShell N8 Tray runs in this session.
pub fn powershell_tray_running() -> bool {
    traybay_platform::single::mutex_exists(POWERSHELL_TRAY_MUTEX)
}

/// The single-instance name an N8 Tray native shell used for a runtime
/// folder (`N8TrayNative-<FNV-1a of the lower-case path>`), as Traybay's
/// own name is made.
pub fn old_instance_name(run: &std::path::Path) -> String {
    format!(
        "{OLD_INSTANCE_PREFIX}{:016x}",
        crate::util::fnv1a(run.to_string_lossy().to_lowercase().as_bytes())
    )
}

/// Asks an N8 Tray that still runs to exit, through its single-instance
/// names: the native shell of the old folder's home, and the Tauri app.
/// Returns false when one still runs after `wait`.
pub fn ask_old_copies_to_exit(old: &OldFolders, wait: Duration) -> bool {
    use traybay_platform::single::{self, Request, TauriCopy};
    let name = old_instance_name(&old.run);
    let mut gone = true;
    if single::is_running(&name) {
        info!("An earlier N8 Tray runs ({name}); asking it to exit");
        if single::send(&name, Request::Exit, wait) && !single::is_running(&name) {
            info!("The earlier N8 Tray exited");
        } else {
            warn!("The earlier N8 Tray did not exit when asked");
            gone = false;
        }
    }
    match single::tauri_copy_exit(TAURI_IDENTIFIER, wait) {
        TauriCopy::None => {}
        TauriCopy::Exited => info!("Asked the running N8 Tray (the Tauri app) to exit; it did"),
        TauriCopy::StillRunning { asked } => {
            warn!(
                "The N8 Tray Tauri app still runs{}",
                if asked {
                    " after it was asked to exit"
                } else {
                    " and could not be asked to exit"
                }
            );
            gone = false;
        }
    }
    gone
}

/// What the first start did, for the host.
#[derive(Debug, Default)]
pub struct Started {
    /// The apps the move stopped, to start again (`Options::start_first`).
    pub start_first: Vec<String>,
    /// Lines for Details (`Options::notices`).
    pub notices: Vec<Problem>,
}

/// What [`first_start_with`] asks of the system; tests pass their own.
pub struct Checks<'a> {
    /// Step hook of [`data::run`] (`TRAYBAY_TEST_MIGRATION_CRASH`).
    pub after: &'a mut dyn FnMut(data::Step) -> bool,
    /// Asks old copies to exit; false when one still runs.
    pub old_copies_gone: &'a mut dyn FnMut(&OldFolders) -> bool,
    /// Whether the PowerShell tray runs ([`powershell_tray_running`]).
    pub powershell_tray: &'a dyn Fn() -> bool,
    /// Removes the old sign-in value ([`install::sign_in`]).
    pub sign_in: &'a mut dyn FnMut(),
    /// Removes the old data folder so it can be got back
    /// (`traybay_platform::recycle::to_recycle_bin`).
    pub recycle: &'a dyn Fn(&Path) -> std::io::Result<()>,
}

/// Runs the first-start migration for `folders` (every start; it does
/// nothing once done and the old folder is gone). `after` is the test hook
/// of [`data::run`].
pub fn first_start(
    folders: &Folders,
    wait: Duration,
    after: &mut dyn FnMut(data::Step) -> bool,
) -> Started {
    let isolated = folders.isolated;
    first_start_with(
        folders,
        Checks {
            after,
            old_copies_gone: &mut |old| ask_old_copies_to_exit(old, wait),
            powershell_tray: &powershell_tray_running,
            sign_in: &mut || {
                if !isolated {
                    install::sign_in();
                }
            },
            recycle: &traybay_platform::recycle::to_recycle_bin,
        },
    )
}

/// [`first_start`] with its checks given. The old sign-in value goes only
/// once Traybay has the user's settings (no old folder, or the copy done):
/// while an old copy or the PowerShell tray keeps the move waiting, Traybay
/// runs on default settings, and removing the value then would leave
/// nothing to start at sign-in. The old folder goes only once the move is
/// done ([`old_folder`]).
pub fn first_start_with(folders: &Folders, checks: Checks<'_>) -> Started {
    let Checks {
        after,
        old_copies_gone,
        powershell_tray,
        sign_in,
        recycle,
    } = checks;
    let mut started = Started::default();
    let Some(old) = folders.old.clone() else {
        return started;
    };
    if !old.exists() {
        sign_in();
        return started;
    }
    // An old copy is asked to exit first: one started by hand after the move
    // may have written its sign-in value again.
    if !old_copies_gone(&old) {
        started.notices.push(waiting(&old));
        return started;
    }
    if powershell_tray() {
        info!(
            "The PowerShell N8 Tray runs ({POWERSHELL_TRAY_MUTEX}); Traybay starts without moving its files and tries again at the next start"
        );
        started.notices.push(waiting(&old));
        return started;
    }
    match data::run(&old, folders, after) {
        data::Outcome::Migrated { restart } => {
            started.start_first = restart;
            sign_in();
        }
        data::Outcome::Nothing | data::Outcome::AlreadyDone => sign_in(),
        data::Outcome::Waiting => {
            started.notices.push(waiting(&old));
            return started;
        }
        data::Outcome::Failed(e) => {
            started.notices.push(not_moved(&old, &e));
            return started;
        }
        data::Outcome::Interrupted(step) => {
            info!("The move stopped after {step:?} (test)");
            return started;
        }
    }
    if let Some(kept) = old_folder::remove(&old, folders, recycle) {
        started.notices.push(kept);
    }
    started
}

fn waiting(old: &OldFolders) -> Problem {
    Problem {
        file: old.base.clone(),
        id: None,
        kind: ProblemKind::Migration,
        message: "An earlier N8 Tray is still running, so your settings and history were not moved to Traybay yet: close it (right-click its tray icon, Exit), then start Traybay again".into(),
    }
}

/// The line in Details when a step of the move failed.
pub fn not_moved(old: &OldFolders, error: &str) -> Problem {
    Problem {
        file: old.base.clone(),
        id: None,
        kind: ProblemKind::Migration,
        message: format!(
            "Your N8 Tray files were not all moved to Traybay ({error}); Traybay tries again at the next start"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lease::HostLock;

    fn run(folders: &Folders, gone: bool, powershell: bool) -> (Started, u32) {
        let mut signed = 0;
        let started = first_start_with(
            folders,
            Checks {
                after: &mut |_| true,
                old_copies_gone: &mut |_| gone,
                powershell_tray: &move || powershell,
                sign_in: &mut || signed += 1,
                recycle: &|path| std::fs::remove_dir_all(path),
            },
        );
        (started, signed)
    }

    fn homes() -> (tempfile::TempDir, Folders, OldFolders) {
        let dir = tempfile::tempdir().unwrap();
        let old = OldFolders::under(&dir.path().join("N8Tray"));
        std::fs::create_dir_all(&old.run).unwrap();
        std::fs::write(
            old.base.join("settings.json"),
            r#"{ "startup": { "launchAtSignIn": true } }"#,
        )
        .unwrap();
        let mut folders = Folders::under(&dir.path().join("Traybay"));
        folders.old = Some(old.clone());
        (dir, folders, old)
    }

    /// While the move waits (an old copy holds the lock, will not exit, or
    /// the PowerShell tray runs), the old sign-in value stays: Traybay has
    /// no settings yet, and the old folder is not touched. Once the copy is
    /// done, the value goes, and so does the old folder.
    #[test]
    fn the_old_sign_in_value_goes_only_once_the_settings_are_here() {
        let (_dir, folders, old) = homes();
        let held = HostLock::acquire(&old.run).unwrap().unwrap();
        let (started, signed) = run(&folders, true, false);
        assert_eq!(signed, 0, "old lock held");
        assert_eq!(started.notices.len(), 1);
        drop(held);
        assert_eq!(
            run(&folders, false, false).1,
            0,
            "an old copy will not exit"
        );
        assert_eq!(run(&folders, true, true).1, 0, "the PowerShell tray runs");
        assert!(!folders.settings_file.exists());
        assert!(old.exists());
        let (started, signed) = run(&folders, true, false);
        assert_eq!(signed, 1);
        assert!(started.notices.is_empty(), "{:?}", started.notices);
        assert!(folders.settings_file.exists());
        assert!(!old.exists(), "only N8 Tray's own files: removed");
        // Later starts: done, and the value is checked again (an old copy
        // started by hand may have written it back).
        assert_eq!(run(&folders, true, false).1, 1);
    }

    #[test]
    fn no_old_folder_still_removes_the_old_value() {
        let dir = tempfile::tempdir().unwrap();
        let mut folders = Folders::under(&dir.path().join("Traybay"));
        folders.old = Some(OldFolders::under(&dir.path().join("N8Tray")));
        assert_eq!(run(&folders, true, false).1, 1);
    }

    /// Something Traybay does not know in the old folder: the move is done,
    /// the folder stays, and Details names what is left.
    #[test]
    fn an_unknown_file_keeps_the_old_folder_with_a_line_in_details() {
        let (_dir, folders, old) = homes();
        std::fs::write(old.base.join("notes.txt"), "mine").unwrap();
        let (started, _) = run(&folders, true, false);
        assert!(folders.settings_file.exists());
        assert!(old.base.join("notes.txt").is_file());
        assert_eq!(started.notices.len(), 1);
        assert_eq!(started.notices[0].kind, ProblemKind::Migration);
        assert!(
            started.notices[0].message.contains("notes.txt"),
            "{}",
            started.notices[0].message
        );
    }
}
