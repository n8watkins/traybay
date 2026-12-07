//! Resource history (`History.tsx`; lane: history; owns this file,
//! `ui/views/history.slint`, `ui/views/history-model.slint` and
//! `native/tests/goldens/view-history/`): the range buttons, then one section
//! per app (or the one app the panel names) with its chart, read from the
//! day files when the view arrives and when the range changes, never on a
//! refill of a new snapshot.
#![forbid(unsafe_code)]

use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use traybay_core::model::HistoryView;

use super::format;
use super::icons;
use super::intent::{self, HistoryOf, HistoryReply, Range};
use super::list;
use super::router::{Ctx, Models};
use crate::ui::{AppMark, HistorySection, HistoryState};

/// The view's golden images (`router::Shot`); the fixtures' icons are the
/// spec's examples (`gallery::fixture` resolves them). Each stage says what
/// the day files hold, since a picture has no host to read them.
#[cfg(debug_assertions)]
pub const SHOTS: &[super::router::Shot] = &[
    // Every app shown in Traybay, then Traybay, over 24 hours (the short
    // window cuts it and scrolls).
    super::router::Shot {
        stage: Some(stage_recorded),
        ..super::router::Shot::of("busy", "busy")
    },
    // The whole list, for the side-by-side sheets: a height no setting has.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_recorded),
        ..super::router::Shot::of("whole", "busy")
    },
    // The same over 7 days.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_week),
        ..super::router::Shot::of("week", "busy")
    },
    // One app, from its panel.
    super::router::Shot {
        app: "voicedock",
        stage: Some(stage_recorded),
        ..super::router::Shot::of("app", "busy")
    },
    // Traybay's own history.
    super::router::Shot {
        app: "traybay",
        stage: Some(stage_recorded),
        ..super::router::Shot::of("own", "busy")
    },
    // No reply yet.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_reading),
        ..super::router::Shot::of("reading", "busy")
    },
    // The day files hold nothing.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_nothing),
        ..super::router::Shot::of("nothing", "busy")
    },
    // The same over 7 days.
    super::router::Shot {
        height: WHOLE,
        stage: Some(stage_nothing_week),
        ..super::router::Shot::of("nothing-week", "busy")
    },
    // Compact rows change nothing here, but the picture says so.
    super::router::Shot {
        compact: true,
        stage: Some(stage_recorded),
        ..super::router::Shot::of("compact", "busy")
    },
];

/// The height limit of the pictures that show every section.
#[cfg(debug_assertions)]
const WHOLE: u32 = 1400;

/// The span's words, as `History.tsx`'s "24 hours" and "7 days".
fn span(range: Range) -> &'static str {
    match range {
        Range::Day => "24 hours",
        Range::Week => "7 days",
    }
}

fn range_of(week: bool) -> Range {
    if week { Range::Week } else { Range::Day }
}

/// Whose history an app id names; empty for every app.
fn of_id(id: &str) -> HistoryOf {
    if id.is_empty() {
        HistoryOf::All
    } else {
        HistoryOf::App(id.into())
    }
}

/// A section that has no reply yet.
fn reading(id: &str, name: &str, icon: AppMark, week: bool) -> HistorySection {
    HistorySection {
        id: id.into(),
        name: name.into(),
        icon,
        week,
        state: HistoryState::Reading,
        memory_line: Default::default(),
        memory_fill: Default::default(),
        cpu_line: Default::default(),
        chart_label: Default::default(),
        legend_memory: Default::default(),
        legend_cpu: Default::default(),
        nothing: Default::default(),
    }
}

