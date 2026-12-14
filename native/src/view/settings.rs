//! Settings (`Settings.tsx` with `UpdateBanner.tsx`; lane: settings and
//! about, which owns this file, `ui/views/settings.slint`,
//! `ui/views/settings-model.slint` and `native/tests/goldens/view-settings/`).
//!
//! `fill` words today's switches and hints from the snapshot and puts the
//! apps of "Shown in Traybay" into one stable model, updated in place by app
//! id, so a refresh keeps the keyboard focus on the switch that has it. New
//! (D35): the Compact switch and the window height's three choices. Start at
//! sign-in is locked only when another program made the entry (D47). `wire`
//! connects what the view asks of the shell.
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use traybay_core::model::{HostSnapshot, SettingsView};

use super::format;
use super::intent::{self, HostTarget, Intent};
use super::list;
use super::router::{Ctx, Models};
use crate::ui::{GlyphName, OpenItem, SettingsApp, SettingsHeight};

/// The view's golden images (`router::Shot`); a shot that shows the whole
/// view has a height no setting has (`WHOLE`), for the picture only.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // The short window cuts the view and scrolls.
    super::router::Shot::of("busy", "busy"),
    whole("whole", "busy"),
    // Compact rows: the switch is on.
    super::router::Shot {
        compact: true,
        ..whole("compact", "busy")
    },
    // The window height's other two choices.
    super::router::Shot {
        stage: Some(stage_medium),
        ..whole("medium", "busy")
    },
    super::router::Shot {
        stage: Some(stage_tall),
        ..whole("tall", "busy")
    },
    // The sign-in entry is another program's: locked, with the reason.
    super::router::Shot {
        stage: Some(stage_foreign),
        ..whole("sign-in-foreign", "busy")
    },
    // The checks: an update on its way, one that failed, the last check
    // said so, updates off, beta on.
    whole("updating", "updating"),
    whole("update-failed", "updateFailed"),
    super::router::Shot {
        stage: Some(stage_checked),
        ..whole("checked", "busy")
    },
    super::router::Shot {
        stage: Some(stage_check_failed),
        ..whole("check-failed", "busy")
    },
    super::router::Shot {
        stage: Some(stage_updates_off),
        ..whole("updates-off", "busy")
    },
    // The Updates choice (D72): Ask me, an update kept ready for the next
    // start, and one that did not install at start.
    super::router::Shot {
        stage: Some(stage_updates_ask),
        ..whole("updates-ask", "busy")
    },
    super::router::Shot {
        stage: Some(stage_update_ready),
        ..whole("update-ready", "busy")
    },
    super::router::Shot {
        stage: Some(stage_update_auto_failed),
        ..whole("update-auto-failed", "busy")
    },
    super::router::Shot {
        stage: Some(stage_beta),
        ..whole("beta", "busy")
    },
    // An app the tray does not show, then the file with an error.
    super::router::Shot {
        stage: Some(stage_hidden),
        ..whole("not-shown", "busy")
    },
    super::router::Shot {
        stage: Some(stage_error),
        ..whole("error", "busy")
    },
    // No app at all: no "Shown in Traybay".
    whole("empty", "empty"),
];

/// The height limit of the pictures that show the whole view.
#[cfg(debug_assertions)]
const WHOLE: u32 = 1400;

#[cfg(debug_assertions)]
const fn whole(state: &'static str, fixture: &'static str) -> super::router::Shot {
    super::router::Shot {
        height: WHOLE,
        ..super::router::Shot::of(state, fixture)
    }
}

#[cfg(debug_assertions)]
fn stage_medium(stage: &mut super::router::Stage) {
    stage.snapshot.settings.window_height = "medium".into();
}

#[cfg(debug_assertions)]
fn stage_tall(stage: &mut super::router::Stage) {
    stage.snapshot.settings.window_height = "tall".into();
}

#[cfg(debug_assertions)]
fn stage_foreign(stage: &mut super::router::Stage) {
    stage.snapshot.settings.sign_in_foreign = true;
}

#[cfg(debug_assertions)]
fn stage_checked(stage: &mut super::router::Stage) {
    stage.snapshot.update.checked_at = Some("2026-11-26T16:01:00Z".into());
}

#[cfg(debug_assertions)]
fn stage_check_failed(stage: &mut super::router::Stage) {
    stage.snapshot.update.error = Some("could not reach github.com".into());
}

#[cfg(debug_assertions)]
fn stage_updates_off(stage: &mut super::router::Stage) {
    stage.snapshot.settings.update_mode = "off".into();
}

#[cfg(debug_assertions)]
fn stage_updates_ask(stage: &mut super::router::Stage) {
    stage.snapshot.settings.update_mode = "ask".into();
}

#[cfg(debug_assertions)]
fn stage_update_ready(stage: &mut super::router::Stage) {
    let u = &mut stage.snapshot.update;
    u.available = Some("0.3.0".into());
    u.url = Some("https://github.com/n8watkins/traybay/releases/tag/v0.3.0".into());
    u.staged = Some("0.3.0".into());
    u.checked_at = Some("2026-11-26T16:01:00Z".into());
}

