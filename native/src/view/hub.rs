//! The hub (copies `Hub.tsx`, `HubHead`, `HubFoot` and `UpdateBanner.tsx`;
//! lane: hub screen, which owns this file, `ui/views/hub.slint`,
//! `ui/views/hub-model.slint` and `native/tests/goldens/view-hub/`).
//!
//! `fill` turns the snapshot into the `HubModel`: the title bar's pill and
//! summary, the amber reason, the update banner, the main view's apps (one
//! stable model, updated in place by app id), the manifest problems, the
//! more line, Traybay's own row and the bottom bar. `wire` connects what the
//! view asks of the shell.
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, SharedString, VecModel};
use traybay_core::model::{HostSnapshot, LevelName, TrayUsage};

use super::format;
use super::intent::{self, HostTarget, Intent};
use super::list;
use super::router::{Ctx, Models};
use super::rows;
use crate::ui::{BarLink, GlyphName, HubProblem, RowData};

/// The view's golden images (`router::Shot`): add a state here.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    shot("busy", "busy"),
    shot("healthy", "healthy"),
    shot("trouble", "trouble"),
    // The same in the tall window: all of it, Traybay's own row included,
    // as today's window (no height limit) shows it.
    super::router::Shot {
        height: 600,
        ..shot("trouble-tall", "trouble")
    },
    shot("updating", "updating"),
    shot("update-failed", "updateFailed"),
    shot("pinned", "pinned"),
    shot("empty", "empty"),
    shot("scroll", "compactTall"),
    super::router::Shot {
        stage: Some(stage_armed),
        ..shot("armed", "busy")
    },
    // A failure too long for one line: two lines, then an ellipsis, as
    // today's `.app .line.problem`; the text stops where today's grid
    // keeps its empty figures column.
    super::router::Shot {
        stage: Some(stage_long_failure),
        ..shot("long-failure", "trouble")
    },
    super::router::Shot {
        stage: Some(stage_sign_in_foreign),
        ..shot("sign-in-foreign", "healthy")
    },
    super::router::Shot {
        compact: true,
        ..shot("compact", "busy")
    },
    super::router::Shot {
        compact: true,
        ..shot("compact-trouble", "trouble")
    },
    super::router::Shot {
        compact: true,
        ..shot("compact-pinned", "pinned")
    },
    super::router::Shot {
        compact: true,
        height: 600,
        ..shot("compact-tall", "compactTall")
    },
];

/// A shot in Normal rows, in the short window.
#[cfg(debug_assertions)]
const fn shot(state: &'static str, fixture: &'static str) -> super::router::Shot {
    super::router::Shot::of(state, fixture)
}

/// Stop pressed once on VoiceDock: its button says Confirm.
#[cfg(debug_assertions)]
fn stage_armed(stage: &mut super::router::Stage) {
    stage.confirms.press(
        super::confirm::key("voicedock", "stop", None),
        true,
        super::Instant::now(),
    );
}

/// VoiceDock's start failed with a long message.
#[cfg(debug_assertions)]
fn stage_long_failure(stage: &mut super::router::Stage) {
    let app = stage
        .snapshot
        .apps
        .iter_mut()
        .find(|a| a.id == "voicedock")
        .expect("the trouble fixture has VoiceDock");
    let outcome = app
        .last_outcome
        .as_mut()
        .expect("VoiceDock's start failed in the trouble fixture");
    outcome.message = Some(
        "Start failed: bin/voicedock-hub.exe is missing from the app's folder, so the engines cannot load either"
            .into(),
    );
}

/// A sign-in entry that another program made: the box is disabled.
#[cfg(debug_assertions)]
fn stage_sign_in_foreign(stage: &mut super::router::Stage) {
    stage.snapshot.settings.sign_in_foreign = true;
}

/// Shown while the hub has no app at all.
const EMPTY: &str = "No apps yet. An app appears here once it installs its manifest.";