/// `section` with what a reply read for it: the chart and its legend, or the
/// line that nothing was recorded (also when the reply has nothing for it).
fn answered(section: &HistorySection, read: Option<&HistoryView>, range: Range) -> HistorySection {
    let mut out = reading(
        &section.id,
        &section.name,
        section.icon.clone(),
        range == Range::Week,
    );
    match read.filter(|h| format::has_history(Some(&h.memory_mb))) {
        Some(h) => {
            let chart = format::chart(&h.memory_mb, &h.cpu_percent);
            let words = format::chart_words(
                &section.name,
                Some(span(range)),
                &h.memory_mb,
                &h.cpu_percent,
            );
            out.state = HistoryState::Chart;
            out.memory_line = chart.memory.line.into();
            out.memory_fill = chart.memory.fill.into();
            out.cpu_line = chart.cpu.into();
            out.chart_label = words.label.into();
            out.legend_memory = words.memory.into();
            out.legend_cpu = words.cpu.into();
        }
        None => {
            out.state = HistoryState::Nothing;
            out.nothing = format!("Nothing recorded in the last {}.", span(range)).into();
        }
    }
    out
}

/// The sections to show: the apps `History.tsx` lists (`history_ids`), each
/// with its name and icon, Traybay last.
fn sections(ctx: &mut Ctx, week: bool) -> Vec<HistorySection> {
    let of = of_id(ctx.app.unwrap_or(""));
    intent::history_ids(ctx.snapshot, &of)
        .into_iter()
        .map(|id| {
            if id == "traybay" {
                return reading(
                    &id,
                    super::PRODUCT,
                    AppMark {
                        image: icons::traybay(),
                        ..AppMark::default()
                    },
                    week,
                );
            }
            let app = ctx.snapshot.apps.iter().find(|a| a.id == id);
            let name = app.map(|a| a.name.as_str()).unwrap_or(&id);
            let icon = ctx
                .icons
                .mark(&id, name, app.and_then(|a| a.icon.as_deref()));
            reading(&id, name, icon, week)
        })
        .collect()
}

/// Asks for a history; the reply fills the sections.
fn ask(of: HistoryOf, range: Range) {
    let done = |ui: &dyn Models, reply: HistoryReply| apply(ui, reply);
    #[cfg(debug_assertions)]
    if fake::asked(of.clone(), range, Box::new(done)) {
        return;
    }
    intent::history(of, range, done);
}

/// A reply, unless the view moved on: its `of` and `range` are what shows.
fn apply(ui: &dyn Models, reply: HistoryReply) {
    let m = ui.history();
    if reply.of != of_id(&m.get_app_id()) || reply.range != range_of(m.get_week()) {
        return;
    }
    let sections = m.get_sections();
    let Some(model) = sections.as_any().downcast_ref::<VecModel<HistorySection>>() else {
        return;
    };
    for i in 0..model.row_count() {
        let Some(section) = model.row_data(i) else {
            continue;
        };
        let read = reply
            .items
            .iter()
            .find(|(id, _)| *id == section.id.as_str())
            .map(|(_, h)| h);
        // An app that joined after this read began is not in it: it keeps
        // reading until the read its arrival asked for. A reply with no items
        // (nothing to read) answers every section.
        if read.is_none() && !reply.items.is_empty() {
            continue;
        }
        let next = answered(&section, read, reply.range);
        if next != section {
            model.set_row_data(i, next);
        }
    }
}

/// Called with the latest snapshot whenever the view shows or the snapshot
/// changes. The history is read when the view arrives and when an app joins
/// or leaves the list (a section that mounts reads), not on every refill.
pub fn fill(ui: &dyn Models, ctx: &mut Ctx) {
    let m = ui.history();
    let app = ctx.app.unwrap_or("");
    #[cfg(debug_assertions)]
    let start_week = fake::start_week();
    #[cfg(not(debug_assertions))]
    let start_week = false;
    if ctx.arrived {
        // Mounted again: 24 hours, and every section reads.
        m.set_week(start_week);
        m.set_sections(ModelRc::default());
    }
    m.set_app_id(app.into());
    let week = m.get_week();
    let wanted = sections(ctx, week);
    let current = m.get_sections();
    let mut asked = ctx.arrived;
    match current.as_any().downcast_ref::<VecModel<HistorySection>>() {
        Some(model) => {
            let before: Vec<_> = model.iter().map(|s| s.id).collect();
            // What each section holds stays; its name and icon are today's.
            let items = wanted
                .into_iter()
                .map(|w| match model.iter().find(|s| s.id == w.id) {
                    Some(held) => HistorySection {
                        name: w.name,
                        icon: w.icon,
                        ..held
                    },
                    None => w,
                })
                .collect::<Vec<_>>();
            let after: Vec<_> = items.iter().map(|s| s.id.clone()).collect();
            list::sync(model, items, |s| s.id.clone());
            asked |= before != after;
        }
        None => {
            m.set_sections(ModelRc::from(Rc::new(VecModel::from(wanted))));
            asked = true;
        }
    }
    if asked {
        ask(of_id(app), range_of(week));
    }
    #[cfg(debug_assertions)]
    fake::answer(ui);
}

