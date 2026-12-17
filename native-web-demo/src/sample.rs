//! The sample host: the native app's own fixtures (`native/fixtures/*.json`,
//! the snapshots its golden pictures are drawn from) played back with a
//! little deterministic drift, and the window's commands carried out on the
//! copy, so switches stay switched and Stop stops (by way of "Stopping").
//! The summary (level, headline, counts) is worked out again with
//! traybay-core's own functions after every change. No app is started,
//! stopped or read: nothing here leaves the page.

use std::path::Path;
use std::sync::Mutex;

use slint::Image;
use traybay_core::command::Command;
use traybay_core::model::{
    ActionKindView, AppView, HistoryView, HostSnapshot, LevelName, WarningView,
};
use traybay_core::pins;
use traybay_core::settings::Channel;
use traybay_core::util::{mb_text, round1};

use crate::view::session::Source;

/// The fixtures, by name, as the native app's tests know them.
const FIXTURES: &[(&str, &str)] = &[
    ("busy", include_str!("../../native/fixtures/busy.json")),
    (
        "trouble",
        include_str!("../../native/fixtures/trouble.json"),
    ),
];

/// The spec's example icons, which the fixtures name (`icons/voicedock.svg`).
const ICONS: &[(&str, &[u8])] = &[
    (
        "voicedock.svg",
        include_bytes!("../../spec/examples/icons/voicedock.svg"),
    ),
    (
        "n8hotkeys.svg",
        include_bytes!("../../spec/examples/icons/n8hotkeys.svg"),
    ),
    (
        "leadscraper.svg",
        include_bytes!("../../spec/examples/icons/leadscraper.svg"),
    ),
    (
        "n8commentary.svg",
        include_bytes!("../../spec/examples/icons/n8commentary.svg"),
    ),
];

/// What the window reads besides the snapshot: the example icons, compiled
/// in, and the sample's recent warnings.
pub struct Sample;

pub static SAMPLE: Sample = Sample;

/// The recent warnings the fixture in play comes with, newest first.
static WARNINGS: Mutex<Vec<WarningView>> = Mutex::new(Vec::new());

impl Source for Sample {
    fn icon(&self, path: &Path) -> Result<Image, &'static str> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("no file name")?;
        let bytes = ICONS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| *b)
            .ok_or("the demo has no such icon")?;
        Image::load_from_svg_data(bytes).map_err(|_| "the SVG cannot be read")
    }

    fn warnings(&self) -> Vec<WarningView> {
        WARNINGS.lock().map(|w| w.clone()).unwrap_or_default()
    }
}

/// A fixture as the demo shows it: this release's version, and an update to
/// the next one when `update` is set.
fn fixture(name: &str, update: bool) -> HostSnapshot {
    let (_, text) = FIXTURES
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or(&FIXTURES[0]);
    let mut snapshot: HostSnapshot = serde_json::from_str(text).expect("the fixtures read");
    // The fixtures carry a test version; the demo shows the release's, and
    // an update offer is for a version after it.
    let version = env!("TRAYBAY_VERSION");
    snapshot.version = version.into();
    snapshot.update.available = None;
    snapshot.update.url = None;
    if update {
        let next = next_minor(version);
        snapshot.update.url = Some("https://github.com/n8watkins/traybay/releases".into());
        // The default is Install automatically (D72): the update is
        // downloaded and checked in the background and kept ready for the
        // next start, so the offer is the "is ready" state.
        snapshot.update.staged = Some(next.clone());
        snapshot.update.available = Some(next);
    }
    snapshot
}

/// `0.9.2` -> `0.10.0`.
fn next_minor(version: &str) -> String {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    format!("{major}.{}.0", minor + 1)
}