/// The tray app's own tile: its private memory as the figure ("13 MB"),
/// the words in full for the tooltip and a screen reader ("Traybay itself,
/// 13 MB, its window 88 MB"), and its last 15 minutes. `name` is the
/// product's name as the shell shows it.
pub struct OwnTile {
    pub value: String,
    pub label: String,
    pub spark: format::Drawing,
}

pub fn own_tile(t: &TrayUsage, name: &str) -> OwnTile {
    let value = format::memory(Some(t.private_mb.unwrap_or(t.rss_mb)));
    let window = if t.window_mb > 0.0 {
        format!(
            ", its window {}",
            format::memory(Some(t.window_private_mb.unwrap_or(t.window_mb)))
        )
    } else {
        String::new()
    };
    let spark = match &t.history {
        Some(h) if format::has_history(Some(&h.memory_mb)) => format::spark(&h.memory_mb),
        _ => format::Drawing::default(),
    };
    OwnTile {
        label: format!("{name} itself, {value}{window}"),
        value,
        spark,
    }
}

/// The last 15 minutes of all the apps together, for the tile "Memory, all
/// apps": each step is the sum of the apps' memory at that step, the
/// histories lined up at their newest end (an app that started later has
/// fewer steps). The rows carry no sparkline of their own (D60): one app's
/// last 15 minutes are in its card, with its CPU.
pub fn summed_history(s: &HostSnapshot) -> Vec<f64> {
    let histories: Vec<&[f64]> = s
        .apps
        .iter()
        .filter_map(|a| a.history.as_ref())
        .map(|h| h.memory_mb.as_slice())
        .collect();
    let steps = histories.iter().map(|h| h.len()).max().unwrap_or(0);
    let mut sum = vec![0.0; steps];
    for history in histories {
        let offset = steps - history.len();
        for (i, value) in history.iter().enumerate() {
            sum[offset + i] += value;
        }
    }
    sum
}

/// Whether a row of the main view already says what is wrong: an app there
/// at the attention or problem level that the reason names, or a manifest
/// problem (it has a row of its own). The line under the title bar is then
/// left out; the pill still opens the reason.
pub fn alert_carried(s: &HostSnapshot) -> bool {
    let Some(reason) = s.reason.as_deref() else {
        return false;
    };
    let named = format::main_view_apps(&s.apps).into_iter().any(|a| {
        matches!(a.level, LevelName::Attention | LevelName::Problem) && reason.contains(&a.name)
    });
    named || s.problems.iter().any(|p| reason.contains(&p.message))
}