#[cfg(debug_assertions)]
fn stage_update_auto_failed(stage: &mut super::router::Stage) {
    stage.snapshot.update.auto_failed = Some("0.3.0".into());
}

#[cfg(debug_assertions)]
fn stage_beta(stage: &mut super::router::Stage) {
    stage.snapshot.settings.update_channel = "beta".into();
}

#[cfg(debug_assertions)]
fn stage_hidden(stage: &mut super::router::Stage) {
    if let Some(app) = stage.snapshot.apps.get_mut(1) {
        app.hosted = false;
    }
}

#[cfg(debug_assertions)]
fn stage_error(stage: &mut super::router::Stage) {
    stage.snapshot.settings.error = Some(
        "expected a value at line 3 column 1; running on the last good copy of it, and nothing is saved until it is fixed and reloaded"
            .into(),
    );
}

/// The three choices of the window's height: the preset's name, its words
/// and its pixels (`commands::set_window_height`).
pub const HEIGHTS: [(&str, &str, u32); 3] = [
    ("short", "Short", 400),
    ("medium", "Medium", 500),
    ("tall", "Tall", 600),
];

/// What the sign-in switch says when it cannot be changed: today's wording
/// for an entry another program made.
pub fn sign_in_hint(name: &str) -> String {
    format!("Another program made this sign-in entry; {name} leaves it alone")
}

/// Whether Start at sign-in is locked: another program made the entry.
pub fn sign_in_locked(settings: &SettingsView) -> bool {
    settings.sign_in_foreign
}

/// The words under "Updates": what the choice does, and how the last check
/// went (D72). Ask me says what "Check for updates" said before it.
pub fn updates_hint(snapshot: &HostSnapshot, name: &str) -> String {
    let u = &snapshot.update;
    let auto = match snapshot.settings.update_mode.as_str() {
        "off" => return format!("{name} never looks for updates"),
        "auto" => true,
        _ => false,
    };
    if let Some(error) = &u.error {
        return format!("Last check: {error}");
    }
    if auto && let Some(staged) = &u.staged {
        return format!("{name} {staged} is ready; it installs the next time {name} starts");
    }
    if let Some(available) = &u.available {
        return format!("{name} {available} is available");
    }
    let installs = if auto {
        format!("an update installs the next time {name} starts, never while it runs")
    } else {
        "nothing installs without a click".into()
    };
    if u.checked_at.is_some() {
        format!("Up to date. Checked at start and once a day; {installs}")
    } else {
        format!("At start and once a day; {installs}")
    }
}

/// What today's banner says of a settings file that did not read; the host's
/// `error` already says what Traybay does about it (D66).
pub fn error_line(error: &str) -> String {
    format!("Settings file: {error}.")
}

/// The files links: the settings file, Reload, Traybay's folder and its log.
pub fn opens() -> Vec<OpenItem> {
    [
        ("settings", GlyphName::File, "Settings file"),
        ("reload", GlyphName::Restart, "Reload settings"),
        ("folder", GlyphName::Folder, "Tray folder"),
        ("log", GlyphName::File, "Tray log"),
    ]
    .into_iter()
    .map(|(key, glyph, text)| OpenItem {
        key: key.into(),
        glyph,
        text: text.into(),
        tooltip: Default::default(),
        enabled: true,
    })
    .collect()
}

pub fn heights(settings: &SettingsView) -> Vec<SettingsHeight> {
    HEIGHTS
        .iter()
        .map(|(id, text, px)| SettingsHeight {
            id: (*id).into(),
            text: (*text).into(),
            tooltip: format!("{px} px").into(),
            checked: settings.window_height == *id,
        })
        .collect()
}

pub fn apps(ctx: &mut Ctx) -> Vec<SettingsApp> {
    ctx.snapshot
        .apps
        .iter()
        .map(|a| SettingsApp {
            id: a.id.as_str().into(),
            name: a.name.as_str().into(),
            icon: ctx.icons.mark(&a.id, &a.name, a.icon.as_deref()),
            hint: if a.hosted {
                ""
            } else {
                "Uses its own tray icon"
            }
            .into(),
            hosted: a.hosted,
        })
        .collect()
}

/// Puts `items` in the model of `current` in place, or makes the first one.
fn sync_apps(ui: &dyn Models, items: Vec<SettingsApp>) {
    let model = ui.settings();
    let current = model.get_apps();
    match current.as_any().downcast_ref::<VecModel<SettingsApp>>() {
        Some(stable) => {
            list::sync(stable, items, |a| a.id.clone());
        }
        None => model.set_apps(ModelRc::from(Rc::new(VecModel::from(items)))),
    }
}

