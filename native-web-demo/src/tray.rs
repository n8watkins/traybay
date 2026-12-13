//! The one function of `native/src/tray.rs` the views reach (through
//! `view::intent`): the rest of that file is the Windows tray icon and its
//! menu, which have no place in a page. Same body as the native one.

use traybay_core::host::Command;
use traybay_core::model::HostSnapshot;

pub fn sign_in_command(snapshot: Option<&HostSnapshot>) -> Option<Command> {
    snapshot.map(|s| Command::SetLaunchAtSignIn(!s.settings.launch_at_sign_in))
}
