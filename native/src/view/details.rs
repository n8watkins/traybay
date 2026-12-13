//! Status details (copies `Details.tsx`; lane: details, which owns this file,
//! `ui/views/details.slint`, `ui/views/details-model.slint` and
//! `native/tests/goldens/view-details/`): the overall state, every app's
//! figures, the manifests that could not be read, the recent warnings, and
//! Copy status.
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use traybay_core::model::{AppView, HostSnapshot, ProblemView, WarningView};

use super::format;
use super::intent::{self, HostTarget, Intent};
use super::list;
use super::router::{Ctx, Models};
use crate::ui::{GlyphName, KeyValue, Level, OpenItem, TableRow, WarningItem};

/// The view's golden images (`router::Shot`): add a state here.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // The short window cuts the view and scrolls.
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("busy", "busy")
    },
    // The rest show the whole view (a height no setting has, for the picture
    // only), with the two warnings today's preview shows.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("busy-whole", "busy")
    },
    super::router::Shot {
        compact: true,
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("compact", "busy")
    },
    // A problem line, and the manifest that could not be read.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("trouble", "trouble")
    },
    // An error, a repeat and a long message among the warnings.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_warnings),
        ..super::router::Shot::of("warnings", "trouble")
    },
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("update-failed", "updateFailed")
    },
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("healthy", "healthy")
    },
    // No warnings: "None since ... started."
    super::router::Shot {
        height: WHOLE,
        ..super::router::Shot::of("quiet", "healthy")
    },
    // No apps at all: no Apps section.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_preview),
        ..super::router::Shot::of("empty", "empty")
    },
];

/// More than the tallest shot needs, so the window fits its content.
#[cfg(debug_assertions)]
const WHOLE: u32 = 1400;

#[cfg(debug_assertions)]
fn warning(at: &str, level: &str, message: &str, count: u32) -> WarningView {
    WarningView {
        at: at.into(),
        level: level.into(),
        message: message.into(),
        count,
    }
}

/// The two warnings of today's preview (`app/ui/preview/preview.ts`), so a
/// side-by-side picture compares like with like.
#[cfg(debug_assertions)]
fn stage_preview(stage: &mut super::router::Stage) {
    *stage.warnings = vec![
        warning("18:02", "warn", "leadscraper: Over its 1 GB warning", 1),
        warning(
            "17:41",
            "warn",
            "voicedock: could not start: bin/voicedock-hub.exe is missing",
            3,
        ),
    ];
}

#[cfg(debug_assertions)]
fn stage_warnings(stage: &mut super::router::Stage) {
    *stage.warnings = vec![
        warning("18:02", "error", "VoiceDock exited with code 1", 1),
        warning(
            "17:58",
            "warn",
            "Memory report from LeadScraper is late, so its figures come from the process list instead of its own status file",
            4,
        ),
        warning("17:40", "warn", "Update check failed", 2),
    ];
}

/// The columns' names a screen reader says.
const TITLES: [&str; 5] = ["App", "State", "Memory", "CPU", "Since"];

fn kv(key: &str, value: String) -> KeyValue {
    KeyValue {
        key: key.into(),
        value: value.into(),
    }
}

/// "Overall": today's `dl.kv`, row by row.
pub fn overall(s: &HostSnapshot) -> Vec<KeyValue> {
    let t = &s.tray;
    let private = |mb: Option<f64>| mb.map_or("-".into(), |m| format::memory(Some(m)));
    let mut out = vec![
        kv(
            "Status",
            format!(
                "{}{}",
                format::level_words(s.level),
                s.reason
                    .as_deref()
                    .filter(|r| !r.is_empty())
                    .map(|r| format!(": {r}"))
                    .unwrap_or_default()
            ),
        ),
        kv("Apps", format!("{} of {} running", s.running, s.total)),
        kv("Pressure sent", format::level_words(s.pressure).into()),
        kv("Memory in all", format::memory(Some(s.memory.n8_mb))),
        kv(
            "This app",
            format!(
                "{} in use, {} private{}",
                format::memory(Some(t.rss_mb)),
                private(t.private_mb),
                t.cpu_percent
                    .map(|c| format!(" · {} CPU", format::percent(Some(c))))
                    .unwrap_or_default()
            ),
        ),
    ];
    if t.window_mb > 0.0 {
        out.push(kv(
            "This window",
            format!(
                "{} in use, {} private",
                format::memory(Some(t.window_mb)),
                private(t.window_private_mb)
            ),
        ));
    }
    out
}

