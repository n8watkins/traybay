//! The host's notifications as Windows toasts.
//!
//! The host already honours the "Notifications" setting before it sends an
//! `Event::Notify` (`traybay_core::host`), so every event that arrives here is
//! one the user wants. A toast needs a sender name, the AppUserModelID: the
//! installed copy uses the one on its Start menu shortcut (the installer,
//! `native/installer/traybay.nsi`), so the user's notification settings for
//! Traybay carry over. A copy in a home of its own (tests, `TRAYBAY_HOME`)
//! uses a test ID instead and never borrows the real sender's.
//!
//! A home of its own registers its test ID under the current user the first
//! time it shows a toast (Windows drops toasts from a sender it does not
//! know), and the real home logs a warning once if the installer's shortcut
//! is missing. A toast that fails is logged and nothing else.
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Once;

use tracing::{info, warn};
use traybay_core::folders::Folders;
use traybay_platform::toast::{self, Shown};

/// The AppUserModelID of the installer's Start menu shortcut.
pub const REAL_AUMID: &str = "dev.n8builds.traybay";
/// The sender of a copy running in a home of its own.
pub const TEST_AUMID: &str = "dev.n8builds.traybay.test";

/// The sender for a copy running with `folders`.
pub fn aumid(folders: &Folders) -> &'static str {
    if folders.isolated {
        TEST_AUMID
    } else {
        REAL_AUMID
    }
}

/// The installer's Start menu shortcut, which gives the real sender its
/// name (per user, under `%APPDATA%`).
fn shortcut(appdata: &Path) -> PathBuf {
    appdata
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Traybay.lnk")
}

/// Prepares the sender once per run: a home of its own registers the test
/// ID under the current user (Windows then knows the sender; it may still report it as unverified, since only a shortcut gives a sender a notification setting), the
/// real home checks that the installer's shortcut is there.
fn prepare(isolated: bool) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if isolated {
            if let Err(e) = toast::register_test_sender(TEST_AUMID, "Traybay (test home)") {
                warn!("The test sender could not be registered: {e}");
            }
        } else if cfg!(windows) {
            match std::env::var_os("APPDATA").map(PathBuf::from) {
                Some(appdata) if shortcut(&appdata).exists() => {}
                _ => warn!(
                    "The Start menu shortcut of Traybay is missing: Windows may drop its notifications until the installer is run again"
                ),
            }
        }
    });
}

/// Shows a toast without blocking the caller (WinRT runs on a thread of its
/// own, which Windows needs for a COM call).
pub fn show(folders: &Folders, title: &str, body: &str) {
    let aumid = aumid(folders);
    let isolated = folders.isolated;
    let (title, body) = (title.to_string(), body.to_string());
    let spawned = std::thread::Builder::new().name("toast".into()).spawn(move || {
        prepare(isolated);
        match toast::show(aumid, &title, &body) {
            Ok(Shown::Shown) => info!("Notification shown (sender {aumid}): {title}: {body}"),
            Ok(Shown::Blocked(why)) => {
                info!("Notification not shown ({why} for {aumid}): {title}: {body}")
            }
            // Windows could not say what the user set for this sender
            // (`ToastNotifier.Setting()` failed), which an installed copy
            // with its Start menu shortcut also meets: the toast went out.
            Ok(Shown::Unverified) => info!(
                "Notification handed over (sender {aumid}; its setting could not be read): {title}: {body}"
            ),
            Err(e) => warn!("Notification could not be shown: {e}: {title}: {body}"),
        }
    });
    if let Err(e) = spawned {
        warn!("Notification could not be shown: no thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_home_of_its_own_never_uses_the_installed_sender() {
        assert_eq!(aumid(&Folders::under(Path::new("/tmp/n8-a"))), TEST_AUMID);
    }

    #[test]
    fn the_shortcut_is_where_the_installer_puts_it() {
        let path = shortcut(Path::new("C:/Users/x/AppData/Roaming"));
        assert!(path.ends_with("Start Menu/Programs/Traybay.lnk"));
        let nsi = include_str!("../installer/traybay.nsi");
        assert!(nsi.contains("$SMPROGRAMS\\${PRODUCT_NAME}.lnk"));
    }

    #[test]
    fn the_installed_copy_uses_the_shortcuts_id() {
        let mut real = Folders::under(Path::new("/tmp/n8-a"));
        real.isolated = false;
        assert_eq!(aumid(&real), REAL_AUMID);
        let nsi = include_str!("../installer/traybay.nsi");
        assert!(nsi.contains(REAL_AUMID), "the installer names another ID");
    }
}