/// The main view's rows: the apps `format::main_view_apps` keeps, each as
/// today's `Row`. Each row carries the id of the action its button runs (`action_id`), the
/// one `rows::row_data` drew and armed.
fn app_rows(ctx: &mut Ctx) -> Vec<RowData> {
    let s = ctx.snapshot;
    format::main_view_apps(&s.apps)
        .into_iter()
        .map(|a| {
            let icon = ctx.icons.mark(&a.id, &a.name, a.icon.as_deref());
            rows::row_data(a, icon, ctx.confirms, ctx.now)
        })
        .collect()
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

/// The manifests that could not be read, after the apps.
pub fn problems(s: &HostSnapshot) -> Vec<HubProblem> {
    s.problems
        .iter()
        .map(|p| HubProblem {
            name: p.id.as_deref().unwrap_or(&p.file).into(),
            message: p.message.as_str().into(),
        })
        .collect()
}

/// The bottom bar's links, History then Log.
fn links() -> Vec<BarLink> {
    vec![
        BarLink {
            key: "history".into(),
            glyph: GlyphName::History,
            text: "History".into(),
            tooltip: SharedString::default(),
            enabled: true,
        },
        BarLink {
            key: "log".into(),
            glyph: GlyphName::File,
            text: "Log".into(),
            tooltip: SharedString::default(),
            enabled: true,
        },
    ]
}

/// Puts `items` into the model the view already holds, in place by app id
/// (`list::sync`), and the focus back on its row when rows moved.
fn sync_rows(ui: &dyn Models, items: Vec<RowData>) {
    let model = ui.hub();
    let current = model.get_rows();
    let Some(stable) = current.as_any().downcast_ref::<VecModel<RowData>>() else {
        model.set_rows(ModelRc::from(Rc::new(VecModel::from(items))));
        return;
    };
    let focus = ui.row_focus();
    let focused = rows::focused(&focus);
    let done = list::sync(stable, items, |r| r.id.clone());
    if done.moved {
        rows::refocus(&focus, &focused, stable);
    }
}

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let s = ctx.snapshot;
    let model = ui.hub();
    model.set_level(rows::level(s.level));
    model.set_level_text(format::level_words(s.level).into());
    model.set_summary(format::title_summary(s.memory.n8_mb).into());
    model.set_summary_label(format::title_summary_label(s).into());
    let all = summed_history(s);
    let all_spark = if format::has_history(Some(&all)) {
        format::spark(&all)
    } else {
        format::Drawing::default()
    };
    model.set_summary_spark_line(all_spark.line.into());
    model.set_summary_spark_fill(all_spark.fill.into());
    let own = own_tile(&s.tray, super::PRODUCT);
    model.set_own(own.value.into());
    model.set_own_label(own.label.into());
    model.set_own_spark_line(own.spark.line.into());
    model.set_own_spark_fill(own.spark.fill.into());
    model.set_alert(s.reason.as_deref().unwrap_or_default().into());
    model.set_alert_carried(alert_carried(s));
    if s.reason.is_none() || ctx.arrived {
        // Nothing is wrong any more, or the hub shows anew: no layer.
        model.set_layer_open(false);
    }

    match format::update_line(&s.update) {
        Some(line) => {
            let (secondary, primary) = format::update_buttons(&s.update, &line);
            model.set_update_shown(true);
            model.set_update_problem(line.problem);
            model.set_update_text(line.text.as_str().into());
            model.set_update_detail(line.detail.unwrap_or_default().into());
            model.set_update_progress(line.progress.map_or(-1.0, |p| p as f32));
            model.set_update_secondary(secondary.into());
            model.set_update_primary(primary.into());
        }
        None => {
            model.set_update_shown(false);
            model.set_update_problem(false);
            model.set_update_text("".into());
            model.set_update_detail("".into());
            model.set_update_progress(-1.0);
            model.set_update_secondary("".into());
            model.set_update_primary("".into());
        }
    }

    sync_rows(ui, app_rows(ctx));
    model.set_problems(ModelRc::from(Rc::new(VecModel::from(problems(s)))));
    model.set_more(
        s.more
            .as_ref()
            .map(|m| m.text.as_str())
            .unwrap_or("")
            .into(),
    );
    let none_at_all = s.more.is_none() && format::main_view_apps(&s.apps).is_empty();
    model.set_empty(if none_at_all { EMPTY } else { "" }.into());
}

