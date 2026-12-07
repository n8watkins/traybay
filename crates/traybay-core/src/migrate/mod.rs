//! The move from N8 Tray to Traybay on a user's PC (docs/NATIVE-SWITCH.md,
//! "The data folder, on Windows" and "The install itself, on Windows";
//! removed in R3). The installer does the files and the Installed-apps
//! entry; the first start of `traybay.exe` does what the host owns:
//!
//! - [`ask_old_copies_to_exit`]: an N8 Tray still running (the native shell's
//!   or the Tauri app's single-instance names) is asked to exit;
//! - [`data`]: Traybay's own files move to `%LOCALAPPDATA%\Traybay`,
//!   journaled so a crash is finished by the next start;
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

use std::time::Duration;

use tracing::{info, warn};

use crate::discovery::{Problem, ProblemKind};
use crate::folders::Folders;
use crate::legacy::OldFolders;

/// The product's old name: the Installed-apps entry, the Start menu shortcut
/// and the sign-in value N8 Tray used.
pub const OLD_PRODUCT: &str = "N8 Tray";
/// The old exe names: the native shell's and the Tauri bundle's.
pub const OLD_EXES: [&str; 2] = ["n8tray.exe", "n8 tray.exe"];
/// The old install folder under `%LOCALAPPDATA%`.
pub const OLD_INSTALL_FOLDER: &str = "N8 Tray";
/// The Tauri app's identifier: its WebView data folder and its
/// single-instance objects are named after it.
pub const TAURI_IDENTIFIER: &str = "com.n8watkins.n8tray";
/// The old native shell's single-instance names: `N8TrayNative-<hash>`.
pub const OLD_INSTANCE_PREFIX: &str = "N8TrayNative-";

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
    /// Step 4 is the host's: the apps' folders still have to move
    /// (`data::Outcome::MovePending`).
    pub move_pending: bool,
    /// The old host lock the move held, for the bridge to keep.
    pub old_lock: crate::host::OldLock,
}

/// What [`first_start_with`] asks of the system; tests pass their own.
pub struct Checks<'a> {
    /// Step hook of [`data::run`] (`TRAYBAY_TEST_MIGRATION_CRASH`).
    pub after: &'a mut dyn FnMut(data::Step) -> bool,
    /// Asks old copies to exit; false when one still runs.
    pub old_copies_gone: &'a mut dyn FnMut(&OldFolders) -> bool,
    /// Whether the PowerShell tray runs (`legacy::powershell_tray_running`).
    pub powershell_tray: &'a dyn Fn() -> bool,
    /// Removes the old sign-in value ([`install::sign_in`]).
    pub sign_in: &'a mut dyn FnMut(),
}

/// Runs the first-start migration for `folders` (every start; it does
/// nothing once done). `after` is the test hook of [`data::run`].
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
            powershell_tray: &crate::legacy::powershell_tray_running,
            sign_in: &mut || {
                if !isolated {
                    install::sign_in();
                }
            },
        },
    )
}

/// [`first_start`] with its checks given. The old sign-in value goes only
/// once Traybay has the user's settings (no old folder, or the copy done):
/// while an old copy or the PowerShell tray keeps the move waiting, Traybay
/// runs on default settings, and removing the value then would leave
/// nothing to start at sign-in.
pub fn first_start_with(folders: &Folders, checks: Checks<'_>) -> Started {
    let Checks {
        after,
        old_copies_gone,
        powershell_tray,
        sign_in,
    } = checks;
    let mut started = Started::default();
    let Some(old) = folders.bridge.clone() else {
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
            "The PowerShell N8 Tray runs ({}); Traybay starts without moving its files and tries again at the next start",
            crate::legacy::POWERSHELL_TRAY_MUTEX
        );
        started.notices.push(waiting(&old));
        return started;
    }
    let (outcome, lock) = data::run_holding(&old, folders, after);
    started.old_lock = crate::host::OldLock::new(lock);
    match outcome {
        data::Outcome::Migrated { restart } => {
            started.start_first = restart;
            sign_in();
        }
        data::Outcome::MovePending => {
            started.move_pending = true;
            sign_in();
        }
        data::Outcome::Nothing | data::Outcome::AlreadyDone => sign_in(),
        data::Outcome::Waiting => started.notices.push(waiting(&old)),
        data::Outcome::Failed(e) => started.notices.push(not_moved(&old, &e)),
        data::Outcome::Interrupted(step) => {
            info!("The move stopped after {step:?} (test)");
        }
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
        folders.bridge = Some(old.clone());
        (dir, folders, old)
    }

    /// While the move waits (an old copy holds the lock, will not exit, or
    /// the PowerShell tray runs), the old sign-in value stays: Traybay has
    /// no settings yet. Once the copy is done, it goes.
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
        let (started, signed) = run(&folders, true, false);
        assert_eq!(signed, 1);
        assert!(started.notices.is_empty());
        assert!(started.old_lock.is_held(), "the lock goes to the bridge");
        assert!(folders.settings_file.exists());
        drop(started);
        // Later starts: done, and the value is checked again (an old copy
        // started by hand may have written it back).
        assert_eq!(run(&folders, true, false).1, 1);
    }

    #[test]
    fn no_old_folder_still_removes_the_old_value() {
        let dir = tempfile::tempdir().unwrap();
        let mut folders = Folders::under(&dir.path().join("Traybay"));
        folders.bridge = Some(OldFolders::under(&dir.path().join("N8Tray")));
        assert_eq!(run(&folders, true, false).1, 1);
    }
}