/// The log lines a fixture comes with, as Traybay's log words them
/// (`traybay_core::host`), at times shortly before now.
fn warnings_for(name: &str) -> Vec<WarningView> {
    let lines: &[(i64, &str, &str, u32)] = match name {
        "trouble" => &[
            (
                2,
                "warn",
                "voicedock: exited; not restarted again: crashed 3 times in 10 minutes",
                1,
            ),
            (
                6,
                "warn",
                "voicedock: could not start: bin/voicedock-hub.exe is missing",
                3,
            ),
            (
                41,
                "warn",
                "broken.json: Manifest invalid: /status: \"type\" is required",
                1,
            ),
        ],
        _ => &[
            (4, "warn", "leadscraper: Over its 1 GB warning", 1),
            (
                52,
                "warn",
                "Update check failed: the feed did not answer in 10 s",
                1,
            ),
        ],
    };
    let now = chrono::Local::now();
    lines
        .iter()
        .map(|(minutes, level, message, count)| WarningView {
            at: (now - chrono::Duration::minutes(*minutes))
                .format("%b %-d %H:%M")
                .to_string(),
            level: (*level).into(),
            message: (*message).into(),
            count: *count,
        })
        .collect()
}

/// What happened to a command.
pub enum Applied {
    /// The sample changed: show it.
    Done,
    /// Done, and later steps follow (Starting, Stopping): `(after ms, app)`.
    Later(Vec<(u32, String)>),
    /// Only Traybay on Windows can do it: what it does there, to finish
    /// "On Windows, this ..." in a tip ("looks for a newer Traybay now").
    Windows(String),
    /// Nothing to show (the window opened or closed, and the like).
    Nothing,
}

pub struct SampleHost {
    /// The fixture as read, with the changes the user made to settings:
    /// drift moves around these figures, never away.
    base: HostSnapshot,
    pub now: HostSnapshot,
    /// The memory of Traybay itself in the fixture's total ("in all").
    own_mb: f64,
    tick: u64,
}

impl SampleHost {
    /// The fixture `name` (`busy` or `trouble`), with an update offer when
    /// `update` is set.
    pub fn new(name: &str, update: bool) -> SampleHost {
        let base = fixture(name, update);
        if let Ok(mut w) = WARNINGS.lock() {
            *w = warnings_for(name);
        }
        let apps_mb: f64 = base
            .apps
            .iter()
            .filter(|a| pins::in_hub(a) && a.running)
            .map(pins::row_mb)
            .sum();
        let own_mb = (base.memory.n8_mb - apps_mb).max(0.0);
        let mut host = SampleHost {
            now: base.clone(),
            base,
            own_mb,
            tick: 0,
        };
        host.recount();
        host
    }

    /// One reading: every running app's memory and processor move a little
    /// around the fixture's (a fixed pattern by tick and app, so every visit
    /// plays the same), and its sparkline scrolls through the fixture's own
    /// readings.
    pub fn tick(&mut self) {
        self.tick += 1;
        let t = self.tick as f64;
        for (i, app) in self.now.apps.iter_mut().enumerate() {
            let Some(base) = self.base.apps.iter().find(|a| a.id == app.id) else {
                continue;
            };
            if !app.running || !base.running || app.pending.is_some() || app.state != base.state {
                continue;
            }
            let k = i as f64 + 1.0;
            let wave = (t * 0.7 / k).sin() * 0.6 + (t * 0.23 + k).sin() * 0.4;
            if let (Some(m), Some(b)) = (app.memory_mb.as_mut(), base.memory_mb) {
                *m = (b * (1.0 + 0.01 * wave)).round();
            }
            if let (Some(c), Some(b)) = (app.cpu_percent.as_mut(), base.cpu_percent) {
                *c = round1((b * (1.0 + 0.25 * wave)).max(0.0));
            }
            if let (Some(h), Some(bh)) = (app.history.as_mut(), base.history.as_ref()) {
                for (now, was) in [
                    (&mut h.memory_mb, &bh.memory_mb),
                    (&mut h.cpu_percent, &bh.cpu_percent),
                ] {
                    if !was.is_empty() {
                        let n = self.tick as usize % was.len();
                        *now = was[n..].iter().chain(&was[..n]).copied().collect();
                    }
                }
            }
        }
        self.recount();
    }

