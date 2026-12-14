//! What a view may ask of Traybay besides showing another view (`Nav`): the
//! one public way from a view's `wire` to the host, the OS and the clipboard
//! (kit, owned by the shell). Every function here is safe to call from a
//! Slint callback: it hands the work to the shell on a later turn
//! (`session::defer`), and a reply comes back on the UI thread.
//!
//! Views pass only ids and keys, never a path, a URL or a command line: an
//! app's id, an action's id, an `open` key or a `menu` index, a setting's
//! key, a host target's name. The shell turns them into a host command or a
//! target the snapshot or Traybay's own folders name, with the checks of
//! `crate::commands`, and refuses anything else (D18).
//!
//! - [`send`] one [`Intent`]: a setting, a host command, Start at sign-in,
//!   an app's action, opening a host target or an app's item, installing an
//!   update.
//! - [`history`]: an app's (or every app's) memory and CPU from the day files,
//!   read on a worker thread; the reply comes back on the UI thread.
//! - [`warnings`] and [`status_text`]: what the status details show and copy.
//! - [`copy_status`] and [`copy`]: text on the clipboard, with a reply that
//!   says whether it worked.
#![forbid(unsafe_code)]

use traybay_core::command::Command;
use traybay_core::folders::Folders;
use traybay_core::model::{HistoryView, HostSnapshot, WarningView};

use super::router::Models;
use crate::commands::{self, Opened};

/// Something a view asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// An on-off setting: Traybay's (`launchAtSignIn`, `notifications`,
    /// `updateNotifications`, `betaUpdates`, `compact`) with no app, or an app's
    /// (`enabled`, `autoStart`, `hosted`, `pinned`) with its id
    /// (`commands::set_setting`).
    Setting {
        key: String,
        on: bool,
        app: Option<String>,
    },
    /// The window's height limit by preset name: `short`, `medium` or `tall`.
    WindowHeight(String),
    /// The Updates choice by name: `auto`, `ask` or `off` (D72).
    UpdateMode(String),
    /// An app's memory warning in MiB, or `None` to turn it off (D38):
    /// refused for an app the snapshot does not have and for a value outside
    /// `settings::MEMORY_WARNING_MB` (`commands::set_memory_warning`).
    MemoryWarning { app: String, mb: Option<u32> },
    /// `reloadSettings` or `checkUpdates` (`commands::host_command`).
    HostCommand(String),
    /// An action of an app, or of one of its components. One that asks to
    /// confirm is armed by the first press and runs on the second within 4 s
    /// (`view::confirm`); the armed state shows on the next fill.
    Action {
        app: String,
        action: String,
        component: Option<String>,
    },
    /// One of Traybay's own targets, by name.
    OpenHost(HostTarget),
    /// An app's `open` entry (`kind` `open`, by key) or `menu` line (`kind`
    /// `menu`, by index), as the tray menu opens them.
    OpenItem {
        app: String,
        kind: String,
        key: String,
    },
    /// Install the available update, or try again after it failed, as the
    /// tray menu's "Install update" does (`Shell::install_update`: until lane
    /// `switch` it installs only with `TRAYBAY_UPDATE_FEED` set, and opens the
    /// release page otherwise).
    InstallUpdate,
}

/// Traybay's own things a view may open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostTarget {
    /// The latest log file (or the logs folder).
    Log,
    /// Traybay's folder.
    Folder,
    /// The settings file (or Traybay's folder while there is none).
    SettingsFile,
    /// The available update's release page (what changed in it).
    ReleasePage,
}

impl HostTarget {
    /// By the name a view's `.slint` file passes: `log`, `folder`, `settings`
    /// or `release`.
    pub fn from_name(name: &str) -> Option<HostTarget> {
        Some(match name {
            "log" => HostTarget::Log,
            "folder" => HostTarget::Folder,
            "settings" => HostTarget::SettingsFile,
            "release" => HostTarget::ReleasePage,
            _ => return None,
        })
    }
}

/// What the shell does for an intent.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Send this to the host.
    Send(Command),
    /// Open this file, folder or URL (one the snapshot or Traybay's folders
    /// named, never one a view passed).
    Open(String),
    /// Press an app's action (`session::press_action`).
    Press {
        app: String,
        action: String,
        component: Option<String>,
    },
    /// Install the available update (`session::Host::install_update`).
    InstallUpdate,
}

