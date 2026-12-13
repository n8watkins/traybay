//! The status layer (`View::Details`, which the pill and the tray menu's
//! "Status" open over the hub; `ui/views/details-model.slint` and
//! `native/tests/goldens/view-details/`): the recent warnings and Copy
//! status. What is wrong is the hub's (`hub::issues`). Also what Traybay
//! itself costs right now, which About shows (`tray_facts`).
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use traybay_core::model::{AppView, HostSnapshot, WarningView};

use super::format;
use super::intent;
use super::list;
use super::router::{Ctx, Models};
use crate::ui::{KeyValue, WarningItem};

/// The view's golden images (`router::Shot`): add a state here.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // The status layer over the hub: what is wrong, and the recent warnings.
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("busy", "busy")
    },
    super::router::Shot {
        height: 600,
        stage: Some(stage_preview),
        ..super::router::Shot::of("busy-tall", "busy")
    },
    super::router::Shot {
        compact: true,
        stage: Some(stage_preview),
        ..super::router::Shot::of("compact", "busy")
    },
    // A problem line, and the manifest that could not be read.
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("trouble", "trouble")
    },
    // An error, a repeat and a long message among the warnings.
    super::router::Shot {
        stage: Some(stage_warnings),
        ..super::router::Shot::of("warnings", "trouble")
    },
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("update-failed", "updateFailed")
    },
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("healthy", "healthy")
    },
    // No warnings: "None since ... started."
    super::router::Shot {
        ..super::router::Shot::of("quiet", "healthy")
    },
    // No apps at all: no Apps section.
    super::router::Shot {
        stage: Some(stage_preview),
        ..super::router::Shot::of("empty", "empty")
    },
];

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

/// What Traybay itself costs right now, for About: the pressure it last
/// sent to the apps, this app's memory (in use and private) and processor
/// use, and its window's memory while it has one.
pub fn tray_facts(s: &HostSnapshot) -> Vec<KeyValue> {
    let t = &s.tray;
    let private = |mb: Option<f64>| mb.map_or("-".into(), |m| format::memory(Some(m)));
    let mut out = vec![
        kv("Pressure sent", format::level_words(s.pressure).into()),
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

/// "Recent warnings": the time, the message and how often it came.
pub fn warnings(list: &[WarningView], apps: &[AppView]) -> Vec<WarningItem> {
    list.iter()
        .map(|w| {
            let message = named(&w.message, apps);
            WarningItem {
                time: w.at.as_str().into(),
                text: format::keep_units(&if w.count > 1 {
                    format!("{message} ({} times)", w.count)
                } else {
                    message
                })
                .into(),
                error: w.level == "error",
            }
        })
        .collect()
}

/// A warning's message with the app it starts with said by its name: the
/// host writes "leadscraper: Over its 1 GB warning" (the app's id), and
/// the window says "Lead Scraper" everywhere else. The id stays when no
/// app of the snapshot has it (its manifest is gone or unknown).
pub fn named(message: &str, apps: &[AppView]) -> String {
    let Some((id, rest)) = message.split_once(": ") else {
        return message.into();
    };
    match apps.iter().find(|a| a.id.eq_ignore_ascii_case(id)) {
        Some(app) => format!("{}: {rest}", app.name),
        None => message.into(),
    }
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

pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let s = ctx.snapshot;
    let m = ui.details();
    if ctx.arrived {
        // Today's view mounts: a "Copied" from an earlier visit is gone.
        m.set_copied(Default::default());
    }
    if let Some(new) = put(m.get_warnings(), warnings(ctx.warnings, &s.apps)) {
        m.set_warnings(new);
    }
}

pub fn wire(ui: &dyn Models) {
    let m = ui.details();
    m.on_copy_status(|| {
        intent::copy_status(|ui, ok| {
            ui.details()
                .set_copied(if ok { "Copied" } else { "Could not copy" }.into());
        });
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
    fn about_says_what_traybay_costs_right_now() {
        let mut s = fixture("trouble");
        let rows = texts(&tray_facts(&s));
        assert_eq!(rows[0].0, "Pressure sent");
        assert_eq!(rows[1].0, "This app");
        assert!(rows[1].1.contains(" in use, "), "{}", rows[1].1);
        assert!(rows[1].1.contains(" private"), "{}", rows[1].1);
        assert_eq!(rows[2].0, "This window", "the window costs something");
        // The window's row and the processor use come and go.
        s.tray.window_mb = 0.0;
        s.tray.cpu_percent = None;
        s.tray.private_mb = None;
        let rows = texts(&tray_facts(&s));
        assert!(rows.iter().all(|r| r.0 != "This window"));
        assert!(!rows[1].1.contains("CPU"), "{}", rows[1].1);
        assert!(rows[1].1.contains("- private"), "{}", rows[1].1);
        s.tray.window_mb = 90.0;
        s.tray.window_private_mb = None;
        s.tray.cpu_percent = Some(2.04);
        let rows = texts(&tray_facts(&s));
        assert!(rows[1].1.ends_with(" · 2% CPU"), "{}", rows[1].1);
        assert!(rows[2].1.ends_with("- private"), "{}", rows[2].1);
    }

    #[test]
    fn warnings_say_the_apps_name_and_keep_units_together() {
        let list = warnings(
            &[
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
            ],
            &[],
        );
        // An app's id at the start becomes its name; an id no app has stays.
        let apps = fixture("busy").apps;
        let app = &apps[0];
        assert_eq!(
            named(&format!("{}: late by 10 s", app.id), &apps),
            format!("{}: late by 10 s", app.name)
        );
        assert_eq!(named("gone: late", &apps), "gone: late");
        assert_eq!(
            format::keep_units("late by 10 s, at 1 GB"),
            "late by 10\u{a0}s, at 1\u{a0}GB"
        );
        assert_eq!(
            format::keep_units("10 seconds, 3 times"),
            "10 seconds, 3 times"
        );
        assert_eq!(list[0].text.as_str(), "Oops");
        assert!(list[0].error);
        assert_eq!(list[1].text.as_str(), "Slow (3 times)");
        assert!(!list[1].error);
        assert_eq!(list[1].time.as_str(), "09:00");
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

    /// The status layer adds Copy status and its Close to the hub's stops,
    /// and moves nothing.
    #[test]
    fn tab_reaches_the_layers_two_controls() {
        let shot = SHOTS.iter().find(|s| s.state == "busy").unwrap();
        let hub = tab_through(crate::ui::View::Hub, &Shot::of("busy", "busy"));
        let layer = tab_through(crate::ui::View::Details, shot);
        assert_eq!(layer.in_bars, hub.in_bars + 2, "{layer:?} {hub:?}");
        assert_eq!(layer.in_list, hub.in_list, "{layer:?} {hub:?}");
    }
}
