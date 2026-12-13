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
use crate::ui::{BarLink, GlyphName, HubIssue, HubProblem, RowData};

/// The view's golden images (`router::Shot`): add a state here.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    shot("busy", "busy"),
    shot("healthy", "healthy"),
    shot("trouble", "trouble"),
    // The same in the tall window: all of it.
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
    // What is wrong is said by no row: the line under the title bar.
    super::router::Shot {
        stage: Some(stage_alert_line),
        ..shot("alert-line", "healthy")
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

/// Something is wrong that no app's row says (the settings file).
#[cfg(debug_assertions)]
fn stage_alert_line(stage: &mut super::router::Stage) {
    stage.snapshot.level = LevelName::Attention;
    stage.snapshot.reason = Some("The settings file could not be read".into());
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
    /// The line under the name: "This app", and its window's memory while
    /// it has one ("This app · its window 88 MB").
    pub line: String,
    /// Its processor use ("0.1% CPU"), "" when it is not known.
    pub sub: String,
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
    let sub = t
        .cpu_percent
        .map(|c| format!("{} CPU", format::percent(Some(c))))
        .unwrap_or_default();
    OwnTile {
        label: format!(
            "{name} itself, {value}{}{window}",
            if sub.is_empty() {
                String::new()
            } else {
                format!(", {sub}")
            }
        ),
        line: format!("This app{}", window.replacen(", ", " · ", 1)),
        sub,
        value,
        spark,
    }
}

/// What is wrong, one entry for each thing, for the status layer: every
/// app at the attention or problem level with what its row says ("Lead
/// Scraper: Over its 1 GB warning"), every manifest that could not be read,
/// and the snapshot's reason when none of them carries it.
pub fn issues(s: &HostSnapshot) -> Vec<HubIssue> {
    let mut out: Vec<HubIssue> = s
        .apps
        .iter()
        .filter(|a| matches!(a.level, LevelName::Attention | LevelName::Problem))
        .map(|a| HubIssue {
            text: format::keep_units(&format!("{}: {}", a.name, format::row_line(a).0)).into(),
            problem: a.level == LevelName::Problem,
        })
        .collect();
    out.extend(s.problems.iter().map(|p| {
        HubIssue {
            text: format::keep_units(&format!(
                "{}: {}",
                p.id.as_deref().unwrap_or(&p.file),
                p.message
            ))
            .into(),
            problem: true,
        }
    }));
    if let Some(reason) = s.reason.as_deref().filter(|r| !r.is_empty()) {
        let carried = s.apps.iter().any(|a| {
            matches!(a.level, LevelName::Attention | LevelName::Problem) && reason.contains(&a.name)
        }) || s.problems.iter().any(|p| reason.contains(&p.message));
        if !carried {
            out.insert(
                0,
                HubIssue {
                    text: format::keep_units(reason).into(),
                    problem: s.level == LevelName::Problem,
                },
            );
        }
    }
    out
}

/// The pill's words: the level's, and how many things are wrong when there
/// are several ("Needs attention · 2").
pub fn pill_words(level: LevelName, issues: usize) -> String {
    let words = format::level_words(level);
    if issues > 1 {
        format!("{words} · {issues}")
    } else {
        words.into()
    }
}

/// The last 15 minutes of all the apps together, for the tile "Memory, all
/// apps": each step is the sum of the apps' memory at that step, the
/// histories lined up at their newest end (an app that started later has
/// fewer steps). The rows carry no sparkline of their own (D63): one app's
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
    let issues = issues(s);
    model.set_level_words(format::level_words(s.level).into());
    model.set_level_text(pill_words(s.level, issues.len()).into());
    model.set_issues(ModelRc::from(Rc::new(VecModel::from(issues))));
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
    model.set_own_line(own.line.into());
    model.set_own_sub(own.sub.into());
    model.set_own_spark_line(own.spark.line.into());
    model.set_own_spark_fill(own.spark.fill.into());
    model.set_alert(s.reason.as_deref().unwrap_or_default().into());
    model.set_alert_carried(alert_carried(s));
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
    fn traybays_own_row_says_its_private_memory_its_processor_use_and_its_window() {
        let mut s = fixture("busy");
        s.tray.private_mb = Some(13.4);
        s.tray.rss_mb = 40.0;
        s.tray.cpu_percent = Some(0.1);
        s.tray.window_mb = 120.0;
        s.tray.window_private_mb = Some(88.2);
        let own = own_tile(&s.tray, "Traybay");
        assert_eq!(own.value, "13 MB");
        assert_eq!(own.sub, "0.1% CPU");
        assert_eq!(own.line, "This app · its window 88 MB");
        assert_eq!(
            own.label,
            "Traybay itself, 13 MB, 0.1% CPU, its window 88 MB"
        );
        // Without a window, a private figure or a processor reading.
        s.tray.window_mb = 0.0;
        s.tray.private_mb = None;
        s.tray.cpu_percent = None;
        let own = own_tile(&s.tray, "Traybay");
        assert_eq!(own.value, "40 MB");
        assert_eq!(own.sub, "");
        assert_eq!(own.line, "This app");
        assert_eq!(own.label, "Traybay itself, 40 MB");
    }

    /// The status layer has one line for each thing that is wrong, by the
    /// app's name, and the pill counts them when there are several.
    #[test]
    fn what_is_wrong_is_listed_one_by_one_and_counted_on_the_pill() {
        let busy = fixture("busy");
        let listed = issues(&busy);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].text, "Lead Scraper: Over its 1\u{a0}GB warning");
        assert!(!listed[0].problem);
        assert_eq!(pill_words(busy.level, 1), "Needs attention");
        let trouble = fixture("trouble");
        let listed = issues(&trouble);
        assert!(listed.len() > 1, "an app that failed and a manifest");
        assert!(listed.iter().all(|i| i.problem));
        assert_eq!(
            pill_words(trouble.level, listed.len()),
            format!("Problem · {}", listed.len())
        );
        assert!(issues(&fixture("healthy")).is_empty());
        // What no app and no manifest says is listed first, as it is.
        let mut other = fixture("healthy");
        other.level = LevelName::Attention;
        other.reason = Some("The settings file could not be read".into());
        let listed = issues(&other);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].text, "The settings file could not be read");
    }

    #[test]
    fn the_summed_history_lines_the_apps_up_at_their_newest_step() {
        let mut s = fixture("busy");
        for app in &mut s.apps {
            app.history = None;
        }
        assert!(summed_history(&s).is_empty());
        let history = |memory: &[f64]| {
            Some(traybay_core::model::HistoryView {
                interval_seconds: 10,
                memory_mb: memory.to_vec(),
                cpu_percent: vec![0.0; memory.len()],
            })
        };
        s.apps[0].history = history(&[1.0, 2.0, 3.0]);
        s.apps[1].history = history(&[10.0]);
        assert_eq!(summed_history(&s), [1.0, 2.0, 13.0]);
    }

    /// The flag that leaves the line under the title bar out is Rust's: an
    /// app of the main view at the attention or problem level that the
    /// reason names, or a manifest problem, which has its own row.
    #[test]
    fn a_row_carries_the_alert_only_when_it_says_it() {
        let busy = fixture("busy");
        assert!(busy.reason.is_some(), "the busy fixture has a warning");
        assert!(alert_carried(&busy), "Lead Scraper's row says it");
        let mut other = busy.clone();
        other.reason = Some("The settings file could not be read".into());
        assert!(!alert_carried(&other), "no row says this one");
        let mut healthy = fixture("healthy");
        assert!(!alert_carried(&healthy), "nothing is wrong");
        // An app that is named but fine does not carry it.
        healthy.reason = Some(format!("{} is odd", healthy.apps[0].name));
        assert!(!alert_carried(&healthy));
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
    /// controls (the pill, Settings, Close, History, Log) never move the
    /// list; every row and its button take the focus inside
    /// it.
    #[cfg(debug_assertions)]
    #[test]
    fn tab_goes_through_the_bars_and_the_scrolling_list() {
        use super::super::gallery::tests::tab_through;
        use crate::ui::View;
        let shot = SHOTS.iter().find(|s| s.state == "scroll").unwrap();
        let stops = tab_through(View::Hub, shot);
        assert!(stops.bottom > 0.0, "the list scrolls: {stops:?}");
        assert_eq!(stops.in_bars, 5, "{stops:?}");
        // Twelve apps with a button each.
        assert_eq!(stops.in_list, 24, "{stops:?}");
    }

    /// The summary line and Traybay's own row say the memory of all the
    /// apps and of the tray app itself in every shot, in words in full for
    /// a screen reader, and follow the figures.
    #[cfg(debug_assertions)]
    #[test]
    fn the_summary_and_the_own_row_say_their_figures_in_every_shot() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        for shot in SHOTS {
            let w = view_window(View::Hub, shot, Look::Light, Font::Test).unwrap();
            let hub = w.ui.hub();
            assert!(!hub.get_summary().is_empty(), "{}", shot.state);
            assert!(
                hub.get_summary_label().contains(hub.get_summary().as_str()),
                "{}: \"{}\" says \"{}\"",
                shot.state,
                hub.get_summary_label(),
                hub.get_summary()
            );
            assert!(hub.get_own().ends_with(" MB"), "{}", shot.state);
            assert!(
                hub.get_own_label().starts_with("Traybay itself, "),
                "{}: {}",
                shot.state,
                hub.get_own_label()
            );
            w.ui.hide().unwrap();
        }
        let busy = SHOTS.iter().find(|s| s.state == "busy").unwrap();
        let mut w = view_window(View::Hub, busy, Look::Light, Font::Test).unwrap();
        assert_eq!(w.ui.hub().get_summary(), "1.9 GB");
        assert_eq!(
            w.ui.hub().get_summary_label(),
            "3 of 4 running · 1.9 GB in all"
        );
        assert!(
            !w.ui.hub().get_summary_spark_line().is_empty(),
            "the apps' last 15 minutes together"
        );
        let mut snapshot = w.snapshot.clone();
        snapshot.pinned_running = 4;
        snapshot.pinned_text = "4 of 4 running".into();
        snapshot.memory.n8_mb = 2_150.0;
        snapshot.memory.text = "2.1 GB in all".into();
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(w.ui.hub().get_summary(), "2.1 GB");
        assert_eq!(
            w.ui.hub().get_summary_label(),
            "4 of 4 running · 2.1 GB in all"
        );
        w.ui.hide().unwrap();
    }

    /// A press and release at a point of the window.
    #[cfg(debug_assertions)]
    fn click(w: &super::super::gallery::ViewWindow, x: f32, y: f32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = slint::LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            },
            WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            },
        ] {
            w.window.dispatch_event(event);
        }
        w.draw().unwrap();
    }

    /// Where the pill is: the title bar's leftmost control.
    #[cfg(debug_assertions)]
    fn pill_at(w: &super::super::gallery::ViewWindow) -> (f32, f32) {
        use slint::platform::{Key, WindowEvent};
        let probe = w.ui.focus_probe();
        let mut at: Option<(f32, f32)> = None;
        for _ in 0..30 {
            let text: SharedString = Key::Tab.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
            let (x, top) = (probe.get_focused_x(), probe.get_focused_top());
            if probe.get_focused_in_bar() && top < 30.0 && at.is_none_or(|a| x + 4.0 < a.0) {
                at = Some((x + 4.0, (top + probe.get_focused_bottom()) / 2.0));
            }
        }
        at.expect("the title bar has controls")
    }

    /// A click on the pill asks for the status layer and a click on a row
    /// for its card, in place; a click on what is open asks to go back,
    /// which closes it. The summary line and Traybay's own row open nothing.
    #[cfg(debug_assertions)]
    #[test]
    fn the_pill_and_a_row_open_in_place_and_close_again() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::{Nav, View};
        let healthy = SHOTS.iter().find(|s| s.state == "healthy").unwrap();
        let mut w = view_window(View::Hub, healthy, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        let went = Rc::new(std::cell::RefCell::new(Vec::new()));
        let backs = Rc::new(std::cell::Cell::new(0));
        let log = went.clone();
        w.ui.global::<Nav>()
            .on_go(move |view, id| log.borrow_mut().push((view, id.to_string())));
        let count = backs.clone();
        w.ui.global::<Nav>()
            .on_back(move || count.set(count.get() + 1));
        let pill = pill_at(&w);
        let height = w.window.size().height as f32;
        // The summary line, under the title bar, and Traybay's own row, the
        // last of the list: neither is a button.
        click(&w, 100.0, 58.0);
        let rows = w.ui.hub().get_rows().row_count() as f32;
        click(&w, 100.0, 74.0 + rows * 49.0 + 24.0);
        assert!(went.borrow().is_empty(), "{:?}", went.borrow());
        click(&w, pill.0, pill.1);
        let first = w.ui.hub().get_rows().row_data(0).unwrap().id.to_string();
        click(&w, 100.0, 96.0);
        assert_eq!(
            *went.borrow(),
            [(View::Details, String::new()), (View::Panel, first.clone()),]
        );
        assert_eq!(backs.get(), 0);
        // Each one open: the same click closes it.
        let snapshot = w.snapshot.clone();
        for (view, id, at) in [
            (View::Details, "", pill),
            (View::Panel, first.as_str(), (100.0, 96.0)),
        ] {
            let before = backs.get();
            w.router.open_at(View::Hub, "");
            assert!(w.router.go(view, id));
            w.router.fill(&w.ui, &snapshot);
            w.draw().unwrap();
            assert_eq!(w.ui.global::<Nav>().get_page(), View::Hub, "{view:?}");
            click(&w, at.0, at.1);
            assert_eq!(backs.get(), before + 1, "{view:?} closes on its click");
        }
        // The status layer open: a click outside it, on the dimmed list,
        // closes it and presses nothing under it; so does Escape.
        for close in ["outside", "escape"] {
            let before = backs.get();
            w.router.open_at(View::Hub, "");
            assert!(w.router.go(View::Details, ""));
            w.router.fill(&w.ui, &snapshot);
            w.draw().unwrap();
            if close == "outside" {
                click(&w, 100.0, height - 60.0);
            } else {
                use slint::platform::{Key, WindowEvent};
                let text: SharedString = Key::Escape.into();
                w.window
                    .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                w.window.dispatch_event(WindowEvent::KeyReleased { text });
                w.draw().unwrap();
            }
            assert_eq!(backs.get(), before + 1, "{close} closes the layer");
        }
        assert_eq!(went.borrow().len(), 2, "nothing else was asked for");
        w.ui.hide().unwrap();
    }

    /// A row that says what is wrong leaves the line under the title bar
    /// out.
    #[cfg(debug_assertions)]
    #[test]
    fn the_line_under_the_title_bar_shows_only_what_no_row_says() {
        use super::super::gallery::{Font, Look, view_window};
        use crate::ui::View;
        let busy = SHOTS.iter().find(|s| s.state == "busy").unwrap();
        let w = view_window(View::Hub, busy, Look::Light, Font::Test).unwrap();
        assert!(!w.ui.hub().get_alert().is_empty());
        assert!(w.ui.hub().get_alert_carried(), "Lead Scraper's row says it");
        w.ui.hide().unwrap();

        // The line shows only when no row says what is wrong.
        let line = SHOTS.iter().find(|s| s.state == "alert-line").unwrap();
        let w = view_window(View::Hub, line, Look::Light, Font::Test).unwrap();
        assert!(!w.ui.hub().get_alert_carried());
        assert_eq!(
            w.ui.hub().get_alert(),
            "The settings file could not be read"
        );
        w.ui.hide().unwrap();
    }

    /// At the default height the trouble hub is taller than the window:
    /// Tab reaches every row and the list scrolls to it.
    #[cfg(debug_assertions)]
    #[test]
    fn the_trouble_hub_scrolls_and_tab_reaches_every_row() {
        use super::super::gallery::tests::tab_through;
        use crate::ui::View;
        let shot = SHOTS.iter().find(|s| s.state == "trouble").unwrap();
        let stops = tab_through(View::Hub, shot);
        assert!(stops.bottom > 0.0, "the trouble hub scrolls: {stops:?}");
        // The update banner's two buttons, three apps, and the two whose
        // button can be pressed (Restarting disables N8 Hotkeys' Stop; the
        // problem row takes no focus).
        assert_eq!(stops.in_list, 7, "{stops:?}");
    }

    /// A row's button runs the action its row drew, by the action's id, and
    /// none for a row without one.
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
        // Tab to the bottom bar: History is its first link.
        let mut in_foot = 0;
        for _ in 0..40 {
            tab(&w);
            if probe.get_focused_in_bar() && probe.get_focused_top() > height - 40.0 {
                in_foot += 1;
                break;
            }
        }
        assert_eq!(in_foot, 1, "Tab reached History");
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