fn sync_heights(ui: &dyn Models, items: Vec<SettingsHeight>) {
    let model = ui.settings();
    let current = model.get_heights();
    match current.as_any().downcast_ref::<VecModel<SettingsHeight>>() {
        Some(stable) => {
            list::sync(stable, items, |h| h.id.clone());
        }
        None => model.set_heights(ModelRc::from(Rc::new(VecModel::from(items)))),
    }
}

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let s = ctx.snapshot;
    let settings = &s.settings;
    let name = super::PRODUCT;
    let m = ui.settings();
    let broken = settings.error.is_some();

    m.set_error(
        settings
            .error
            .as_deref()
            .map(error_line)
            .unwrap_or_default()
            .into(),
    );
    let locked = sign_in_locked(settings);
    m.set_sign_in_checked(settings.launch_at_sign_in);
    m.set_sign_in_enabled(!(locked || broken));
    m.set_sign_in_hint(
        if locked {
            sign_in_hint(name)
        } else {
            String::new()
        }
        .into(),
    );
    m.set_notifications(settings.notifications);
    m.set_notifications_enabled(!broken);
    // Off makes no check, so what needs one follows it (D72).
    let checks = settings.update_mode != "off";
    m.set_update_mode(settings.update_mode.as_str().into());
    m.set_update_mode_enabled(!broken);
    m.set_updates_hint(updates_hint(s, name).into());
    m.set_update_notifications(settings.update_notifications);
    m.set_update_notifications_enabled(!broken && checks);
    m.set_beta(settings.update_channel == "beta");
    m.set_beta_enabled(!broken && checks);
    m.set_check_now_shown(s.update.available.is_none() && s.update.staged.is_none());
    m.set_check_now_enabled(!broken && checks);

    match format::update_line(&s.update) {
        Some(line) => {
            let (secondary, primary) = format::update_buttons(&s.update, &line);
            m.set_update_shown(true);
            m.set_update_problem(line.problem);
            m.set_update_text(line.text.as_str().into());
            m.set_update_detail(line.detail.unwrap_or_default().into());
            m.set_update_progress(line.progress.map_or(-1.0, |p| p as f32));
            m.set_update_secondary(secondary.into());
            m.set_update_primary(primary.into());
        }
        None => {
            m.set_update_shown(false);
            m.set_update_problem(false);
            m.set_update_text("".into());
            m.set_update_detail("".into());
            m.set_update_progress(-1.0);
            m.set_update_secondary("".into());
            m.set_update_primary("".into());
        }
    }

    m.set_compact(settings.compact);
    m.set_window_enabled(!broken);
    m.set_apps_enabled(!broken);
    sync_heights(ui, heights(settings));
    sync_apps(ui, apps(ctx));
    m.set_version_line(format!("{name} {}", s.version).into());
}

/// What the view asks for with an Traybay switch.
pub fn setting_intent(key: &str, on: bool) -> Intent {
    Intent::Setting {
        key: key.into(),
        on,
        app: None,
    }
}

/// What one of the files links asks for.
pub fn open_intent(key: &str) -> Option<Intent> {
    Some(match key {
        "reload" => Intent::HostCommand("reloadSettings".into()),
        other => Intent::OpenHost(HostTarget::from_name(other).filter(|t| {
            matches!(
                t,
                HostTarget::Log | HostTarget::Folder | HostTarget::SettingsFile
            )
        })?),
    })
}