    /// What the host would do with a command, done to the sample.
    pub fn apply(&mut self, command: Command) -> Applied {
        let s = &mut self.now;
        let applied = match command {
            Command::SetCompact(on) => {
                s.settings.compact = on;
                self.base.settings.compact = on;
                Applied::Done
            }
            Command::SetWindowHeight(h) => {
                for settings in [&mut s.settings, &mut self.base.settings] {
                    settings.window_height = h.name().into();
                    settings.window_height_px = h.pixels();
                }
                Applied::Done
            }
            Command::SetNotifications(on) => {
                s.settings.notifications = on;
                Applied::Done
            }
            Command::SetLaunchAtSignIn(on) => {
                s.settings.launch_at_sign_in = on;
                Applied::Windows(if on {
                    "makes Traybay start when you sign in".into()
                } else {
                    "stops Traybay starting when you sign in".into()
                })
            }
            Command::SetUpdateMode(mode) => {
                s.settings.update_mode = mode.name().into();
                // Only Install automatically keeps an update ready; the app
                // removes the one it kept otherwise (as the host does).
                if s.settings.update_mode != "auto" {
                    s.update.staged = None;
                }
                Applied::Done
            }
            Command::SetUpdateNotifications(on) => {
                s.settings.update_notifications = on;
                Applied::Done
            }
            Command::SetUpdateChannel(c) => {
                let name = match c {
                    Channel::Stable => "stable",
                    Channel::Beta => "beta",
                };
                s.settings.update_channel = name.into();
                s.update.channel = name.into();
                Applied::Done
            }
            Command::SetPinned { app, pinned } => with_app(s, &app, |a| a.pinned = pinned),
            Command::SetEnabled { app, enabled } => with_app(s, &app, |a| a.enabled = enabled),
            Command::SetAutoStart { app, on } => with_app(s, &app, |a| a.auto_start = on),
            Command::SetOwnIcon { app, on } => with_app(s, &app, |a| a.hosted = !on),
            Command::SetMemoryWarning { app, mb } => with_app(s, &app, |a| {
                a.memory_warning_mb = mb.map(|v| v as u32);
            }),
            Command::Action {
                app,
                action,
                component,
            } => self.action(&app, &action, component.as_deref()),
            Command::ReloadSettings => {
                Applied::Windows("reads Traybay's settings file again".into())
            }
            Command::CheckUpdates => Applied::Windows("looks for a newer Traybay now".into()),
            Command::UpdateInstall(_)
            | Command::UpdateStaged(_)
            | Command::UpdateAutoFailed(_)
            | Command::WindowOpen(_)
            | Command::Shutdown
            | Command::FailForTest => Applied::Nothing,
        };
        self.recount();
        applied
    }

    /// Start, Stop and Restart as the host words them: "Starting" for a
    /// moment, "Stopping" or "Restarting" while the app closes. An app's own
    /// actions need the app.
    fn action(&mut self, id: &str, action: &str, component: Option<&str>) -> Applied {
        let Some(app) = self.now.apps.iter_mut().find(|a| a.id == id) else {
            return Applied::Nothing;
        };
        let Some((kind, label)) = app
            .actions
            .iter()
            .find(|a| a.id == action)
            .map(|a| (a.kind, a.label.clone()))
        else {
            return Applied::Nothing;
        };
        match kind {
            ActionKindView::Start => {
                starting(app);
                Applied::Later(vec![(1600, id.into())])
            }
            ActionKindView::Stop => {
                busy(app, "Stopping");
                Applied::Later(vec![(1200, id.into())])
            }
            ActionKindView::Restart => {
                busy(app, "Restarting");
                Applied::Later(vec![(1000, id.into()), (2400, id.into())])
            }
            ActionKindView::App => {
                // As the button words it (`view::format`): "Start Kokoro".
                let label = match component.and_then(|c| app.components.iter().find(|x| x.id == c))
                {
                    Some(c) => label.replacen("{component}", &c.name, 1),
                    None => label,
                };
                Applied::Windows(format!("asks {} to run \"{label}\"", app.name))
            }
        }
    }

    /// The next step of an app's start, stop or restart.
    pub fn step(&mut self, id: &str) {
        let base = self.base.apps.iter().find(|a| a.id == id).cloned();
        let Some(app) = self.now.apps.iter_mut().find(|a| a.id == id) else {
            return;
        };
        match (app.pending.as_deref(), app.state.as_str()) {
            (Some("Restarting"), _) => starting(app),
            (Some(_), _) => stopped(app),
            (None, "starting") => ready(app, base.as_ref()),
            _ => {}
        }
        self.recount();
    }