/// One app's row: name, state, memory (with a `*` when only the app
/// reports it), CPU, and when the app's verified process started.
pub fn app_row(app: &AppView) -> TableRow {
    let main = app.processes.iter().find(|p| p.verdict == "verified");
    let since = if app.running {
        format::since(main.map(|p| p.started_at.as_str()))
    } else {
        "-".into()
    };
    let cells = [
        app.name.clone(),
        format::sentence_case(&app.state),
        format::details_memory(app),
        format::percent(app.cpu_percent),
        since,
    ];
    let spoken: Vec<&str> = cells.iter().map(String::as_str).collect();
    TableRow {
        cells: ModelRc::from(Rc::new(VecModel::from(
            cells.iter().map(|c| c.as_str().into()).collect::<Vec<_>>(),
        ))),
        small: Default::default(),
        tag: Default::default(),
        tag_level: Level::Off,
        tooltip: Default::default(),
        label: format::table_row_label(&TITLES, &spoken).into(),
    }
}

/// Whether some app's memory cell is what the app reports inside WSL.
pub fn has_reported(apps: &[AppView]) -> bool {
    apps.iter()
        .any(|a| a.memory_mb.unwrap_or(0.0) == 0.0 && a.namespaced_mb.unwrap_or(0.0) > 0.0)
}

/// "Problems": a manifest that could not be read, by its id or its file.
pub fn problems(list: &[ProblemView]) -> Vec<WarningItem> {
    list.iter()
        .map(|p| WarningItem {
            time: Default::default(),
            text: format!("{}: {}", p.id.as_deref().unwrap_or(&p.file), p.message).into(),
            error: true,
        })
        .collect()
}

/// "Recent warnings": the time, the message and how often it came.
pub fn warnings(list: &[WarningView]) -> Vec<WarningItem> {
    list.iter()
        .map(|w| WarningItem {
            time: w.at.as_str().into(),
            text: if w.count > 1 {
                format!("{} ({} times)", w.message, w.count)
            } else {
                w.message.clone()
            }
            .into(),
            error: w.level == "error",
        })
        .collect()
}

fn opens() -> Vec<OpenItem> {
    [
        ("log", GlyphName::File, "Open tray log"),
        ("folder", GlyphName::Folder, "Open tray folder"),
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

/// Updates a list's model in place, or makes the model when another view
/// put a different one there.
fn put<T: Clone + PartialEq + 'static>(current: ModelRc<T>, items: Vec<T>) -> Option<ModelRc<T>> {
    match current.as_any().downcast_ref::<VecModel<T>>() {
        Some(model) => {
            list::sync(model, items.clone(), |item| item.clone());
            None
        }
        None => Some(ModelRc::from(Rc::new(VecModel::from(items)))),
    }
}

/// The apps' rows: a row whose words did not change keeps its model, so a
/// snapshot that changed nothing here touches nothing.
fn app_rows(shown: &ModelRc<TableRow>, apps: &[AppView]) -> Vec<TableRow> {
    let words = |r: &TableRow| r.cells.iter().collect::<Vec<_>>();
    apps.iter()
        .map(|a| {
            let row = app_row(a);
            shown
                .iter()
                .find(|old| words(old) == words(&row) && old.label == row.label)
                .unwrap_or(row)
        })
        .collect()
}

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let s = ctx.snapshot;
    let m = ui.details();
    if ctx.arrived {
        // Today's view mounts: a "Copied" from an earlier visit is gone.
        m.set_copied(Default::default());
    }
    if let Some(new) = put(m.get_overall(), overall(s)) {
        m.set_overall(new);
    }
    let rows = app_rows(&m.get_apps(), &s.apps);
    if let Some(new) = put(m.get_apps(), rows) {
        m.set_apps(new);
    }
    m.set_has_reported(has_reported(&s.apps));
    if let Some(new) = put(m.get_problems(), problems(&s.problems)) {
        m.set_problems(new);
    }
    if let Some(new) = put(m.get_warnings(), warnings(ctx.warnings)) {
        m.set_warnings(new);
    }
    if let Some(new) = put(m.get_opens(), opens()) {
        m.set_opens(new);
    }
}

/// What opening one of the two links asks for.
pub fn open_intent(key: &str) -> Option<Intent> {
    HostTarget::from_name(key)
        .filter(|t| matches!(t, HostTarget::Log | HostTarget::Folder))
        .map(Intent::OpenHost)
}