/// Turns an intent into what the shell does, or says why not.
pub fn resolve(
    intent: Intent,
    snapshot: Option<&HostSnapshot>,
    folders: &Folders,
) -> Result<Effect, String> {
    match intent {
        Intent::Setting { key, on, app } => commands::set_setting(&key, on, app).map(Effect::Send),
        Intent::WindowHeight(name) => commands::set_window_height(&name).map(Effect::Send),
        Intent::UpdateMode(name) => commands::set_update_mode(&name).map(Effect::Send),
        Intent::MemoryWarning { app, mb } => {
            let snapshot = snapshot.ok_or("not ready")?;
            if !snapshot.apps.iter().any(|a| a.id == app) {
                return Err("no such app".into());
            }
            commands::set_memory_warning(app, mb.map(u64::from)).map(Effect::Send)
        }
        Intent::HostCommand(name) => commands::host_command(&name).map(Effect::Send),
        Intent::Action {
            app,
            action,
            component,
        } => {
            let snapshot = snapshot.ok_or("not ready")?;
            let found = snapshot
                .apps
                .iter()
                .find(|a| a.id == app)
                .ok_or("no such app")?;
            if !found.actions.iter().any(|a| a.id == action) {
                return Err(format!("no action {action}"));
            }
            Ok(Effect::Press {
                app,
                action,
                component,
            })
        }
        Intent::OpenHost(HostTarget::ReleasePage) => {
            commands::open_update(snapshot).map(Effect::Open)
        }
        // Only while the snapshot names a newer version, as the button shows:
        // one a check found, one kept ready, or one that failed at start
        // (Install now and Try again, D72).
        Intent::InstallUpdate => snapshot
            .and_then(|s| {
                let u = &s.update;
                u.available
                    .as_ref()
                    .or(u.staged.as_ref())
                    .or(u.auto_failed.as_ref())
            })
            .map(|_| Effect::InstallUpdate)
            .ok_or_else(|| "no update".into()),
        Intent::OpenHost(target) => {
            let name = match target {
                HostTarget::Log => "log",
                HostTarget::Folder => "folder",
                _ => "settings",
            };
            commands::open_host(folders, name).map(|p| Effect::Open(p.display().to_string()))
        }
        Intent::OpenItem { app, kind, key } => {
            match commands::open_item(snapshot, &app, &kind, &key)? {
                Opened::Target(target) => Ok(Effect::Open(target)),
                Opened::Command(command) => Ok(Effect::Send(command)),
            }
        }
    }
}

/// Asks the shell for `intent` on a later turn. What it cannot do goes to
/// the log as a warning; nothing comes back.
pub fn send(intent: Intent) {
    super::session::defer(move |h| super::session::intent(h, intent));
}

/// A history's span: today's "24 hours" and "7 days".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Day,
    Week,
}

impl Range {
    /// `day` or `week`, the names the host's history reads take.
    pub fn from_name(name: &str) -> Option<Range> {
        match name {
            "day" => Some(Range::Day),
            "week" => Some(Range::Week),
            _ => None,
        }
    }

    /// The hours read and the points they are cut into: 24 hours in
    /// 5-minute steps, 7 days in hourly steps (today's `history` command).
    pub fn hours_and_points(self) -> (u32, usize) {
        match self {
            Range::Day => (24, 288),
            Range::Week => (168, 168),
        }
    }
}

/// Whose history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryOf {
    /// Every app shown in Traybay, then Traybay itself (today's History).
    All,
    /// One app, or `traybay` for Traybay itself.
    App(String),
}

/// The ids a history reads, in the order to show them, as `History.tsx`
/// lists them: for `All`, every app shown in Traybay (`hosted`), then
/// `traybay`; for one app, its id if it is shown in Traybay (or `traybay`),
/// else none.
pub fn history_ids(snapshot: &HostSnapshot, of: &HistoryOf) -> Vec<String> {
    let shown = |id: &str| snapshot.apps.iter().any(|a| a.hosted && a.id == id);
    match of {
        HistoryOf::All => snapshot
            .apps
            .iter()
            .filter(|a| a.hosted)
            .map(|a| a.id.clone())
            .chain(std::iter::once("traybay".to_string()))
            .collect(),
        HistoryOf::App(id) if id == "traybay" || shown(id) => vec![id.clone()],
        HistoryOf::App(_) => Vec::new(),
    }
}

/// A history read, as it comes back to the view.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryReply {
    pub of: HistoryOf,
    pub range: Range,
    /// Each id's history, in `history_ids`' order.
    pub items: Vec<(String, HistoryView)>,
}