pub fn wire(ui: &dyn Models) {
    let model = ui.hub();
    model.on_act(|id, action| {
        if let Some(intent) = act_intent(&id, &action) {
            intent::send(intent);
        }
    });
    // History then Log, set once: links made anew on every fill would take
    // the keyboard focus from them at each refresh.
    model.set_links(ModelRc::from(Rc::new(VecModel::from(links()))));
    model.on_update_secondary_clicked(|| intent::send(Intent::OpenHost(HostTarget::ReleasePage)));
    model.on_update_primary_clicked(|| intent::send(Intent::InstallUpdate));
    model.on_open_log(|| intent::send(Intent::OpenHost(HostTarget::Log)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    #[cfg(debug_assertions)]
    use slint::ComponentHandle;

    #[test]
    fn the_tray_row_says_this_app_with_its_private_and_window_memory() {
        let mut s = fixture("busy");
        s.tray.private_mb = Some(13.4);
        s.tray.rss_mb = 40.0;
        s.tray.window_mb = 120.0;
        s.tray.window_private_mb = Some(88.2);
        let row = tray_row(&s.tray, "Traybay");
        assert_eq!(row.id, TRAY_ID);
        assert_eq!(row.line, "This app");
        assert_eq!(row.memory, "13 MB");
        assert_eq!(row.sub, "window 88 MB");
        assert_eq!(row.label, "Traybay, This app, 13 MB, window 88 MB");
        assert_eq!(row.level, Level::Ok);
        // Without a window, and without a private figure, as today.
        s.tray.window_mb = 0.0;
        s.tray.private_mb = None;
        let row = tray_row(&s.tray, "Traybay");
        assert_eq!(row.memory, "40 MB");
        assert_eq!(row.sub, "");
    }

    #[test]
    fn a_manifest_problem_is_named_by_its_app_or_else_its_file() {
        let s = fixture("trouble");
        assert!(!s.problems.is_empty());
        let shown = problems(&s);
        assert_eq!(shown.len(), s.problems.len());
        let p = &s.problems[0];
        assert_eq!(
            shown[0].name,
            p.id.as_deref().unwrap_or(&p.file),
            "the id, else the file"
        );
        assert_eq!(shown[0].message, p.message.as_str());
    }

    #[test]
    fn the_main_view_filter_shows_only_the_apps_in_it() {
        let s = fixture("pinned");
        let shown: Vec<&str> = format::main_view_apps(&s.apps)
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert!(
            shown.len() < s.apps.iter().filter(|a| a.hosted).count(),
            "the pinned fixture has apps outside the main view"
        );
        assert!(s.more.is_some());
    }

    /// The README's keyboard test on a hub whose list scrolls: the bars'
    /// controls (Settings, Close, the summary, the sign-in box, History,
    /// Log) never move the list; every row, its button and the more line
    /// take the focus inside it.
    #[cfg(debug_assertions)]
    #[test]
    fn tab_goes_through_the_bars_and_the_scrolling_list() {
        use super::super::gallery::tests::tab_through;
        use crate::ui::View;
        let shot = SHOTS.iter().find(|s| s.state == "scroll").unwrap();
        let stops = tab_through(View::Hub, shot);
        assert!(stops.bottom > 0.0, "the list scrolls: {stops:?}");
        assert_eq!(stops.in_bars, 6, "{stops:?}");
        // Twelve apps with a button each, then Traybay's row.
        assert_eq!(stops.in_list, 25, "{stops:?}");
    }

    /// The summary is never cut beside the pill ("Needs attention" is the
    /// widest), in every shot, with the test font and, on Windows, with the
    /// real Segoe UI; nor with a two-digit memory.
    #[cfg(debug_assertions)]
    #[test]
    fn the_summary_fits_beside_the_pill_on_one_line() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::{TitleProbe, View};
        use slint::ComponentHandle;
        fn wide(stage: &mut super::super::router::Stage) {
            let s = &mut stage.snapshot;
            s.level = traybay_core::model::LevelName::Attention;
            s.pinned_running = 12;
            s.pinned_total = 12;
            s.memory.n8_mb = 13_400.0;
        }
        let worst = super::super::router::Shot {
            stage: Some(wide),
            ..shot("wide", "busy")
        };
        let fonts: &[Font] = if cfg!(windows) {
            &[Font::Test, Font::System]
        } else {
            &[Font::Test]
        };
        for font in fonts {
            for shot in SHOTS.iter().chain([&worst]) {
                let w = view_window(View::Hub, shot, Look::Light, *font).unwrap();
                w.draw().unwrap();
                assert!(!w.ui.hub().get_summary().is_empty(), "{}", shot.state);
                assert!(
                    !w.ui.global::<TitleProbe>().get_summary_cut(),
                    "{} ({font:?}): \"{}\" is cut beside \"{}\"",
                    shot.state,
                    w.ui.hub().get_summary(),
                    w.ui.hub().get_level_text()
                );
                w.ui.hide().unwrap();
            }
        }
    }

    /// Hovering the summary shows its words in full, which follow the
    /// figures while the tooltip is up; a click still opens Status details.
    #[cfg(debug_assertions)]
    #[test]
    fn the_summarys_tooltip_says_it_in_full_and_follows_the_figures() {
        use super::super::gallery::{Font, Look, advance, view_window};
        use crate::ui::{Nav, Tip, View};
        use slint::platform::{Key, PointerEventButton, WindowEvent};
        use slint::{ComponentHandle, LogicalPosition, SharedString};
        let busy = SHOTS.iter().find(|s| s.state == "busy").unwrap();
        let mut w = view_window(View::Hub, busy, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        // The summary is the bars' leftmost control (Settings and Close
        // follow it; the bottom bar's are lower down).
        let probe = w.ui.focus_probe();
        let mut at: Option<LogicalPosition> = None;
        for _ in 0..30 {
            let text: SharedString = Key::Tab.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
            let (x, top) = (probe.get_focused_x(), probe.get_focused_top());
            if probe.get_focused_in_bar() && top < 40.0 && at.is_none_or(|a| x + 4.0 < a.x) {
                let middle = (top + probe.get_focused_bottom()) / 2.0;
                at = Some(LogicalPosition::new(x + 4.0, middle));
            }
        }
        let at = at.expect("the title bar has controls");
        w.window
            .dispatch_event(WindowEvent::PointerMoved { position: at });
        w.draw().unwrap();
        advance(std::time::Duration::from_millis(700));
        w.draw().unwrap();
        let tip = w.ui.global::<Tip>();
        assert!(tip.get_shown(), "the tooltip shows");
        assert_eq!(tip.get_text(), "3 of 4 running · 1.9 GB in all");
        // New figures while it is up: its words follow.
        let mut snapshot = w.snapshot.clone();
        snapshot.pinned_running = 4;
        snapshot.pinned_text = "4 of 4 running".into();
        snapshot.memory.n8_mb = 2_150.0;
        snapshot.memory.text = "2.1 GB in all".into();
        w.router.fill(&w.ui, &snapshot);
        w.draw().unwrap();
        assert_eq!(w.ui.hub().get_summary(), "2.1 GB");
        assert!(tip.get_shown());
        assert_eq!(tip.get_text(), "4 of 4 running · 2.1 GB in all");
        // A click opens Status details, as before.
        let went = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = went.clone();
        w.ui.global::<Nav>()
            .on_go(move |view, id| log.borrow_mut().push((view, id.to_string())));
        for event in [
            WindowEvent::PointerPressed {
                position: at,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position: at,
                button: PointerEventButton::Left,
            },
        ] {
            w.window.dispatch_event(event);
        }
        w.draw().unwrap();
        assert!(!tip.get_shown(), "a click hides the tooltip");
        assert_eq!(*went.borrow(), [(View::Details, String::new())]);
        w.ui.hide().unwrap();
    }

    /// At the default height the trouble hub is taller than the window:
    /// Traybay's own row is below the fold, not gone. Tab reaches it and the
    /// list scrolls to it; every shot fills it.
    #[cfg(debug_assertions)]
    #[test]
    fn traybays_own_row_is_in_every_shot_and_reachable_below_the_fold() {
        use super::super::gallery::tests::tab_through;
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        for shot in SHOTS {
            let w = view_window(View::Hub, shot, Look::Light, Font::Test).unwrap();
            let tray = w.ui.hub().get_tray();
            assert_eq!(tray.id, TRAY_ID, "{}", shot.state);
            assert_eq!(tray.line, "This app", "{}", shot.state);
            assert!(!tray.name.is_empty(), "{}", shot.state);
            w.ui.hide().unwrap();
        }
        let shot = SHOTS.iter().find(|s| s.state == "trouble").unwrap();
        let stops = tab_through(View::Hub, shot);
        assert!(stops.bottom > 0.0, "the trouble hub scrolls: {stops:?}");
        // The update banner's two buttons, three apps, the two whose button
        // can be pressed (Restarting disables N8 Hotkeys' Stop; the problem
        // row takes no focus), then Traybay's row.
        assert_eq!(stops.in_list, 8, "{stops:?}");
    }

    /// A row's button runs the action its row drew, by the action's id, and
    /// none while the PowerShell tray manages the apps. The sign-in box's
    /// tooltip is today's.
    #[cfg(debug_assertions)]
    #[test]
    fn a_rows_button_runs_the_action_it_shows_by_id() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        // The action id each row carries, as the view's model holds it.
        let actions = |w: &super::super::gallery::ViewWindow| -> Vec<(String, String)> {
            w.ui.hub()
                .get_rows()
                .iter()
                .map(|r| (r.id.to_string(), r.action_id.to_string()))
                .collect()
        };
        let busy = SHOTS.iter().find(|s| s.state == "busy").unwrap();
        let w = view_window(View::Hub, busy, Look::Light, Font::Test).unwrap();
        let drawn = actions(&w);
        let apps = format::main_view_apps(&w.snapshot.apps);
        assert_eq!(drawn.len(), apps.len());
        for (app, (id, action)) in apps.iter().zip(&drawn) {
            assert_eq!(id, &app.id);
            let expected = format::row_action(app)
                .map(|a| a.id.clone())
                .unwrap_or_default();
            assert_eq!(action, &expected, "{id}");
        }
        let of = |id: &str| drawn.iter().find(|(a, _)| a == id).unwrap().1.clone();
        assert_eq!(of("voicedock"), "stop");
        assert_eq!(of("n8commentary"), "start");
        // A press asks for exactly that action of that app.
        assert_eq!(
            act_intent("voicedock", &of("voicedock")),
            Some(Intent::Action {
                app: "voicedock".into(),
                action: "stop".into(),
                component: None
            })
        );
        assert_eq!(act_intent("voicedock", ""), None);
        w.ui.hide().unwrap();

        let foreign = SHOTS.iter().find(|s| s.state == "sign-in-foreign").unwrap();
        let w = view_window(View::Hub, foreign, Look::Light, Font::Test).unwrap();
        let hub = w.ui.hub();
        assert!(!hub.get_sign_in_enabled());
        assert_eq!(
            hub.get_sign_in_tooltip(),
            "Another program made the sign-in entry; Traybay leaves it alone"
        );
        w.ui.hide().unwrap();
    }

    /// A refresh keeps the keyboard focus on the bottom bar's links: they
    /// are not made anew on every fill.
    #[cfg(debug_assertions)]
    #[test]
    fn a_refresh_keeps_the_focus_on_a_bottom_bar_link() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        use slint::platform::{Key, WindowEvent};
        let shot = SHOTS.iter().find(|s| s.state == "healthy").unwrap();
        let mut w = view_window(View::Hub, shot, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        let height = w.window.size().height as f32;
        let probe = w.ui.focus_probe();
        let tab = |w: &super::super::gallery::ViewWindow| {
            let text: SharedString = Key::Tab.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
        };
        // Tab to the bottom bar: the sign-in box, then History.
        let mut in_foot = 0;
        for _ in 0..40 {
            tab(&w);
            if probe.get_focused_in_bar() && probe.get_focused_top() > height - 40.0 {
                in_foot += 1;
                if in_foot == 2 {
                    break;
                }
            }
        }
        assert_eq!(in_foot, 2, "Tab reached History");
        let history_x = probe.get_focused_x();
        // A new snapshot arrives while History has the focus.
        let snapshot = w.snapshot.clone();
        w.router.fill(&w.ui, &snapshot);
        w.draw().unwrap();
        let serial = probe.get_focused_serial();
        tab(&w);
        // A Tab that lands on the view's top reports nothing (the serial
        // stays): the focus had gone back to the top with the old links.
        assert_ne!(probe.get_focused_serial(), serial, "Tab reached a control");
        assert!(
            probe.get_focused_top() > height - 40.0 && probe.get_focused_x() > history_x,
            "Tab after a refresh goes on from History to Log, not from the top: at {}, {}",
            probe.get_focused_x(),
            probe.get_focused_top()
        );
        w.ui.hide().unwrap();
    }
}