pub fn wire(ui: &dyn Models) {
    ui.history()
        .on_range_chosen(|app, week| ask(of_id(&app), range_of(week)));
}

/// The pictures' and tests' stand-in for the host: it answers (or does not)
/// instead of the day files, on the thread that draws.
#[cfg(debug_assertions)]
mod fake {
    use std::cell::RefCell;

    use super::*;
    use crate::view::intent::Reply;

    /// A read waiting for its answer.
    pub struct Asked {
        pub of: HistoryOf,
        pub range: Range,
        pub done: Reply<HistoryReply>,
    }

    /// What the day files hold for an app over a range.
    pub type Answer = fn(&str, Range) -> HistoryView;

    #[derive(Default)]
    struct Host {
        /// True once a stage or a test installed the stand-in.
        on: bool,
        answer: Option<Answer>,
        week: bool,
        waiting: Vec<Asked>,
        /// Every read asked for, in order.
        log: Vec<(HistoryOf, Range)>,
    }

    thread_local! {
        static HOST: RefCell<Host> = RefCell::new(Host::default());
    }

    /// Installs the stand-in for this thread: `answer` for every read (none:
    /// it never replies), starting on 7 days when `week`.
    ///
    /// Only on the pictures' headless platform: Slint's platform is set once
    /// per thread, so a thread that draws a real window can never take it
    /// (and a thread that took it never draws a real window).
    pub fn install(answer: Option<Answer>, week: bool) {
        if let Err(e) = crate::view::gallery::headless() {
            panic!("the history's stand-in is for the headless pictures only: {e}");
        }
        HOST.with(|h| {
            *h.borrow_mut() = Host {
                on: true,
                answer,
                week,
                ..Host::default()
            }
        });
    }

    pub fn start_week() -> bool {
        HOST.with(|h| h.borrow().on && h.borrow().week)
    }

    /// Takes a read when the stand-in is installed.
    pub fn asked(of: HistoryOf, range: Range, done: Reply<HistoryReply>) -> bool {
        HOST.with(|h| {
            let mut h = h.borrow_mut();
            if !h.on {
                return false;
            }
            h.log.push((of.clone(), range));
            h.waiting.push(Asked { of, range, done });
            true
        })
    }

    /// Every read asked for since the stand-in was installed.
    #[cfg(test)]
    pub fn log() -> Vec<(HistoryOf, Range)> {
        HOST.with(|h| h.borrow().log.clone())
    }

    /// Replies to every waiting read with the stand-in's answer, in the
    /// order they were asked. A read nobody answers stays waiting.
    pub fn answer(ui: &dyn Models) {
        let (answer, waiting) = HOST.with(|h| {
            let mut h = h.borrow_mut();
            (h.answer, std::mem::take(&mut h.waiting))
        });
        let Some(answer) = answer else {
            HOST.with(|h| h.borrow_mut().waiting.extend(waiting));
            return;
        };
        for asked in waiting {
            let ids = ui
                .history()
                .get_sections()
                .iter()
                .map(|s| s.id.to_string())
                .collect::<Vec<_>>();
            let items = ids
                .into_iter()
                .map(|id| {
                    let h = answer(&id, asked.range);
                    (id, h)
                })
                .collect();
            (asked.done)(
                ui,
                HistoryReply {
                    of: asked.of,
                    range: asked.range,
                    items,
                },
            );
        }
    }

