//! All apps (no counterpart in today's window; approved 2026-11-25, D32;
//! lane: pinned apps, which owns this file, `ui/views/all-apps.slint`,
//! `ui/views/all-apps-model.slint` and `native/tests/goldens/view-all-apps/`).
//!
//! `fill` puts both groups, "In the main view" and "Not in the main view"
//! (`format::all_apps_groups`), into one stable model of rows updated in
//! place by app id. Each row is the hub's row with its Start or Stop, and a
//! Pin or Unpin. `wire` connects what the view asks of the shell. Pinning
//! only changes what is seen, never what runs.
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use traybay_core::model::AppView;

use super::format;
use super::intent::{self, Intent};
use super::list;
use super::router::{Ctx, Models};
use super::rows;
use crate::ui::AllAppsItem;

/// The view's golden images (`router::Shot`): add a state here.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // Both groups; Lead Scraper is over its warning outside the pins, so it
    // is pulled into the first group, with Pin.
    super::router::Shot::of("pinned", "pinned"),
    super::router::Shot {
        compact: true,
        ..super::router::Shot::of("compact-pinned", "pinned")
    },
    // Every app in the main view: one group.
    super::router::Shot::of("healthy", "healthy"),
    // Pinned apps in trouble: a restart, a failed start on two lines, Start.
    super::router::Shot::of("trouble", "trouble"),
    // `pinned` with VoiceDock's Stop pressed once: its button says Confirm.
    super::router::Shot {
        stage: Some(stage_armed),
        ..super::router::Shot::of("armed", "pinned")
    },
    // Rows beyond the window: the list scrolls.
    super::router::Shot::of("scroll", "compactTall"),
    super::router::Shot::of("empty", "empty"),
];

/// Stop pressed once on VoiceDock: its button says Confirm.
#[cfg(debug_assertions)]
fn stage_armed(stage: &mut super::router::Stage) {
    stage.confirms.press(
        super::confirm::key("voicedock", "stop", None),
        true,
        super::Instant::now(),
    );
}

/// Shown while no app is in the hub at all.
const EMPTY: &str = "No apps yet. An app appears here once it installs its manifest.";

const PIN: &str = "Pin";
const UNPIN: &str = "Unpin";

/// What the Pin or Unpin button of `app` says, shows and reads.
fn pin_words(app: &AppView) -> (&'static str, String, String) {
    if app.pinned {
        (
            UNPIN,
            format!("{UNPIN} {}", app.name),
            "Leave the main view. The app keeps running.".into(),
        )
    } else {
        (
            PIN,
            format!("{PIN} {}", app.name),
            "Show it in the main view".into(),
        )
    }
}

/// The list: both groups' apps in order, the first of each group carrying
/// its heading.
fn items(ctx: &mut Ctx) -> Vec<AllAppsItem> {
    let s = ctx.snapshot;
    let mut out = Vec::new();
    for (heading, apps) in format::all_apps_groups(&s.apps) {
        for (i, a) in apps.into_iter().enumerate() {
            let icon = ctx.icons.mark(&a.id, &a.name, a.icon.as_deref());
            let row = rows::row_data(a, icon, ctx.confirms, ctx.now);
            let (text, label, tooltip) = pin_words(a);
            out.push(AllAppsItem {
                row,
                heading: if i == 0 { heading } else { "" }.into(),
                pinned: a.pinned,
                pin_text: text.into(),
                pin_label: label.into(),
                pin_tooltip: tooltip.into(),
            });
        }
    }
    out
}

/// What a row's button asks for: the app's action by both ids; nothing for
/// a row without one.
fn act_intent(app: &str, action: &str) -> Option<Intent> {
    (!app.is_empty() && !action.is_empty()).then(|| Intent::Action {
        app: app.into(),
        action: action.into(),
        component: None,
    })
}

