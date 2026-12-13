//! Command-line options: the same as the 0.6.x app's, so its sign-in entry,
//! shortcut and update restart keep working (D47).
#![forbid(unsafe_code)]

/// What Traybay was started with.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Ask the running Traybay to exit (apps keep running).
    pub exit: bool,
    /// Started at sign-in.
    pub autostart: bool,
    /// Close the running Traybay's window.
    pub hide: bool,
    /// Open the window once started.
    pub show: bool,
    /// Wait for this process to exit first (Restart Traybay).
    pub restart_after: Option<u32>,
    /// Test builds only (the `test-updates` feature): install the update as
    /// a click would, once started. Other builds read it and do nothing.
    pub install_update: bool,
    /// Use the user's real Traybay folders even though this exe is not the
    /// installed one (`real_home::exe_may_use_real_home`): a developer's
    /// build, on purpose.
    pub real_home: bool,
    /// Ask the running Traybay to stop this app and wait until it has
    /// (`--stop-app <id>`, for installers); empty when no id followed.
    pub stop_app: Option<String>,
    /// Ask the running Traybay to start this app (`--start-app <id>`).
    pub start_app: Option<String>,
}

/// Reads the arguments after the program's name. Unknown ones are ignored,
/// as before.
pub fn parse(args: impl IntoIterator<Item = String>) -> Args {
    let mut out = Args::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--exit" | "-Exit" => out.exit = true,
            "--autostart" => out.autostart = true,
            "--hide" => out.hide = true,
            "--show" => out.show = true,
            "--restart-after" => out.restart_after = it.next().and_then(|p| p.parse().ok()),
            "--install-update" => out.install_update = true,
            "--real-home" => out.real_home = true,
            "--stop-app" => out.stop_app = Some(it.next().unwrap_or_default()),
            "--start-app" => out.start_app = Some(it.next().unwrap_or_default()),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(line: &str) -> Args {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn nothing_given_is_a_plain_start() {
        assert_eq!(parse_str(""), Args::default());
    }

    #[test]
    fn each_flag_is_read() {
        assert!(parse_str("--exit").exit);
        assert!(parse_str("-Exit").exit, "the PowerShell tray's spelling");
        assert!(parse_str("--real-home").real_home);
        assert!(!parse_str("--show").real_home);
        assert!(parse_str("--autostart").autostart);
        assert!(parse_str("--hide").hide);
        assert!(parse_str("--show").show);
        assert!(parse_str("--install-update").install_update);
        let all = parse_str("--autostart --show --hide --exit");
        assert!(all.autostart && all.show && all.hide && all.exit);
    }

    #[test]
    fn values_follow_their_flag() {
        assert_eq!(parse_str("--restart-after 4242").restart_after, Some(4242));
        assert_eq!(parse_str("--restart-after soon").restart_after, None);
        assert_eq!(parse_str("--restart-after").restart_after, None);
        assert_eq!(
            parse_str("--stop-app n8hotkeys").stop_app.as_deref(),
            Some("n8hotkeys")
        );
        assert_eq!(
            parse_str("--start-app n8hotkeys").start_app.as_deref(),
            Some("n8hotkeys")
        );
        assert_eq!(parse_str("--stop-app").stop_app.as_deref(), Some(""));
    }

    #[test]
    fn unknown_arguments_are_ignored() {
        let args = parse_str("--verbose --show extra");
        assert_eq!(
            args,
            Args {
                show: true,
                ..Args::default()
            }
        );
    }
}