    /// Takes the waiting reads: a test answers them in its own order.
    #[cfg(test)]
    pub fn take_waiting() -> Vec<Asked> {
        HOST.with(|h| std::mem::take(&mut h.borrow_mut().waiting))
    }

    /// The same numbers as today's preview (`preview.ts`'s `history`), so the
    /// pictures of both draw the same lines.
    pub fn preview_answer(id: &str, range: Range) -> HistoryView {
        let (steps, interval) = match range {
            Range::Day => (288, 300),
            Range::Week => (168, 3600),
        };
        let seed = id.chars().count() as u64;
        HistoryView {
            interval_seconds: interval,
            memory_mb: series(200.0 + seed as f64 * 40.0, 80.0, seed, steps),
            cpu_percent: series(4.0, 6.0, seed + 1, steps),
        }
    }

    /// Nothing recorded.
    pub fn silent_answer(_: &str, range: Range) -> HistoryView {
        HistoryView {
            interval_seconds: 300,
            memory_mb: vec![0.0; if range == Range::Day { 288 } else { 168 }],
            cpu_percent: vec![0.0; if range == Range::Day { 288 } else { 168 }],
        }
    }

    /// `series` of `preview/fixtures.ts`: a deterministic wobble.
    fn series(base: f64, wobble: f64, seed: u64, steps: usize) -> Vec<f64> {
        let mut x = seed;
        (0..steps)
            .map(|_| {
                x = (x * 9301 + 49297) % 233280;
                let v = base + (x as f64 / 233280.0 - 0.5) * wobble;
                (((v * 10.0) + 0.5).floor() / 10.0).max(0.0)
            })
            .collect()
    }
}

#[cfg(debug_assertions)]
fn stage_recorded(_: &mut super::router::Stage) {
    fake::install(Some(fake::preview_answer), false);
}

#[cfg(debug_assertions)]
fn stage_week(_: &mut super::router::Stage) {
    fake::install(Some(fake::preview_answer), true);
}

#[cfg(debug_assertions)]
fn stage_reading(_: &mut super::router::Stage) {
    fake::install(None, false);
}

#[cfg(debug_assertions)]
fn stage_nothing(_: &mut super::router::Stage) {
    fake::install(Some(fake::silent_answer), false);
}