/// What Pin or Unpin asks for: the app's `pinned` setting.
pub(super) fn pin_intent(app: &str, on: bool) -> Option<Intent> {
    (!app.is_empty()).then(|| Intent::Setting {
        key: "pinned".into(),
        on,
        app: Some(app.into()),
    })
}

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let model = ui.all_apps();
    let items = items(ctx);
    // A manifest that could not be read shows in the hub only: here the
    // list would be blank without this line.
    model.set_empty(if items.is_empty() { EMPTY } else { "" }.into());
    // Every row's button is as wide as the longer word.
    model.set_pin_widest(UNPIN.into());
    // A broken settings file takes no pin: the buttons show it.
    model.set_pin_enabled(ctx.snapshot.settings.error.is_none());

    let current = model.get_items();
    let Some(stable) = current.as_any().downcast_ref::<VecModel<AllAppsItem>>() else {
        model.set_items(ModelRc::from(Rc::new(VecModel::from(items))));
        return;
    };
    let focus = ui.row_focus();
    let focused = rows::focused(&focus);
    let done = list::sync(stable, items, |i| i.row.id.clone());
    if done.moved {
        // A row that changed group moved: the keyboard focus stays on its
        // app.
        let ids = VecModel::from(stable.iter().map(|i| i.row).collect::<Vec<_>>());
        rows::refocus(&focus, &focused, &ids);
    }
}

