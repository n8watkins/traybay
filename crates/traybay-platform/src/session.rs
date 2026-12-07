//! The end of the user's session (sign-out, restart, shut down), and an
//! installer's Restart Manager asking the app to close.

/// Why Windows ends this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// An installer or uninstaller (the Restart Manager) closes the app to
    /// replace its files; the session goes on, and Windows does not end the
    /// process: the app must exit by itself.
    CloseApp,
    /// The user signs out.
    SignOut,
    /// Windows restarts or shuts down.
    ShutDown,
}

/// `ENDSESSION_CLOSEAPP`: the Restart Manager's close request.
const ENDSESSION_CLOSEAPP: isize = 0x0000_0001;
/// `ENDSESSION_LOGOFF`: a sign-out (bit 31 of the 32-bit flags).
const ENDSESSION_LOGOFF: isize = 0x8000_0000_u32 as isize;

impl End {
    /// The end that `WM_ENDSESSION`'s `lParam` flags name. A close request
    /// wins: Windows can send it with other flags, and the session goes on.
    pub fn from_flags(flags: isize) -> End {
        if flags & ENDSESSION_CLOSEAPP != 0 {
            End::CloseApp
        } else if flags & ENDSESSION_LOGOFF != 0 {
            End::SignOut
        } else {
            End::ShutDown
        }
    }
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            End::CloseApp => "An installer asks to close the app (Restart Manager)",
            End::SignOut => "The Windows session ends (sign-out)",
            End::ShutDown => "The Windows session ends (restart or shut down)",
        })
    }
}

/// Calls `on_end` when Windows ends the session or an installer's Restart
/// Manager closes the app (`WM_ENDSESSION`). Returns whether the watch runs
/// (one per process; `false` elsewhere).
///
/// `on_end` runs on a thread of its own, while Windows waits for it: at the
/// end of a session Windows may end the process as soon as it returns, so it
/// returns only once the app has done what it must; after
/// [`End::CloseApp`] Windows does not end the process, so the app exits by
/// itself. Either way it must finish within a few seconds.
pub fn watch_end(on_end: impl Fn(End) + Send + Sync + 'static) -> bool {
    #[cfg(windows)]
    {
        crate::win::session::watch_end(Box::new(on_end))
    }
    #[cfg(not(windows))]
    {
        let _ = on_end;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_name_the_end() {
        assert_eq!(End::from_flags(0), End::ShutDown);
        assert_eq!(End::from_flags(ENDSESSION_LOGOFF), End::SignOut);
        assert_eq!(End::from_flags(ENDSESSION_CLOSEAPP), End::CloseApp);
        // ENDSESSION_CRITICAL (0x40000000) is a shut down that cannot wait.
        assert_eq!(End::from_flags(0x4000_0000), End::ShutDown);
        assert_eq!(
            End::from_flags(ENDSESSION_CLOSEAPP | ENDSESSION_LOGOFF),
            End::CloseApp,
            "a close request wins"
        );
    }
}