#[cfg(debug_assertions)]
fn stage_nothing_week(_: &mut super::router::Stage) {
    fake::install(Some(fake::silent_answer), true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::gallery::{Font, Look, ViewWindow, view_window};
    use crate::view::router::Shot;
    use slint::platform::{Key, WindowEvent};

    fn shot(state: &str) -> &'static Shot {
        SHOTS.iter().find(|s| s.state == state).unwrap()
    }

    fn open(state: &str) -> ViewWindow {
        let w = view_window(
            crate::ui::View::History,
            shot(state),
            Look::Light,
            Font::Test,
        )
        .unwrap();
        w.draw().unwrap();
        w
    }

    fn sections_of(w: &ViewWindow) -> Vec<HistorySection> {
        w.ui.history().get_sections().iter().collect()
    }

    fn refill(w: &mut ViewWindow) {
        let snapshot = w.snapshot.clone();
        w.router.fill(&w.ui, &snapshot);
        w.draw().unwrap();
    }

    fn press(w: &ViewWindow, key: Key) {
        let text: slint::SharedString = key.into();
        w.window
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.window.dispatch_event(WindowEvent::KeyReleased { text });
        w.draw().unwrap();
    }

    /// Tabs to the range buttons and says where each stands.
    fn range_buttons(w: &ViewWindow) -> (f32, f32) {
        let probe = w.ui.focus_probe();
        let mut at = Vec::new();
        for _ in 0..8 {
            press(w, Key::Tab);
            // The first stop is the view's top (x 0), not a control.
            if !probe.get_focused_in_bar() && probe.get_focused_x() > 0.0 {
                at.push(probe.get_focused_x());
                if at.len() == 2 {
                    break;
                }
            }
        }
        assert_eq!(at.len(), 2, "the two range buttons take the focus");
        (at[0], at[1])
    }

    #[test]
    fn every_app_shown_then_traybay_each_with_its_chart() {
        let w = open("whole");
        let names: Vec<String> = sections_of(&w).iter().map(|s| s.name.to_string()).collect();
        let hosted: Vec<String> = w
            .snapshot
            .apps
            .iter()
            .filter(|a| a.hosted)
            .map(|a| a.name.clone())
            .chain([crate::view::PRODUCT.to_string()])
            .collect();
        assert_eq!(names, hosted);
        for s in sections_of(&w) {
            assert_eq!(s.state, HistoryState::Chart, "{}", s.name);
            assert!(
                s.legend_memory.starts_with("Memory, max "),
                "{}",
                s.legend_memory
            );
            assert!(s.legend_cpu.starts_with("CPU, max "), "{}", s.legend_cpu);
            assert!(s.chart_label.contains("over the last 24 hours"));
        }
    }

    #[test]
    fn one_app_from_the_panel_shows_only_that_app() {
        let w = open("app");
        let s = sections_of(&w);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].id, "voicedock");
        let w = open("own");
        let s = sections_of(&w);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].id, "traybay");
        assert_eq!(s[0].name, crate::view::PRODUCT);
    }

    #[test]
    fn a_section_reads_until_its_reply_then_says_when_nothing_is_recorded() {
        let w = open("reading");
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.state == HistoryState::Reading)
        );
        let w = open("nothing");
        for s in sections_of(&w) {
            assert_eq!(s.state, HistoryState::Nothing);
            assert_eq!(s.nothing, "Nothing recorded in the last 24 hours.");
        }
        let w = open("nothing-week");
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.nothing == "Nothing recorded in the last 7 days.")
        );
    }

    #[test]
    fn the_read_happens_on_arrival_and_on_a_range_change_not_on_fill() {
        let mut w = open("busy");
        let day = (HistoryOf::All, Range::Day);
        assert_eq!(fake::log(), vec![day.clone()]);
        // New snapshots arrive: nothing is read again.
        for _ in 0..3 {
            refill(&mut w);
        }
        assert_eq!(fake::log(), vec![day.clone()]);
        // The buttons: "24 hours" is chosen already (no read), "7 days" reads.
        range_buttons(&w);
        press(&w, Key::Space);
        assert!(w.ui.history().get_week());
        assert_eq!(fake::log(), vec![day, (HistoryOf::All, Range::Week)]);
        // 7 days again changes nothing.
        press(&w, Key::Space);
        assert_eq!(fake::log().len(), 2);
    }

    #[test]
    fn the_focus_on_a_range_button_survives_a_fill() {
        let mut w = open("busy");

        let (day_x, _) = range_buttons(&w);
        press(&w, Key::Space);
        assert!(w.ui.history().get_week());
        let (serial, x) = (
            w.ui.focus_probe().get_focused_serial(),
            w.ui.focus_probe().get_focused_x(),
        );
        assert_ne!(x, day_x, "the focus is on 7 days");
        for _ in 0..2 {
            refill(&mut w);
        }
        assert!(w.ui.history().get_week(), "the choice stays");
        assert_eq!(w.ui.focus_probe().get_focused_serial(), serial);
        // Shift+Tab goes back to "24 hours": the focus was still on 7 days.
        press(&w, Key::Backtab);
        assert_eq!(w.ui.focus_probe().get_focused_x(), day_x);
    }

    #[test]
    fn a_reply_for_another_range_or_another_view_is_dropped() {
        let mut w = open("reading");
        // Two reads wait: 24 hours (arrival), then 7 days.
        w.ui.history().set_week(true);
        w.ui.history().invoke_range_chosen("".into(), true);
        let waiting = fake::take_waiting();
        assert_eq!(waiting.len(), 2);
        let ids: Vec<String> = sections_of(&w).iter().map(|s| s.id.to_string()).collect();
        let reply = |of: HistoryOf, range: Range| HistoryReply {
            of,
            range,
            items: ids
                .iter()
                .map(|id| (id.clone(), fake::preview_answer(id, range)))
                .collect(),
        };
        let mut waiting = waiting.into_iter();
        let day = waiting.next().unwrap();
        let week = waiting.next().unwrap();
        // The 24 hours reply comes late: 7 days shows, so it is dropped.
        (day.done)(&w.ui, reply(HistoryOf::All, Range::Day));
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.state == HistoryState::Reading)
        );
        // A reply of another app's view is dropped too.
        (week.done)(
            &w.ui,
            reply(HistoryOf::App("voicedock".into()), Range::Week),
        );
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.state == HistoryState::Reading)
        );
        // The right one fills the sections.
        apply(&w.ui, reply(HistoryOf::All, Range::Week));
        w.draw().unwrap();
        for s in sections_of(&w) {
            assert_eq!(s.state, HistoryState::Chart);
            assert!(s.week);
            assert!(s.chart_label.contains("over the last 7 days"));
        }
        refill(&mut w);
    }

    #[test]
    fn an_app_missing_from_a_reply_keeps_reading_and_an_empty_reply_says_nothing() {
        let mut w = open("reading");
        let ids: Vec<String> = sections_of(&w).iter().map(|s| s.id.to_string()).collect();
        // A read that began before the first app joined: it names the rest.
        let items = ids
            .iter()
            .skip(1)
            .map(|id| (id.clone(), fake::preview_answer(id, Range::Day)))
            .collect();
        apply(
            &w.ui,
            HistoryReply {
                of: HistoryOf::All,
                range: Range::Day,
                items,
            },
        );
        let s = sections_of(&w);
        assert_eq!(s[0].state, HistoryState::Reading, "{}", s[0].name);
        assert!(s[1..].iter().all(|s| s.state == HistoryState::Chart));
        // Nothing to read at all: every section says so.
        apply(
            &w.ui,
            HistoryReply {
                of: HistoryOf::All,
                range: Range::Day,
                items: Vec::new(),
            },
        );
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.state == HistoryState::Nothing)
        );
        refill(&mut w);
    }

    #[test]
    fn a_section_of_the_other_range_reads_again_until_its_reply() {
        let mut w = open("busy");
        assert!(
            sections_of(&w)
                .iter()
                .all(|s| s.state == HistoryState::Chart && !s.week)
        );
        // Choose 7 days with nobody answering: the sections read again.
        fake::install(None, false);
        w.ui.history().set_week(true);
        w.ui.history().invoke_range_chosen("".into(), true);
        w.draw().unwrap();
        let waiting = fake::take_waiting();
        assert_eq!(waiting.len(), 1);
        assert!(sections_of(&w).iter().all(|s| !s.week));
        refill(&mut w);
    }

    #[test]
    fn an_app_joining_the_list_is_read_but_a_plain_refill_is_not() {
        let mut w = open("busy");
        let reads = fake::log().len();
        let mut snapshot = w.snapshot.clone();
        let gone = snapshot.apps.remove(1);
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(fake::log().len(), reads + 1, "{} left", gone.name);
        w.router.fill(&w.ui, &snapshot);
        assert_eq!(fake::log().len(), reads + 1);
    }

    #[test]
    fn the_first_fill_of_a_new_arrival_starts_on_24_hours() {
        let mut w = open("week");
        assert!(w.ui.history().get_week());
        // Going away and coming back mounts the view again.
        w.router.open_at(crate::ui::View::Hub, "");
        refill(&mut w);
        fake::install(Some(fake::preview_answer), false);
        w.router.open_at(crate::ui::View::History, "");
        refill(&mut w);
        assert!(!w.ui.history().get_week());
        assert_eq!(fake::log().last().unwrap().1, Range::Day);
    }

    #[test]
    fn tab_goes_through_the_buttons_and_the_bars() {
        use crate::view::gallery::tests::tab_through;
        let stops = tab_through(crate::ui::View::History, shot("whole"));
        assert!(stops.in_list >= 2, "the two range buttons: {stops:?}");
    }
}