pub fn wire(ui: &dyn Models) {
    let model = ui.all_apps();
    model.on_act(|id, action| {
        if let Some(intent) = act_intent(&id, &action) {
            intent::send(intent);
        }
    });
    model.on_pin(|id, on| {
        if let Some(intent) = pin_intent(&id, on) {
            intent::send(intent);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    #[cfg(debug_assertions)]
    use slint::ComponentHandle;

    #[test]
    fn pin_and_unpin_say_what_they_do_and_that_the_app_keeps_running() {
        let s = fixture("pinned");
        let pinned = s.apps.iter().find(|a| a.pinned).unwrap();
        let (text, label, tip) = pin_words(pinned);
        assert_eq!(text, "Unpin");
        assert_eq!(label, format!("Unpin {}", pinned.name));
        assert!(tip.contains("keeps running"), "{tip}");
        let loose = s.apps.iter().find(|a| !a.pinned).unwrap();
        let (text, label, _) = pin_words(loose);
        assert_eq!(text, "Pin");
        assert_eq!(label, format!("Pin {}", loose.name));
    }

    #[test]
    fn pin_asks_for_the_pinned_setting_of_that_app() {
        assert_eq!(
            pin_intent("voicedock", false),
            Some(Intent::Setting {
                key: "pinned".into(),
                on: false,
                app: Some("voicedock".into()),
            })
        );
        assert_eq!(pin_intent("", true), None);
        assert_eq!(act_intent("voicedock", ""), None);
    }

    #[cfg(debug_assertions)]
    fn filled(shot: &str) -> (super::super::gallery::ViewWindow, Vec<AllAppsItem>) {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        let shot = SHOTS.iter().find(|s| s.state == shot).unwrap();
        let w = view_window(View::AllApps, shot, Look::Light, Font::Test).unwrap();
        let items = w.ui.all_apps().get_items().iter().collect();
        (w, items)
    }

    /// Two groups, headed once each; a pulled-in app is in the first with Pin;
    /// every app of the hub is listed, whatever its pin.
    #[cfg(debug_assertions)]
    #[test]
    fn the_groups_list_every_app_and_each_row_says_pin_or_unpin() {
        let (w, items) = filled("pinned");
        let s = &w.snapshot;
        let hub: Vec<_> = format::hub_apps(&s.apps);
        assert_eq!(items.len(), hub.len());
        let headings: Vec<&str> = items
            .iter()
            .map(|i| i.heading.as_str())
            .filter(|h| !h.is_empty())
            .collect();
        assert_eq!(headings, ["In the main view", "Not in the main view"]);
        let first_outside = items
            .iter()
            .position(|i| i.heading == "Not in the main view")
            .unwrap();
        for (n, item) in items.iter().enumerate() {
            let app = s.apps.iter().find(|a| item.row.id == a.id).unwrap();
            assert_eq!(app.in_main_view, n < first_outside, "{}", app.id);
            assert_eq!(item.pinned, app.pinned, "{}", app.id);
            assert_eq!(item.pin_text, if app.pinned { "Unpin" } else { "Pin" });
        }
        assert!(
            items[..first_outside].iter().any(|i| !i.pinned),
            "an app pulled in by trouble is in the first group with Pin"
        );
        assert!(items[first_outside..].iter().all(|i| !i.pinned));
        w.ui.hide().unwrap();
    }

    /// One group when every app is in the main view, and none left out.
    #[cfg(debug_assertions)]
    #[test]
    fn a_hub_with_every_app_in_the_main_view_has_one_group() {
        let (w, items) = filled("healthy");
        assert!(!items.is_empty());
        assert_eq!(items.iter().filter(|i| !i.heading.is_empty()).count(), 1);
        assert_eq!(items[0].heading, "In the main view");
        w.ui.hide().unwrap();
        let (w, items) = filled("empty");
        assert!(items.is_empty());
        assert_eq!(w.ui.all_apps().get_empty(), EMPTY);
        w.ui.hide().unwrap();
    }

    /// Start and Stop work as in the hub: each row carries its action's id.
    #[cfg(debug_assertions)]
    #[test]
    fn a_rows_button_is_the_hubs_start_or_stop() {
        let (w, items) = filled("pinned");
        for item in &items {
            let app = w
                .snapshot
                .apps
                .iter()
                .find(|a| item.row.id == a.id)
                .unwrap();
            let expected = format::row_action(app)
                .map(|a| a.id.clone())
                .unwrap_or_default();
            assert_eq!(item.row.action_id, expected, "{}", app.id);
        }
        w.ui.hide().unwrap();
    }

    /// Pin pressed from the keyboard moves its row into the first group: the
    /// focus stays on that app's button, and Tab goes on from there, not
    /// from the top of the view.
    #[cfg(debug_assertions)]
    #[test]
    fn pinning_keeps_the_focus_on_the_apps_button() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        use slint::SharedString;
        use slint::platform::{Key, WindowEvent};
        let shot = SHOTS.iter().find(|s| s.state == "pinned").unwrap();
        let mut w = view_window(View::AllApps, shot, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        crate::view::session::arrived(&w.ui);
        let probe = w.ui.focus_probe();
        let tab = |w: &super::super::gallery::ViewWindow| {
            let text: SharedString = Key::Tab.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
        };
        // N8 Hotkeys is the first of "Not in the main view": Tab until its
        // Pin (its row's part 2) has the focus.
        let focus = w.ui.row_focus();
        let on_pin = || focus.get_focused_id() == "n8hotkeys" && focus.get_focused_part() == 2;
        let hotkeys = w.snapshot.apps.iter().position(|a| a.id == "n8hotkeys");
        let hotkeys = hotkeys.unwrap();
        for _ in 0..40 {
            tab(&w);
            if on_pin() {
                break;
            }
        }
        assert!(on_pin(), "Tab reached N8 Hotkeys' Pin");
        let pin_x = probe.get_focused_x();
        let pin_top = probe.get_focused_top();
        // The shell pins it: it moves into the first group, above VoiceDock.
        let mut snapshot = w.snapshot.clone();
        snapshot.apps[hotkeys].pinned = true;
        snapshot.apps[hotkeys].in_main_view = true;
        w.router.fill(&w.ui, &snapshot);
        w.draw().unwrap();
        let items: Vec<AllAppsItem> = w.ui.all_apps().get_items().iter().collect();
        assert_eq!(items[1].row.id, "n8hotkeys", "it moved up");
        assert_eq!(items[1].pin_text, "Unpin");
        // The focus is still on its button (now Unpin), so it stays drawn.
        assert!(on_pin(), "the focus stayed on N8 Hotkeys' button");
        // Tab goes on from its button to VoiceDock's row, the next stop.
        let serial = probe.get_focused_serial();
        tab(&w);
        assert_ne!(probe.get_focused_serial(), serial, "Tab reached a control");
        assert_eq!(
            (focus.get_focused_id().to_string(), focus.get_focused_part()),
            (items[2].row.id.to_string(), 0),
            "Tab after the pin goes on to the next row"
        );
        assert!(
            !probe.get_focused_in_bar()
                && probe.get_focused_x() < pin_x
                && probe.get_focused_top() > pin_top - 60.0
                && probe.get_focused_top() < pin_top + 60.0,
            "Tab after the pin goes on from N8 Hotkeys' button to the next row, not from the top: at {}, {}",
            probe.get_focused_x(),
            probe.get_focused_top()
        );
        w.ui.hide().unwrap();
    }

    /// The arrow keys reach Pin and Unpin as the row's third part: Right from
    /// the action, Left back to it, Up and Down to the same button of the
    /// next row.
    #[cfg(debug_assertions)]
    #[test]
    fn the_arrow_keys_reach_pin_and_unpin() {
        use slint::SharedString;
        use slint::platform::{Key, WindowEvent};
        let (w, items) = filled("pinned");
        w.draw().unwrap();
        let focus = w.ui.row_focus();
        let press = |k: Key| {
            let text: SharedString = k.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
        };
        let at = || (focus.get_focused_id().to_string(), focus.get_focused_part());
        let first = items[0].row.id.to_string();
        let second = items[1].row.id.to_string();
        focus.invoke_to_id(first.as_str().into(), 1);
        w.draw().unwrap();
        assert_eq!(at(), (first.clone(), 1));
        press(Key::RightArrow);
        assert_eq!(at(), (first.clone(), 2), "Right from the action: Pin");
        press(Key::DownArrow);
        assert_eq!(at(), (second.clone(), 2), "Down: the next row's button");
        press(Key::LeftArrow);
        assert_eq!(at(), (second.clone(), 1), "Left: its action");
        press(Key::LeftArrow);
        press(Key::RightArrow);
        press(Key::RightArrow);
        assert_eq!(at(), (second, 2), "Right, Right from the row: its button");
        press(Key::Home);
        assert_eq!(at(), (first, 2), "Home: the first row's button");
        w.ui.hide().unwrap();
    }

    /// Pin and Unpin are always drawn (buttons of their own beside the row,
    /// not behind its sparkline, D63): a press on one, a touch with no hover first included,
    /// pins and opens nothing; a press on the row's words asks for its
    /// card, in place.
    #[cfg(debug_assertions)]
    #[test]
    fn pin_is_always_there_and_a_press_on_the_row_opens_its_card() {
        use crate::ui::{Nav, View};
        use slint::platform::{PointerEventButton, WindowEvent};
        use slint::{ComponentHandle, LogicalPosition};
        use std::cell::RefCell;
        let (w, items) = filled("pinned");
        let pins = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen = pins.clone();
        w.ui.all_apps()
            .on_pin(move |id, _| seen.borrow_mut().push(id.into()));
        let went = Rc::new(RefCell::new(Vec::new()));
        let log = went.clone();
        w.ui.global::<Nav>()
            .on_go(move |view, id| log.borrow_mut().push((view, id.to_string())));
        w.draw().unwrap();
        let focus = w.ui.row_focus();
        let probe = w.ui.focus_probe();
        let first = items[0].row.id.to_string();
        let second = items[1].row.id.to_string();
        // Where the first row's Pin or Unpin is, from its focus.
        focus.invoke_to_id(first.as_str().into(), 2);
        w.draw().unwrap();
        assert_eq!(focus.get_focused_part(), 2);
        let (x, top, bottom) = (
            probe.get_focused_x(),
            probe.get_focused_top(),
            probe.get_focused_bottom(),
        );
        let at = LogicalPosition::new(x + 10.0, (top + bottom) / 2.0);
        focus.invoke_to_id(second.as_str().into(), 0);
        w.draw().unwrap();
        let press = |position: LogicalPosition| {
            w.window.dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            w.window.dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
            w.draw().unwrap();
        };
        // A touch: pressed where the button is, with no hover before.
        press(at);
        assert_eq!(
            pins.borrow().as_slice(),
            std::slice::from_ref(&first),
            "a press on it pins"
        );
        assert!(went.borrow().is_empty(), "and opens nothing");
        // The row's words: its card.
        press(LogicalPosition::new(60.0, (top + bottom) / 2.0));
        assert_eq!(*went.borrow(), [(View::Panel, first)]);
        assert_eq!(pins.borrow().len(), 1);
        w.ui.hide().unwrap();
    }

    /// An app's card opens under its row in All apps when it was opened
    /// there, and under its row in the hub when it was opened in the hub;
    /// an app that is not in the main view has its card here either way.
    #[cfg(debug_assertions)]
    #[test]
    fn a_card_opens_on_the_page_it_was_asked_from() {
        use crate::ui::View;
        use slint::ComponentHandle;
        let (mut w, items) = filled("pinned");
        let snapshot = w.snapshot.clone();
        let main: Vec<String> = format::main_view_apps(&snapshot.apps)
            .iter()
            .map(|a| a.id.clone())
            .collect();
        let inside = items
            .iter()
            .map(|i| i.row.id.to_string())
            .find(|id| main.contains(id))
            .expect("the pinned fixture has an app in the main view");
        let outside = items
            .iter()
            .map(|i| i.row.id.to_string())
            .find(|id| !main.contains(id))
            .expect("the pinned fixture has an app outside the main view");
        let nav = w.ui.nav();
        // From All apps: here.
        assert!(w.router.go(View::Panel, &inside));
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(
            (nav.get_page(), nav.get_view()),
            (View::AllApps, View::Panel)
        );
        assert_eq!(nav.get_id(), inside.as_str());
        assert_eq!(w.ui.panel().get_app_id(), inside.as_str());
        // Another row: its card takes the place of the first, and Back
        // closes it (it does not walk back through cards).
        assert!(w.router.go(View::Panel, &outside));
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(nav.get_id(), outside.as_str());
        w.router.back();
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(
            (nav.get_page(), nav.get_view()),
            (View::AllApps, View::AllApps)
        );
        // From the hub: in the hub when the app has a row there.
        w.router.open_at(View::Hub, "");
        assert!(w.router.go(View::Panel, &inside));
        w.router.fill(&w.ui, &snapshot);
        assert_eq!((nav.get_page(), nav.get_view()), (View::Hub, View::Panel));
        w.router.open_at(View::Panel, &outside);
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(
            nav.get_page(),
            View::AllApps,
            "no row in the hub to open under"
        );
        w.ui.hide().unwrap();
    }

    /// The README's keyboard test on a list that scrolls: the bars' controls
    /// stay outside the list; every row, its button and its Pin or Unpin
    /// take the focus inside it.
    #[cfg(debug_assertions)]
    #[test]
    fn tab_goes_through_the_bars_and_the_scrolling_list() {
        use super::super::gallery::tests::tab_through;
        use crate::ui::View;
        let shot = SHOTS.iter().find(|s| s.state == "scroll").unwrap();
        let stops = tab_through(View::AllApps, shot);
        assert!(stops.bottom > 0.0, "the list scrolls: {stops:?}");
        // Back and Close.
        assert_eq!(stops.in_bars, 2, "{stops:?}");
        let (w, items) = filled("scroll");
        let buttons = items.iter().filter(|i| !i.row.action_id.is_empty()).count();
        assert_eq!(
            stops.in_list,
            items.len() + buttons + items.len(),
            "{stops:?}"
        );
        w.ui.hide().unwrap();
    }
}