/// Reads the day files (on the worker thread).
pub fn read_history(
    dir: &std::path::Path,
    ids: &[String],
    range: Range,
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<(String, HistoryView)> {
    let (hours, points) = range.hours_and_points();
    ids.iter()
        .map(|id| {
            (
                id.clone(),
                traybay_core::history::read(dir, id, now, hours, points),
            )
        })
        .collect()
}

/// The callback a reply goes to, on the UI thread, with the window's models.
/// It runs inside the shell: it fills the view's model and asks the shell
/// for nothing (no `session::with`).
pub type Reply<T> = Box<dyn FnOnce(&dyn Models, T) + Send + 'static>;

/// Reads `of`'s history over `range` on a worker thread; `done` gets it on
/// the UI thread, if the window still exists then. A view that asked again
/// in between compares `of` and `range` with what it shows now. `done` is
/// always called while the window exists: with no items when there is
/// nothing to read (no such app, no snapshot yet, no thread).
pub fn history(
    of: HistoryOf,
    range: Range,
    done: impl FnOnce(&dyn Models, HistoryReply) + Send + 'static,
) {
    let done: Reply<HistoryReply> = Box::new(done);
    super::session::defer(move |h| super::session::history(h, of, range, done));
}

/// The last warnings and errors of the log, newest first (Recent warnings).
pub fn warnings() -> Vec<WarningView> {
    crate::recent::list()
}

/// The status as plain text, as Copy status copies it.
pub fn status_text(snapshot: &HostSnapshot) -> String {
    crate::report::status_text(snapshot, &warnings())
}

/// Copies the status (`status_text` of the latest snapshot); `done` gets
/// whether it worked ("Copied" or "Could not copy").
pub fn copy_status(done: impl FnOnce(&dyn Models, bool) + Send + 'static) {
    let done: Reply<bool> = Box::new(done);
    super::session::defer(move |h| super::session::copy_status(h, done));
}

/// Copies `text`; `done` gets whether it worked.
pub fn copy(text: String, done: impl FnOnce(&dyn Models, bool) + Send + 'static) {
    let done: Reply<bool> = Box::new(done);
    super::session::defer(move |h| super::session::copy(h, &text, done));
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use traybay_core::settings::{Channel, UpdateMode, WindowHeight};

    use super::*;
    use crate::tests::fixture;

    fn folders() -> Folders {
        Folders::under(Path::new("/tmp/traybay-native-intent-test"))
    }

    fn resolved(intent: Intent, s: &HostSnapshot) -> Result<Effect, String> {
        resolve(intent, Some(s), &folders())
    }

    fn setting(key: &str, on: bool, app: Option<&str>) -> Intent {
        Intent::Setting {
            key: key.into(),
            on,
            app: app.map(String::from),
        }
    }

    /// Every command the six screens need, by key.
    #[test]
    fn settings_and_host_commands_become_host_commands() {
        let s = fixture("busy");
        let send = |i| resolved(i, &s);
        assert_eq!(
            send(setting("pinned", false, Some("voicedock"))),
            Ok(Effect::Send(Command::SetPinned {
                app: "voicedock".into(),
                pinned: false
            }))
        );
        assert_eq!(
            send(setting("enabled", true, Some("voicedock"))),
            Ok(Effect::Send(Command::SetEnabled {
                app: "voicedock".into(),
                enabled: true
            }))
        );
        assert_eq!(
            send(setting("autoStart", true, Some("voicedock"))),
            Ok(Effect::Send(Command::SetAutoStart {
                app: "voicedock".into(),
                on: true
            }))
        );
        assert_eq!(
            send(setting("hosted", false, Some("voicedock"))),
            Ok(Effect::Send(Command::SetOwnIcon {
                app: "voicedock".into(),
                on: true
            }))
        );
        assert_eq!(
            send(setting("notifications", false, None)),
            Ok(Effect::Send(Command::SetNotifications(false)))
        );
        assert_eq!(
            send(setting("betaUpdates", true, None)),
            Ok(Effect::Send(Command::SetUpdateChannel(Channel::Beta)))
        );
        assert_eq!(
            send(setting("compact", true, None)),
            Ok(Effect::Send(Command::SetCompact(true)))
        );
        assert_eq!(
            send(Intent::WindowHeight("tall".into())),
            Ok(Effect::Send(Command::SetWindowHeight(WindowHeight::Tall)))
        );
        assert_eq!(
            send(Intent::HostCommand("checkUpdates".into())),
            Ok(Effect::Send(Command::CheckUpdates))
        );
        assert_eq!(
            send(Intent::HostCommand("reloadSettings".into())),
            Ok(Effect::Send(Command::ReloadSettings))
        );
        assert_eq!(
            send(Intent::MemoryWarning {
                app: "voicedock".into(),
                mb: Some(2048)
            }),
            Ok(Effect::Send(Command::SetMemoryWarning {
                app: "voicedock".into(),
                mb: Some(2048)
            }))
        );
        assert_eq!(
            send(Intent::MemoryWarning {
                app: "voicedock".into(),
                mb: None
            }),
            Ok(Effect::Send(Command::SetMemoryWarning {
                app: "voicedock".into(),
                mb: None
            }))
        );
        for (app, mb) in [
            ("voicedock", Some(0)),
            ("voicedock", Some(15)),
            ("nope", Some(1024)),
        ] {
            assert!(
                send(Intent::MemoryWarning {
                    app: app.into(),
                    mb
                })
                .is_err(),
                "{app} {mb:?}"
            );
        }
        assert!(
            resolve(
                Intent::MemoryWarning {
                    app: "voicedock".into(),
                    mb: None
                },
                None,
                &folders()
            )
            .is_err()
        );
        assert!(send(Intent::HostCommand("shutdown".into())).is_err());
        assert!(send(Intent::WindowHeight("500".into())).is_err());
        assert_eq!(
            send(Intent::UpdateMode("ask".into())),
            Ok(Effect::Send(Command::SetUpdateMode(UpdateMode::Ask)))
        );
        assert!(send(Intent::UpdateMode("sometimes".into())).is_err());
        assert_eq!(
            send(setting("updateNotifications", false, None)),
            Ok(Effect::Send(Command::SetUpdateNotifications(false)))
        );
        assert!(send(setting("anything", true, None)).is_err());
    }

    /// D47: the setting's key changes Start at sign-in; the host writes the
    /// entry from the setting.
    #[test]
    fn start_at_sign_in_changes_by_its_key() {
        let s = fixture("busy");
        for on in [true, false] {
            assert_eq!(
                resolved(setting("launchAtSignIn", on, None), &s),
                Ok(Effect::Send(Command::SetLaunchAtSignIn(on)))
            );
        }
    }

    #[test]
    fn actions_name_an_app_and_one_of_its_actions() {
        let s = fixture("busy");
        let vd = s.apps.iter().find(|a| a.id == "voicedock").unwrap();
        let stop = crate::view::format::row_action(vd).unwrap().id.clone();
        assert_eq!(
            resolved(
                Intent::Action {
                    app: "voicedock".into(),
                    action: stop.clone(),
                    component: None
                },
                &s
            ),
            Ok(Effect::Press {
                app: "voicedock".into(),
                action: stop,
                component: None
            })
        );
        let bad = |app: &str, action: &str| Intent::Action {
            app: app.into(),
            action: action.into(),
            component: None,
        };
        assert!(resolved(bad("voicedock", "rm -rf"), &s).is_err());
        assert!(resolved(bad("nope", "stop"), &s).is_err());
        assert!(
            resolve(bad("voicedock", "stop"), None, &folders()).is_err(),
            "not ready"
        );
    }

    /// Views name targets; the paths and URLs come from the snapshot and
    /// Traybay's folders.
    #[test]
    fn targets_are_named_never_passed() {
        let s = fixture("updating");
        let f = folders();
        assert_eq!(
            resolved(Intent::OpenHost(HostTarget::Folder), &s),
            Ok(Effect::Open(f.base().display().to_string()))
        );
        assert_eq!(
            resolved(Intent::OpenHost(HostTarget::Log), &s),
            Ok(Effect::Open(f.logs.display().to_string()))
        );
        let release = s.update.url.clone();
        assert_eq!(
            resolved(Intent::OpenHost(HostTarget::ReleasePage), &s).ok(),
            release.clone().map(Effect::Open)
        );
        // Install goes to the shell, which installs or opens the page.
        assert!(s.update.available.is_some());
        assert_eq!(
            resolved(Intent::InstallUpdate, &s),
            Ok(Effect::InstallUpdate)
        );
        let mut none = s.clone();
        none.update.available = None;
        assert_eq!(
            resolved(Intent::InstallUpdate, &none),
            Err("no update".into())
        );
        // Install now for an update kept ready, and Try again after one
        // failed at start, before a check has named it again (D72).
        for (staged, failed) in [(Some("0.3.0"), None), (None, Some("0.3.0"))] {
            let mut known = none.clone();
            known.update.staged = staged.map(Into::into);
            known.update.auto_failed = failed.map(Into::into);
            assert_eq!(
                resolved(Intent::InstallUpdate, &known),
                Ok(Effect::InstallUpdate)
            );
        }
        assert!(release.is_some());
        for name in ["log", "folder", "settings", "release"] {
            assert!(HostTarget::from_name(name).is_some(), "{name}");
        }
        for name in ["C:\\Windows", "https://example.com", "Log", ""] {
            assert_eq!(HostTarget::from_name(name), None, "{name}");
        }
        // An app's item, by key, through the tray menu's validation.
        let app = s
            .apps
            .iter()
            .find(|a| a.open.iter().any(|o| o.exists))
            .expect("the fixture has an app with an entry that exists");
        let entry = app.open.iter().find(|o| o.exists).unwrap();
        assert_eq!(
            resolved(
                Intent::OpenItem {
                    app: app.id.clone(),
                    kind: "open".into(),
                    key: entry.key.clone()
                },
                &s
            ),
            Ok(Effect::Open(entry.target.clone()))
        );
        assert!(
            resolved(
                Intent::OpenItem {
                    app: s.apps[0].id.clone(),
                    kind: "open".into(),
                    key: "C:\\Windows\\System32\\cmd.exe".into()
                },
                &s
            )
            .is_err()
        );
    }

    #[test]
    fn a_history_reads_todays_ids_and_ranges() {
        let s = fixture("busy");
        let all = history_ids(&s, &HistoryOf::All);
        let hosted: Vec<String> = s
            .apps
            .iter()
            .filter(|a| a.hosted)
            .map(|a| a.id.clone())
            .collect();
        assert_eq!(&all[..all.len() - 1], &hosted[..]);
        assert_eq!(all.last().map(String::as_str), Some("traybay"));
        assert_eq!(
            history_ids(&s, &HistoryOf::App("voicedock".into())),
            ["voicedock"]
        );
        assert_eq!(
            history_ids(&s, &HistoryOf::App("traybay".into())),
            ["traybay"]
        );
        assert!(history_ids(&s, &HistoryOf::App("../../etc".into())).is_empty());
        // An app with its own icon is not shown in Traybay: no history, as
        // today's `History.tsx` lists only `hosted` apps.
        let mut own = s.clone();
        own.apps
            .iter_mut()
            .find(|a| a.id == "voicedock")
            .unwrap()
            .hosted = false;
        assert!(history_ids(&own, &HistoryOf::App("voicedock".into())).is_empty());
        assert!(
            !history_ids(&own, &HistoryOf::All).contains(&"voicedock".to_string()),
            "nor among every app's"
        );
        assert_eq!(Range::from_name("day"), Some(Range::Day));
        assert_eq!(Range::from_name("week"), Some(Range::Week));
        assert_eq!(Range::from_name("month"), None);
        assert_eq!(Range::Day.hours_and_points(), (24, 288));
        assert_eq!(Range::Week.hours_and_points(), (168, 168));

        // Nothing recorded: one empty step series per id, in order.
        let dir = std::env::temp_dir().join(format!("s0b-history-{}", std::process::id()));
        let ids = vec!["voicedock".to_string(), "traybay".to_string()];
        let read = read_history(&dir, &ids, Range::Day, chrono::Utc::now());
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].0, "voicedock");
        assert_eq!(read[0].1.memory_mb.len(), 288);
        assert!(read[0].1.memory_mb.iter().all(|m| *m == 0.0));
    }

    #[test]
    fn the_status_text_is_copy_statuss() {
        let s = fixture("healthy");
        let text = status_text(&s);
        assert!(text.starts_with(&format!("Traybay {}: {}", s.version, s.headline)));
    }

    /// Writes the real clipboard, so only where asked (`TRAYBAY_CLIPBOARD_TEST`,
    /// set by CI's Windows runner): never on a PC someone is using.
    #[test]
    fn text_goes_on_the_clipboard() {
        if std::env::var("TRAYBAY_CLIPBOARD_TEST").as_deref() != Ok("1") {
            return;
        }
        let text = format!("Traybay clipboard test {} · é", std::process::id());
        traybay_platform::clipboard::set_text(None, &text).unwrap();
        assert_eq!(traybay_platform::clipboard::text(), Some(text));
    }
}