    /// The summary again, from the apps, with traybay-core's own rules: the
    /// main view (pins), the counts, the level and the headline, the total.
    fn recount(&mut self) {
        let s = &mut self.now;
        for app in &mut s.apps {
            app.in_main_view = pins::in_main_view(app, false);
        }
        let hub: Vec<&AppView> = s.apps.iter().filter(|a| pins::in_hub(a)).collect();
        let counts = pins::counts(&hub);
        let problem = s
            .problems
            .first()
            .map(|p| format!("{}: {}", p.file, p.message));
        let (level, reason) = pins::level(&hub, problem);
        // As the rows show it: what Traybay measures and what an app in WSL
        // reports, so a stopped app's share leaves the total.
        let apps_mb: f64 = hub
            .iter()
            .filter(|a| a.running)
            .map(|a| pins::row_mb(a))
            .sum();
        s.running = hub.iter().filter(|a| a.running).count() as u32;
        s.total = hub.len() as u32;
        s.pinned_running = counts.pinned_running;
        s.pinned_total = counts.pinned_total;
        s.pinned_text = counts.pinned_text;
        s.more = counts.more;
        // While every app is as the fixture has it, the fixture's own words
        // stay (its golden pictures show them); after a change, the host's.
        let unchanged = s.apps.len() == self.base.apps.len()
            && s.apps.iter().zip(&self.base.apps).all(|(a, b)| {
                (&a.id, a.level, &a.summary, a.enabled, a.hosted)
                    == (&b.id, b.level, &b.summary, b.enabled, b.hosted)
            });
        if unchanged {
            s.level = self.base.level;
            s.headline = self.base.headline.clone();
            s.reason = self.base.reason.clone();
        } else {
            s.level = level;
            s.headline = pins::headline(level).into();
            s.reason = reason;
        }
        let total = round1(self.own_mb + apps_mb);
        s.memory.n8_mb = total;
        s.memory.text = format!("{} in all", mb_text(total));
    }
}

fn with_app(s: &mut HostSnapshot, id: &str, f: impl FnOnce(&mut AppView)) -> Applied {
    if let Some(app) = s.apps.iter_mut().find(|a| a.id == id) {
        f(app);
    }
    Applied::Done
}

/// Which of Start, Stop and Restart can be pressed.
fn actions_for(app: &mut AppView, running: bool) {
    let busy = app.pending.is_some();
    for a in &mut app.actions {
        a.enabled = match a.kind {
            ActionKindView::Start => !running && !busy,
            ActionKindView::Stop | ActionKindView::Restart => running && !busy,
            ActionKindView::App => a.enabled,
        };
    }
}

/// Running, the status not in yet: what the host shows for a fresh start.
fn starting(app: &mut AppView) {
    app.running = true;
    app.should_run = true;
    app.pending = None;
    app.state = "starting".into();
    app.words = "Starting".into();
    app.summary = "Starting".into();
    app.level = LevelName::Attention;
    app.alert = None;
    app.memory_mb = Some(18.0);
    app.cpu_percent = Some(4.2);
    actions_for(app, true);
}

/// Closing: "Stopping" or "Restarting".
fn busy(app: &mut AppView, words: &str) {
    app.pending = Some(words.into());
    app.state = "busy".into();
    app.words = words.into();
    app.summary = words.into();
    app.level = LevelName::Attention;
    actions_for(app, app.running);
}

fn stopped(app: &mut AppView) {
    app.running = false;
    app.should_run = false;
    app.pending = None;
    app.state = "stopped".into();
    app.words = "Stopped".into();
    app.summary = "Stopped".into();
    app.level = LevelName::Off;
    app.alert = None;
    app.memory_mb = Some(0.0);
    app.cpu_percent = Some(0.0);
    app.namespaced_mb = None;
    app.processes.clear();
    actions_for(app, false);
}

/// Running as the fixture has it, or plainly ready for an app the fixture
/// had stopped or failed.
fn ready(app: &mut AppView, base: Option<&AppView>) {
    match base.filter(|b| b.running) {
        Some(b) => {
            app.state = b.state.clone();
            app.words = b.words.clone();
            app.summary = b.summary.clone();
            app.level = b.level;
            app.alert = b.alert.clone();
            app.memory_mb = b.memory_mb;
            app.cpu_percent = b.cpu_percent;
            app.namespaced_mb = b.namespaced_mb;
            app.processes = b.processes.clone();
        }
        None => {
            app.state = "ready".into();
            app.words = "Ready".into();
            app.summary = "Ready".into();
            app.level = LevelName::Ok;
            app.memory_mb = Some(46.0);
            app.cpu_percent = Some(0.3);
        }
    }
    app.last_outcome = None;
    actions_for(app, true);
}