pub fn wire(ui: &dyn Models) {
    let m = ui.settings();
    // Set once: links made anew on every fill would take the keyboard focus
    // from them at each refresh.
    m.set_opens(ModelRc::from(Rc::new(VecModel::from(opens()))));
    m.on_setting(|key, on| intent::send(setting_intent(&key, on)));
    m.on_app_hosted(|id, on| {
        intent::send(Intent::Setting {
            key: "hosted".into(),
            on,
            app: Some(id.to_string()),
        })
    });
    m.on_window_height(|id| intent::send(Intent::WindowHeight(id.to_string())));
    m.on_update_mode_chosen(|id| intent::send(Intent::UpdateMode(id.to_string())));
    m.on_check_now(|| intent::send(Intent::HostCommand("checkUpdates".into())));
    m.on_open(|key| {
        if let Some(intent) = open_intent(&key) {
            intent::send(intent);
        }
    });
    m.on_update_secondary_clicked(|| intent::send(Intent::OpenHost(HostTarget::ReleasePage)));
    m.on_update_primary_clicked(|| intent::send(Intent::InstallUpdate));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    use crate::view::gallery::tests::tab_through;
    use crate::view::gallery::{Font, Look, ViewWindow, view_window};
    use crate::view::router::Shot;
    use slint::ComponentHandle;

    fn shot(state: &str) -> &'static Shot {
        SHOTS.iter().find(|s| s.state == state).unwrap()
    }

    fn window(state: &str) -> ViewWindow {
        let w = view_window(
            crate::ui::View::Settings,
            shot(state),
            Look::Light,
            Font::Test,
        )
        .unwrap();
        w.draw().unwrap();
        w
    }

    #[test]
    fn the_hints_say_todays_words() {
        // Ask me: what "Check for updates" said before D72.
        let mut s = fixture("busy");
        s.settings.update_mode = "ask".into();
        let name = "Traybay";
        assert_eq!(
            updates_hint(&s, name),
            "At start and once a day; nothing installs without a click"
        );
        s.update.checked_at = Some("x".into());
        assert_eq!(
            updates_hint(&s, name),
            "Up to date. Checked at start and once a day; nothing installs without a click"
        );
        s.update.available = Some("0.3.0".into());
        assert_eq!(updates_hint(&s, name), "Traybay 0.3.0 is available");
        s.update.error = Some("offline".into());
        assert_eq!(updates_hint(&s, name), "Last check: offline");
        // Install automatically, the default.
        let mut s = fixture("busy");
        assert_eq!(s.settings.update_mode, "auto");
        assert_eq!(
            updates_hint(&s, name),
            "At start and once a day; an update installs the next time Traybay starts, never while it runs"
        );
        s.update.checked_at = Some("x".into());
        assert_eq!(
            updates_hint(&s, name),
            "Up to date. Checked at start and once a day; an update installs the next time Traybay starts, never while it runs"
        );
        s.update.available = Some("0.3.0".into());
        assert_eq!(updates_hint(&s, name), "Traybay 0.3.0 is available");
        s.update.staged = Some("0.3.0".into());
        assert_eq!(
            updates_hint(&s, name),
            "Traybay 0.3.0 is ready; it installs the next time Traybay starts"
        );
        // Off.
        s.settings.update_mode = "off".into();
        assert_eq!(updates_hint(&s, name), "Traybay never looks for updates");
        assert_eq!(
            sign_in_hint(name),
            "Another program made this sign-in entry; Traybay leaves it alone"
        );
        assert_eq!(
            error_line("bad at line 3; running on the last good copy of it"),
            "Settings file: bad at line 3; running on the last good copy of it."
        );
    }

    /// Since the switch (D47) Start at sign-in is locked only when another
    /// program made the entry.
    #[test]
    fn start_at_sign_in_is_locked_only_for_another_programs_entry() {
        let mut s = fixture("busy").settings;
        assert!(!sign_in_locked(&s));
        s.sign_in_foreign = true;
        assert!(sign_in_locked(&s));
        // In the pictures: shown on and enabled, with no reason.
        let w = window("whole");
        let m = w.ui.settings();
        assert!(m.get_sign_in_checked());
        assert!(m.get_sign_in_enabled());
        assert_eq!(m.get_sign_in_hint(), "");
        w.ui.hide().unwrap();
        let w = window("sign-in-foreign");
        let m = w.ui.settings();
        assert!(!m.get_sign_in_enabled());
        assert_eq!(m.get_sign_in_hint(), sign_in_hint("Traybay"));
        w.ui.hide().unwrap();
    }

    #[test]
    fn the_new_window_settings_follow_the_snapshot() {
        let w = window("whole");
        let m = w.ui.settings();
        assert!(!m.get_compact());
        let choice: Vec<(String, bool)> = m
            .get_heights()
            .iter()
            .map(|h| (h.id.to_string(), h.checked))
            .collect();
        assert_eq!(
            choice,
            [
                ("short".to_string(), true),
                ("medium".to_string(), false),
                ("tall".to_string(), false)
            ]
        );
        w.ui.hide().unwrap();
        for (state, id) in [("medium", "medium"), ("tall", "tall")] {
            let w = window(state);
            let on: Vec<String> =
                w.ui.settings()
                    .get_heights()
                    .iter()
                    .filter(|h| h.checked)
                    .map(|h| h.id.to_string())
                    .collect();
            assert_eq!(on, [id]);
            w.ui.hide().unwrap();
        }
        let w = window("compact");
        assert!(w.ui.settings().get_compact());
        w.ui.hide().unwrap();
    }

    #[test]
    fn an_error_disables_the_switches_and_says_why() {
        let w = window("error");
        let m = w.ui.settings();
        assert!(m.get_error().starts_with("Settings file: expected a value"));
        assert!(!m.get_notifications_enabled());
        assert!(!m.get_update_mode_enabled());
        assert!(!m.get_update_notifications_enabled());
        assert!(!m.get_beta_enabled());
        assert!(!m.get_window_enabled());
        assert!(!m.get_apps_enabled(), "Shown in Traybay follows the file");
        w.ui.hide().unwrap();
        let w = window("not-shown");
        assert!(w.ui.settings().get_apps_enabled());
        w.ui.hide().unwrap();
        // Updates off: Beta, Check now and Update notifications follow.
        let w = window("updates-off");
        let m = w.ui.settings();
        assert!(!m.get_beta_enabled() && !m.get_check_now_enabled());
        assert!(!m.get_update_notifications_enabled());
        assert!(m.get_update_mode_enabled());
        assert_eq!(m.get_update_mode(), "off");
        w.ui.hide().unwrap();
        let w = window("updates-ask");
        let m = w.ui.settings();
        assert!(m.get_beta_enabled() && m.get_check_now_enabled());
        assert!(m.get_update_notifications_enabled());
        assert_eq!(m.get_update_mode(), "ask");
        w.ui.hide().unwrap();
    }

    #[test]
    fn shown_in_the_tray_lists_every_app_and_leaves_out_none_when_there_are_none() {
        let w = window("not-shown");
        let apps: Vec<SettingsApp> = w.ui.settings().get_apps().iter().collect();
        assert_eq!(apps.len(), w.snapshot.apps.len());
        assert!(apps[0].hosted && apps[0].hint.is_empty());
        assert!(!apps[1].hosted);
        assert_eq!(apps[1].hint, "Uses its own tray icon");
        w.ui.hide().unwrap();
        let w = window("empty");
        assert_eq!(w.ui.settings().get_apps().row_count(), 0);
        w.ui.hide().unwrap();
    }

    #[test]
    fn what_the_callbacks_ask_for_is_an_intent_by_keys() {
        assert_eq!(
            setting_intent("compact", true),
            Intent::Setting {
                key: "compact".into(),
                on: true,
                app: None
            }
        );
        assert_eq!(
            open_intent("reload"),
            Some(Intent::HostCommand("reloadSettings".into()))
        );
        assert_eq!(
            open_intent("settings"),
            Some(Intent::OpenHost(HostTarget::SettingsFile))
        );
        assert_eq!(
            open_intent("folder"),
            Some(Intent::OpenHost(HostTarget::Folder))
        );
        assert_eq!(open_intent("log"), Some(Intent::OpenHost(HostTarget::Log)));
        // Every key a switch of this view sends is one the shell takes.
        for key in [
            "notifications",
            "updateNotifications",
            "betaUpdates",
            "compact",
        ] {
            assert!(
                crate::commands::set_setting(key, true, None).is_ok(),
                "{key}"
            );
        }
        for (id, _, _) in HEIGHTS {
            assert!(crate::commands::set_window_height(id).is_ok(), "{id}");
        }
        // Not a file link: the release page has its own button.
        assert_eq!(open_intent("release"), None);
        assert_eq!(open_intent("nonsense"), None);
    }

    #[test]
    fn the_update_banner_follows_the_updates_state() {
        let w = window("updating");
        let m = w.ui.settings();
        assert!(m.get_update_shown() && !m.get_update_problem());
        assert_eq!(m.get_update_text(), "Downloading Traybay 0.3.0: 42%");
        assert_eq!(m.get_update_secondary(), "What's new");
        assert!(!m.get_check_now_shown());
        w.ui.hide().unwrap();
        let w = window("update-failed");
        let m = w.ui.settings();
        assert!(m.get_update_problem());
        assert_eq!(m.get_update_primary(), "Try again");
        assert_eq!(m.get_update_secondary(), "Release page");
        w.ui.hide().unwrap();
        // Kept ready for the next start, with Install now (D72).
        let w = window("update-ready");
        let m = w.ui.settings();
        assert!(m.get_update_shown() && !m.get_update_problem());
        assert_eq!(m.get_update_text(), "Traybay 0.3.0 is ready");
        assert_eq!(
            m.get_update_detail(),
            "It installs the next time Traybay starts"
        );
        assert_eq!(m.get_update_primary(), "Install now");
        assert!(!m.get_check_now_shown());
        w.ui.hide().unwrap();
        // Not installed at start: said, with Try again, before any check.
        let w = window("update-auto-failed");
        let m = w.ui.settings();
        assert!(m.get_update_shown() && m.get_update_problem());
        assert_eq!(m.get_update_text(), "Traybay 0.3.0 did not install");
        assert_eq!(m.get_update_primary(), "Try again");
        w.ui.hide().unwrap();
    }

    /// The Updates choice is one group and one Tab stop, as the window
    /// height is: Tab lands on the chosen one, the arrows move between the
    /// three without choosing, and Space chooses.
    #[test]
    fn the_arrow_keys_move_between_the_update_choices() {
        use slint::platform::Key;
        let stops = list_stops("whole");
        let w = window("whole");
        assert_eq!(w.ui.settings().get_update_mode(), "auto");
        for _ in 0..stops[UPDATES_STOP].0 {
            tab(&w);
        }
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = asked.clone();
        w.ui.settings()
            .on_update_mode_chosen(move |id| log.borrow_mut().push(id.to_string()));
        let auto = press(&w, Key::Home.into());
        assert_eq!(auto, stops[UPDATES_STOP].1, "Tab landed on the chosen one");
        let ask = press(&w, Key::RightArrow.into());
        let off = press(&w, Key::End.into());
        assert!(
            auto.1 == ask.1 && ask.1 == off.1 && auto.0 < ask.0 && ask.0 < off.0,
            "{auto:?} {ask:?} {off:?}"
        );
        assert_eq!(press(&w, Key::LeftArrow.into()), ask);
        assert!(asked.borrow().is_empty(), "moving chose nothing");
        press(&w, " ".into());
        assert_eq!(*asked.borrow(), ["ask"]);
        // Choosing the chosen one asks for nothing.
        press(&w, Key::Home.into());
        press(&w, " ".into());
        assert_eq!(*asked.borrow(), ["ask"]);
        // Tab leaves the group for Update notifications.
        assert_eq!(tab(&w), stops[UPDATES_STOP + 1].1);
        w.ui.hide().unwrap();
    }

    /// Presses Tab and says where the focus went: (x, top, in the list).
    fn tab(w: &ViewWindow) -> (f32, f32, bool) {
        press(w, slint::platform::Key::Tab.into())
    }

    /// Presses a key and says where the focus is: (x, top, in the list).
    fn press(w: &ViewWindow, text: slint::SharedString) -> (f32, f32, bool) {
        use slint::platform::WindowEvent;
        w.window
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.window.dispatch_event(WindowEvent::KeyReleased { text });
        w.draw().unwrap();
        let r = w.ui.focus_probe();
        (
            r.get_focused_x(),
            r.get_focused_top(),
            !r.get_focused_in_bar(),
        )
    }

    /// The list's controls in Tab order, each with the number of Tabs that
    /// reach it from a new window. The first Tab goes to the view's top (its
    /// title, for a screen reader), which is no control, then the title
    /// bar's; after the last control Tab goes to the top again, where the
    /// probe still says where the last control was.
    fn list_stops(state: &str) -> Vec<(usize, (f32, f32, bool))> {
        let w = window(state);
        let mut out: Vec<(usize, (f32, f32, bool))> = Vec::new();
        let mut before = None;
        for n in 1..=80 {
            let at = tab(&w);
            if before == Some(at) || (!at.2 && !out.is_empty()) {
                break;
            }
            before = Some(at);
            if at.2 && at.1 > 0.0 {
                out.push((n, at));
            }
        }
        w.ui.hide().unwrap();
        out
    }

    /// The list's stop of the Updates choice: after Start at sign-in and
    /// Notifications.
    const UPDATES_STOP: usize = 2;

    /// The list's stop of the window height's group: after Start at sign-in,
    /// Notifications, Updates, Update notifications, Beta, Check now and
    /// View.
    const HEIGHTS_STOP: usize = 7;

    /// The list's stops: Start at sign-in (D47), Notifications, Updates (one
    /// stop), Update notifications, Beta, Check now, View (one stop), the
    /// window height (one stop), the apps' switches, the four files links
    /// and the version line.
    #[test]
    fn the_list_takes_the_focus_in_todays_order() {
        let stops = list_stops("whole");
        let apps = fixture("busy").apps.len();
        assert_eq!(stops.len(), 1 + 5 + 1 + 1 + apps + 4 + 1, "{stops:?}");
        let tops: Vec<f32> = stops.iter().map(|s| s.1.1).collect();
        assert!(tops.windows(2).all(|t| t[0] <= t[1]), "{tops:?}");
    }

    /// The window height's three choices are one group and one Tab stop: Tab
    /// lands on the chosen height, the arrow keys, Home and End move the
    /// focus between them without choosing, and each stays a toggle that
    /// says whether it is the one chosen.
    #[test]
    fn the_arrow_keys_move_between_the_window_heights() {
        use slint::platform::Key;
        let stops = list_stops("whole");
        let first = HEIGHTS_STOP;
        let w = window("whole");
        for _ in 0..stops[first].0 {
            tab(&w);
        }
        // Tab landed on the chosen height; Home, End and the arrows find
        // the other two, in one row.
        let chosen = w.snapshot.settings.window_height.to_string();
        let at_start = {
            let r = w.ui.focus_probe();
            (
                r.get_focused_x(),
                r.get_focused_top(),
                !r.get_focused_in_bar(),
            )
        };
        assert_eq!(at_start, stops[first].1);
        let short = press(&w, Key::Home.into());
        let tall = press(&w, Key::End.into());
        let medium = press(&w, Key::LeftArrow.into());
        assert!(
            short.1 == medium.1 && medium.1 == tall.1 && short.0 < medium.0 && medium.0 < tall.0,
            "{short:?} {medium:?} {tall:?}"
        );
        let landed = match chosen.as_str() {
            "short" => short,
            "tall" => tall,
            _ => medium,
        };
        assert_eq!(at_start, landed, "Tab lands on the chosen height {chosen}");
        w.ui.hide().unwrap();

        let w = window("whole");
        for _ in 0..stops[first].0 {
            tab(&w);
        }
        let asked = Rc::new(std::cell::Cell::new(0));
        let count = asked.clone();
        w.ui.settings()
            .on_window_height(move |_| count.set(count.get() + 1));
        press(&w, Key::Home.into());
        assert_eq!(press(&w, Key::RightArrow.into()), medium);
        assert_eq!(press(&w, Key::DownArrow.into()), tall);
        assert_eq!(
            press(&w, Key::RightArrow.into()),
            tall,
            "it stays on the last"
        );
        assert_eq!(press(&w, Key::LeftArrow.into()), medium);
        assert_eq!(press(&w, Key::UpArrow.into()), short);
        assert_eq!(press(&w, Key::End.into()), tall);
        assert_eq!(press(&w, Key::Home.into()), short);
        assert_eq!(asked.get(), 0, "moving chose nothing");
        // Space chooses the one with the focus.
        assert_eq!(press(&w, Key::RightArrow.into()), medium);
        assert_eq!(press(&w, " ".into()), medium);
        assert_eq!(asked.get(), 1);
        // Tab leaves the group for the next control, from any of the three.
        assert_eq!(press(&w, Key::End.into()), tall);
        assert_eq!(tab(&w), stops[first + 1].1);
        w.ui.hide().unwrap();
    }

    /// Tab goes through the group in one stop, and Shift+Tab from the next
    /// control comes back to the chosen height, never to the others.
    #[test]
    fn the_window_height_is_a_single_tab_stop() {
        let stops = list_stops("whole");
        let (heights, next) = (stops[HEIGHTS_STOP], stops[HEIGHTS_STOP + 1]);
        // Compact, the height group and the first app are consecutive stops
        // in their own right: the group's three buttons add none.
        assert_eq!(heights.0 + 1, next.0, "{stops:?}");
        assert!(heights.1.1 < next.1.1, "{stops:?}");
        // Shift+Tab from the next control lands on the group's stop.
        let w = window("whole");
        for _ in 0..next.0 {
            tab(&w);
        }
        let shift_tab = {
            use slint::platform::{Key, WindowEvent};
            w.window.dispatch_event(WindowEvent::KeyPressed {
                text: Key::Shift.into(),
            });
            let back = press(&w, Key::Tab.into());
            w.window.dispatch_event(WindowEvent::KeyReleased {
                text: Key::Shift.into(),
            });
            back
        };
        assert_eq!(shift_tab, heights.1);
        w.ui.hide().unwrap();
    }

    /// Tab lands on the chosen height, whichever it is, and on the first
    /// when the host sent a height that is none of the three, so the group
    /// is never skipped; Tab goes on from there to the next control.
    #[test]
    fn tab_lands_on_the_chosen_height_or_the_first() {
        use slint::platform::Key;
        let stops = list_stops("whole");
        for (sent, want) in [("short", 0), ("medium", 1), ("tall", 2), ("huge", 0)] {
            let mut w = window("whole");
            w.snapshot.settings.window_height = sent.into();
            w.router.fill(&w.ui, &w.snapshot);
            w.draw().unwrap();
            for _ in 0..stops[HEIGHTS_STOP].0 {
                tab(&w);
            }
            let r = w.ui.focus_probe();
            let at = (
                r.get_focused_x(),
                r.get_focused_top(),
                !r.get_focused_in_bar(),
            );
            let short = press(&w, Key::Home.into());
            let medium = press(&w, Key::RightArrow.into());
            let tall = press(&w, Key::End.into());
            assert_eq!(at, [short, medium, tall][want], "{sent}");
            assert_eq!(tab(&w), stops[HEIGHTS_STOP + 1].1, "{sent}");
            w.ui.hide().unwrap();
        }
    }

    /// A refresh that changes the chosen height does not move the focus off
    /// the height it is on; Tab goes on to the newly chosen one (the only
    /// stop of the group), and from there to the next control.
    #[test]
    fn the_focus_stays_on_a_height_through_a_refresh() {
        use slint::platform::Key;
        let stops = list_stops("whole");
        let mut w = window("whole");
        for _ in 0..stops[HEIGHTS_STOP].0 {
            tab(&w);
        }
        let short = press(&w, Key::Home.into());
        w.snapshot.settings.window_height = "tall".into();
        w.router.fill(&w.ui, &w.snapshot);
        w.draw().unwrap();
        let r = w.ui.focus_probe();
        assert_eq!(
            (
                r.get_focused_x(),
                r.get_focused_top(),
                !r.get_focused_in_bar()
            ),
            short,
            "the focus left the height"
        );
        let tall = tab(&w);
        assert!(tall.0 > short.0 && tall.1 == short.1, "{tall:?} {short:?}");
        assert_eq!(tab(&w), stops[HEIGHTS_STOP + 1].1);
        w.ui.hide().unwrap();
    }

    /// Today's version line, at the end of the view, opens About by the
    /// mouse or the keyboard, and looks as it did.
    #[test]
    fn the_version_line_opens_about() {
        use crate::ui::{Nav, View};
        use slint::platform::Key;
        // The last stop of the list is the version line, alone at the
        // bottom, at the section's left edge.
        let stops = list_stops("whole");
        let (tabs, line) = *stops.last().unwrap();
        let above = &stops[..stops.len() - 1];
        assert!(above.iter().all(|s| s.1.1 < line.1), "{stops:?}");
        assert!(above.iter().all(|s| s.1.0 > line.0), "{stops:?}");

        for key in [Key::Return.into(), " ".into()] {
            let w = window("whole");
            assert_eq!(
                w.ui.settings().get_version_line(),
                format!("Traybay {}", w.snapshot.version)
            );
            let went = Rc::new(std::cell::RefCell::new(Vec::new()));
            let log = went.clone();
            w.ui.global::<Nav>()
                .on_go(move |view, id| log.borrow_mut().push((view, id.to_string())));
            let mut at = (0.0, 0.0, false);
            for _ in 0..tabs {
                at = tab(&w);
            }
            assert_eq!(at, line);
            press(&w, key);
            assert_eq!(*went.borrow(), [(View::About, String::new())]);
            w.ui.hide().unwrap();
        }
    }

    /// A refresh keeps the keyboard focus on the control that had it, a
    /// switch among them: toggling one, then the next snapshot, leaves Tab
    /// going on to the next control as it would have.
    #[test]
    fn the_focus_stays_on_a_switch_through_a_refresh() {
        let stops = list_stops("whole");
        // Every control of the list but the last.
        for k in 0..stops.len() - 1 {
            let mut w = window("whole");
            for _ in 0..stops[k].0 {
                tab(&w);
            }
            // The toggle that changed what the snapshot says, and a refresh
            // with the next snapshot.
            w.snapshot.settings.notifications = !w.snapshot.settings.notifications;
            w.router.fill(&w.ui, &w.snapshot);
            w.draw().unwrap();
            let next = tab(&w);
            w.ui.hide().unwrap();
            assert_eq!(
                next,
                stops[k + 1].1,
                "after stop {k} ({:?}) the focus was lost",
                stops[k]
            );
        }
    }

    /// Clicking a switch, then the refresh its change brings, keeps the
    /// focus on that very switch (Space, then the next snapshot).
    #[test]
    fn a_toggled_switch_keeps_the_focus_through_the_refresh() {
        use slint::platform::WindowEvent;
        // Notifications: the list's second stop, after Start at sign-in.
        let (tabs, notifications) = list_stops("whole")[1];
        let mut w = window("whole");
        for _ in 0..tabs {
            tab(&w);
        }
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = asked.clone();
        w.ui.settings()
            .on_setting(move |key, on| log.borrow_mut().push((key.to_string(), on)));
        let space: slint::SharedString = " ".into();
        w.window.dispatch_event(WindowEvent::KeyPressed {
            text: space.clone(),
        });
        w.window
            .dispatch_event(WindowEvent::KeyReleased { text: space });
        w.draw().unwrap();
        let on = !w.snapshot.settings.notifications;
        assert_eq!(*asked.borrow(), [("notifications".to_string(), on)]);
        // The host saved it: the next snapshot says so.
        w.snapshot.settings.notifications = !w.snapshot.settings.notifications;
        w.router.fill(&w.ui, &w.snapshot);
        w.draw().unwrap();
        let probe = w.ui.focus_probe();
        assert_eq!(
            (probe.get_focused_x(), probe.get_focused_top()),
            (notifications.0, notifications.1),
            "the focus left the switch"
        );
        w.ui.hide().unwrap();
    }

    /// An app's own switch keeps the focus when the host saves it: the row's
    /// hint appears or goes (so the row's height changes), and Tab goes on to
    /// the next app's switch.
    #[test]
    fn an_apps_switch_keeps_the_focus_when_its_hint_changes() {
        use slint::platform::WindowEvent;
        // Right after the window height: the first app's switch.
        let stops = list_stops("whole");
        let (tabs, at) = stops[HEIGHTS_STOP + 1];
        let mut w = window("whole");
        for _ in 0..tabs {
            tab(&w);
        }
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = asked.clone();
        w.ui.settings()
            .on_app_hosted(move |id, on| log.borrow_mut().push((id.to_string(), on)));
        let space: slint::SharedString = " ".into();
        w.window.dispatch_event(WindowEvent::KeyPressed {
            text: space.clone(),
        });
        w.window
            .dispatch_event(WindowEvent::KeyReleased { text: space });
        w.draw().unwrap();
        let app = w.snapshot.apps[0].id.clone();
        assert_eq!(*asked.borrow(), [(app, !w.snapshot.apps[0].hosted)]);
        // The host saved it: the row now says "Uses its own tray icon".
        w.snapshot.apps[0].hosted = !w.snapshot.apps[0].hosted;
        w.router.fill(&w.ui, &w.snapshot);
        w.draw().unwrap();
        let probe = w.ui.focus_probe();
        assert_eq!(probe.get_focused_x(), at.0);
        assert!(!probe.get_focused_in_bar());
        // Tab goes on to the second app's switch, lower by the new hint.
        let next = tab(&w);
        let second = stops[HEIGHTS_STOP + 2];
        assert_eq!(next.0, second.1.0);
        assert!(next.2 && next.1 > second.1.1, "{next:?} {second:?}");
        w.ui.hide().unwrap();
    }

    /// The bars never move the list, and its controls scroll into view (a
    /// low window, so the list scrolls).
    #[test]
    fn tab_through_settings() {
        let stops = tab_through(crate::ui::View::Settings, shot("busy"));
        assert!(stops.bottom > 0.0, "the list scrolled: {stops:?}");
        assert!(stops.in_bars >= 2, "{stops:?}");
        assert!(stops.in_list >= 10, "{stops:?}");
    }
}
