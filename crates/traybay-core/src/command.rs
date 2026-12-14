//! What the tray and the window ask of the host: plain data, apart from the
//! host that carries it out ([`crate::host`]), so a window without a host
//! (the web demo) speaks the same commands.

use crate::settings::{self, Channel};
use crate::update;

/// What the tray and the window ask of the host.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `start`, `stop`, `restart` or an action the manifest declares.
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
    /// Pinned apps are in the main view; unpinned ones sit behind one "N more"
    /// line. What is seen only: it never starts or stops the app (D32).
    SetPinned {
        app: String,
        pinned: bool,
    },
    /// The app's memory warning in MiB, or `None` to turn it off (D38).
    /// Outside `settings::MEMORY_WARNING_MB` it is refused.
    SetMemoryWarning {
        app: String,
        mb: Option<u64>,
    },
    SetLaunchAtSignIn(bool),
    SetNotifications(bool),
    SetUpdateChannel(Channel),
    /// The Updates choice: Install automatically, Ask me or Off (D72).
    SetUpdateMode(settings::UpdateMode),
    /// "Update notifications" (D72), apart from the problem notifications.
    SetUpdateNotifications(bool),
    /// One line per app instead of two, in the native window (D35).
    SetCompact(bool),
    /// The height the native window stops growing at (D35).
    SetWindowHeight(settings::WindowHeight),
    ReloadSettings,
    CheckUpdates,
    /// How installing an update goes (the app installs it).
    UpdateInstall(update::Install),
    /// The version the app has downloaded, verified and keeps ready for the
    /// next start, or `None` when it keeps none (D72).
    UpdateStaged(Option<String>),
    /// An install at start did not install this version; this one started
    /// instead (D72). `None` once that is settled.
    UpdateAutoFailed(Option<String>),
    /// The window opened or closed: sampling is faster while it is open.
    WindowOpen(bool),
    Shutdown,
    /// Tests only: the host thread panics, as a bug in it would.
    #[doc(hidden)]
    FailForTest,
}