pub fn wire(ui: &dyn Models) {
    let m = ui.details();
    m.on_copy_status(|| {
        intent::copy_status(|ui, ok| {
            ui.details()
                .set_copied(if ok { "Copied" } else { "Could not copy" }.into());
        });
    });
    m.on_open(|key| {
        if let Some(intent) = open_intent(&key) {
            intent::send(intent);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    use crate::view::gallery::tests::tab_through;
    use crate::view::router::Shot;
    use slint::ComponentHandle;

    fn texts(items: &[KeyValue]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|i| (i.key.to_string(), i.value.to_string()))
            .collect()
    }

    #[test]
    fn the_overall_section_says_todays_rows() {
        let s = fixture("trouble");
        let rows = texts(&overall(&s));
        assert_eq!(rows[0].0, "Status");
        assert_eq!(
            rows[0].1, "Problem: VoiceDock: Stopped: crashed",
            "the level, then the reason"
        );
        assert_eq!(rows[1], ("Apps".into(), "1 of 3 running".into()));
        assert_eq!(rows[2].0, "Pressure sent");
        assert_eq!(rows[3], ("Memory in all".into(), "1.9 GB".into()));
        assert_eq!(rows[4].0, "This app");
        assert!(rows[4].1.contains(" in use, "), "{}", rows[4].1);
        assert!(rows[4].1.contains(" private"), "{}", rows[4].1);
        assert_eq!(rows[5].0, "This window", "the window costs something");
    }

    #[test]
    fn the_window_row_and_the_cpu_come_and_go() {
        let mut s = fixture("busy");
        s.tray.window_mb = 0.0;
        s.tray.cpu_percent = None;
        s.tray.private_mb = None;
        s.reason = None;
        let rows = texts(&overall(&s));
        assert!(rows.iter().all(|r| r.0 != "This window"));
        assert!(!rows[4].1.contains("CPU"), "{}", rows[4].1);
        assert!(rows[4].1.contains("- private"), "{}", rows[4].1);
        assert_eq!(
            rows[0].1,
            format::level_words(s.level),
            "no colon without a reason"
        );
        s.tray.window_mb = 90.0;
        s.tray.window_private_mb = None;
        s.tray.cpu_percent = Some(2.04);
        let rows = texts(&overall(&s));
        assert!(rows[4].1.ends_with(" · 2% CPU"), "{}", rows[4].1);
        assert!(rows[5].1.ends_with("- private"), "{}", rows[5].1);
    }

    #[test]
    fn an_app_row_has_the_five_cells_and_a_star_for_wsl() {
        let s = fixture("busy");
        let reported: Vec<_> = s
            .apps
            .iter()
            .filter(|a| a.memory_mb.unwrap_or(0.0) == 0.0 && a.namespaced_mb.unwrap_or(0.0) > 0.0)
            .collect();
        assert!(!reported.is_empty(), "the busy fixture has one");
        assert!(has_reported(&s.apps));
        let row = app_row(reported[0]);
        assert_eq!(row.cells.row_count(), 5);
        assert!(row.cells.row_data(2).unwrap().ends_with('*'));
        let app = &s.apps[0];
        let row = app_row(app);
        assert_eq!(row.cells.row_data(0).unwrap().as_str(), app.name);
        // The contract's state ("ready"), written as a word of the window.
        assert_eq!(
            row.cells.row_data(1).unwrap().as_str(),
            format::sentence_case(&app.state)
        );
        assert!(row.label.starts_with(&format!("App {}, State ", app.name)));
        let mut stopped = app.clone();
        stopped.running = false;
        assert_eq!(app_row(&stopped).cells.row_data(4).unwrap().as_str(), "-");
    }

    #[test]
    fn problems_and_warnings_read_as_today() {
        let s = fixture("trouble");
        let list = problems(&s.problems);
        assert_eq!(list.len(), 1);
        assert!(list[0].error && list[0].time.is_empty());
        assert!(list[0].text.starts_with("broken"), "{}", list[0].text);
        let list = warnings(&[
            WarningView {
                at: "09:01".into(),
                level: "error".into(),
                message: "Oops".into(),
                count: 1,
            },
            WarningView {
                at: "09:00".into(),
                level: "warn".into(),
                message: "Slow".into(),
                count: 3,
            },
        ]);
        assert_eq!(list[0].text.as_str(), "Oops");
        assert!(list[0].error);
        assert_eq!(list[1].text.as_str(), "Slow (3 times)");
        assert!(!list[1].error);
        assert_eq!(list[1].time.as_str(), "09:00");
    }

    #[test]
    fn only_the_log_and_the_folder_open() {
        assert_eq!(open_intent("log"), Some(Intent::OpenHost(HostTarget::Log)));
        assert_eq!(
            open_intent("folder"),
            Some(Intent::OpenHost(HostTarget::Folder))
        );
        assert_eq!(open_intent("settings"), None);
        assert_eq!(open_intent("release"), None);
    }

    /// "Copied" (or "Could not copy") goes back to "Copy status" after
    /// 2.5 s, as today's `setTimeout`.
    #[test]
    fn copied_goes_back_to_copy_status_after_two_and_a_half_seconds() {
        use super::super::gallery::{Font, Look, advance, view_window};
        use std::time::Duration;
        let shot = SHOTS.iter().find(|s| s.state == "healthy").unwrap();
        let w = view_window(crate::ui::View::Details, shot, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        let m = w.ui.details();
        assert_eq!(m.get_copied(), "");
        m.set_copied("Copied".into());
        w.draw().unwrap();
        advance(Duration::from_millis(2400));
        w.draw().unwrap();
        assert_eq!(m.get_copied(), "Copied", "still shown before 2.5 s");
        advance(Duration::from_millis(200));
        w.draw().unwrap();
        assert_eq!(m.get_copied(), "", "back to Copy status");
        w.ui.hide().unwrap();
    }

    /// A refresh keeps the keyboard focus where it is: on Copy status while
    /// the figures and the warnings change, and on the files' links while
    /// the warnings come and go above them.
    #[test]
    fn a_refresh_keeps_the_focus() {
        use super::super::gallery::{Font, Look, ViewWindow, view_window};
        use slint::SharedString;
        use slint::platform::{Key, WindowEvent};
        let shot = SHOTS.iter().find(|s| s.state == "busy-whole").unwrap();
        let mut w = view_window(crate::ui::View::Details, shot, Look::Light, Font::Test).unwrap();
        w.draw().unwrap();
        crate::view::session::arrived(&w.ui);
        // Whether the focused control is in a bar, and where it is.
        let focus = |w: &ViewWindow| {
            let probe = w.ui.focus_probe();
            (
                probe.get_focused_in_bar(),
                probe.get_focused_x(),
                probe.get_focused_top(),
            )
        };
        let tab = |w: &ViewWindow| {
            let text: SharedString = Key::Tab.into();
            w.window
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.window.dispatch_event(WindowEvent::KeyReleased { text });
            w.draw().unwrap();
        };
        let refresh = |w: &mut ViewWindow, change: &dyn Fn(&mut HostSnapshot)| {
            change(&mut w.snapshot);
            let snapshot = w.snapshot.clone();
            w.router.fill(&w.ui, &snapshot);
            w.draw().unwrap();
        };
        // Back and Close in the title bar, then Copy status in the list.
        for _ in 0..10 {
            tab(&w);
            if !focus(&w).0 {
                break;
            }
        }
        let (in_bar, _, copy_top) = focus(&w);
        assert!(!in_bar, "Tab reached Copy status");
        refresh(&mut w, &|s| {
            s.memory.n8_mb += 300.0;
            s.tray.rss_mb += 5.0;
            s.apps[0].cpu_percent = Some(41.0);
            s.apps[0].state = "busy".into();
        });
        w.router.warnings = Some(vec![warning("18:30", "error", "A new one", 1)]);
        refresh(&mut w, &|_| {});
        tab(&w);
        let log = focus(&w);
        assert!(
            !log.0 && log.2 > copy_top,
            "Tab after a refresh goes on from Copy status to Open tray log, not from the top: {log:?}"
        );
        // The warnings go: "None since ..." takes their place above.
        w.router.warnings = Some(Vec::new());
        refresh(&mut w, &|s| s.memory.n8_mb -= 300.0);
        tab(&w);
        let folder = focus(&w);
        assert!(
            !folder.0 && folder.1 > log.1,
            "Tab after a refresh goes on from Open tray log to Open tray folder: {folder:?}"
        );
        w.ui.hide().unwrap();
    }

    /// The bars never move the list; the list's controls (Copy status and
    /// the two links) scroll into view.
    #[test]
    fn tab_through_the_details() {
        let shot = Shot {
            height: 400,
            ..Shot::of("tab", "trouble")
        };
        let stops = tab_through(crate::ui::View::Details, &shot);
        assert!(stops.bottom > 0.0, "the list scrolled: {stops:?}");
        assert!(stops.in_bars >= 2, "{stops:?}");
        assert!(stops.in_list >= 3, "{stops:?}");
    }
}