/// A day or a week of one app's memory and processor, made up around the
/// app's figures now, the same every visit: busier in working hours, quieter
/// at night and at the weekend, with noise, a few spikes, and a gap where the
/// app was not running (as the real history has zeros where nothing ran).
pub fn history(snapshot: &HostSnapshot, id: &str, hours: u32, points: usize) -> HistoryView {
    let app = snapshot.apps.iter().find(|a| a.id == id);
    // Traybay itself: its own few MB.
    let (mem, cpu, running) = match app {
        Some(a) => {
            // An app in WSL reports its memory from inside (`namespacedMb`).
            let mem = match a.memory_mb {
                Some(m) if m > 0.0 => m,
                _ => a.namespaced_mb.unwrap_or(0.0),
            };
            (mem, a.cpu_percent.unwrap_or(0.0), a.running)
        }
        None => (snapshot.tray.ram_mb.unwrap_or(5.0).max(4.0), 0.1, true),
    };
    let mem = if mem > 0.0 { mem } else { 120.0 };
    let points = points.max(1);
    let step_hours = f64::from(hours) / points as f64;
    let mut rng = Noise::new(id);
    // Where the period ends: now, in local hours since Monday 00:00.
    let now = chrono::Local::now();
    use chrono::{Datelike, Timelike};
    let end_hour = f64::from(now.weekday().num_days_from_monday()) * 24.0
        + f64::from(now.hour())
        + f64::from(now.minute()) / 60.0;
    // A stopped app ran until a while ago; some apps were stopped for a
    // while (by their id, so always the same ones).
    let stopped_since = if running { None } else { Some(points * 2 / 5) };
    let pause = id.len().is_multiple_of(3).then(|| {
        let at = points / 3 + (id.len() * 7) % (points / 4).max(1);
        at..(at + (points / 24).max(2))
    });
    let mut memory_mb = Vec::with_capacity(points);
    let mut cpu_percent = Vec::with_capacity(points);
    let mut drift = 0.0;
    for i in 0..points {
        let hour = (end_hour - (points - 1 - i) as f64 * step_hours).rem_euclid(168.0);
        let weekday = (hour / 24.0).floor() as u32;
        let clock = hour % 24.0;
        let weekend = weekday >= 5;
        // Working hours, 9 to 18, a softer evening, a quiet night.
        let active = if (9.0..18.0).contains(&clock) {
            1.0
        } else if (18.0..23.0).contains(&clock) || (7.0..9.0).contains(&clock) {
            0.55
        } else {
            0.15
        } * if weekend { 0.45 } else { 1.0 };
        drift = (drift + rng.next() * 0.04).clamp(-0.08, 0.08);
        let off =
            stopped_since.is_some_and(|s| i >= s) || pause.as_ref().is_some_and(|p| p.contains(&i));
        if off {
            memory_mb.push(0.0);
            cpu_percent.push(0.0);
            continue;
        }
        let spike = if rng.next() > 0.93 {
            1.0 + rng.next().abs() * 0.5
        } else {
            1.0
        };
        let m = mem * (0.78 + 0.2 * active + drift + rng.next() * 0.03) * spike.sqrt();
        memory_mb.push(round1(m.max(1.0)));
        let c = (cpu.max(0.2) * (0.3 + 1.6 * active) * (1.0 + 0.35 * rng.next())
            + rng.next().abs() * 0.6)
            * spike;
        cpu_percent.push(round1(c.min(100.0)));
    }
    HistoryView {
        interval_seconds: (step_hours * 3600.0).round() as u32,
        memory_mb,
        cpu_percent,
    }
}

/// A small deterministic noise source (xorshift), seeded by the app's id,
/// so a history is the same on every visit: values in -1 to 1.
struct Noise(u64);

impl Noise {
    fn new(seed: &str) -> Noise {
        Noise(traybay_core::util::fnv1a(seed.as_bytes()) | 1)
    }

    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}
