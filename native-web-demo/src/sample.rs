//! The sample host: the native app's own fixtures (`native/fixtures/*.json`,
//! the snapshots its golden pictures are drawn from) played back with a
//! little deterministic drift in memory and processor figures, and the
//! window's commands applied to the copy, so switches stay switched and Stop
//! stops. No app is started, stopped or read: nothing here leaves the page.

use traybay_core::host::Command;
use traybay_core::model::{ActionKindView, AppView, HostSnapshot, LevelName};
use traybay_core::settings::Channel;

/// The fixtures, by name, as the native app's tests know them.
const FIXTURES: &[(&str, &str)] = &[
    ("busy", include_str!("../../native/fixtures/busy.json")),
    (
        "healthy",
        include_str!("../../native/fixtures/healthy.json"),
    ),
    (
        "trouble",
        include_str!("../../native/fixtures/trouble.json"),
    ),
    ("pinned", include_str!("../../native/fixtures/pinned.json")),
    ("empty", include_str!("../../native/fixtures/empty.json")),
    (
        "compactTall",
        include_str!("../../native/fixtures/compactTall.json"),
    ),
    (
        "updating",
        include_str!("../../native/fixtures/updating.json"),
    ),
    (
        "updateFailed",
        include_str!("../../native/fixtures/updateFailed.json"),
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

/// An example icon's SVG by the file name at the end of `path`.
pub fn icon(path: &std::path::Path) -> Option<&'static [u8]> {
    let name = path.file_name()?.to_str()?;
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

pub fn fixture(name: &str) -> Option<HostSnapshot> {
    let (_, text) = FIXTURES.iter().find(|(n, _)| *n == name)?;
    let mut snapshot: HostSnapshot = serde_json::from_str(text).ok()?;
    // The fixtures carry a test version; the demo shows the release's.
    snapshot.version = env!("TRAYBAY_VERSION").into();
    Some(snapshot)
}

pub struct SampleHost {
    /// The fixture as read: drift moves around these figures, never away.
    base: HostSnapshot,
    pub now: HostSnapshot,
    tick: u64,
}

impl SampleHost {
    pub fn new(name: &str) -> SampleHost {
        let base = fixture(name)
            .or_else(|| fixture("busy"))
            .expect("the busy fixture reads");
        SampleHost {
            now: base.clone(),
            base,
            tick: 0,
        }
    }

    /// One reading: every running app's memory and processor move a little
    /// around the fixture's (a fixed pattern by tick and app, so every visit
    /// plays the same), and its sparkline scrolls through the fixture's own
    /// history. The total moves by the same amounts.
    pub fn tick(&mut self) {
        self.tick += 1;
        let t = self.tick as f64;
        let mut moved = 0.0;
        for (i, app) in self.now.apps.iter_mut().enumerate() {
            let Some(base) = self.base.apps.iter().find(|a| a.id == app.id) else {
                continue;
            };
            if !app.running || !base.running {
                continue;
            }
            let k = i as f64 + 1.0;
            let wave = (t * 0.7 / k).sin() * 0.6 + (t * 0.23 + k).sin() * 0.4;
            if let (Some(m), Some(b)) = (app.memory_mb.as_mut(), base.memory_mb) {
                *m = (b * (1.0 + 0.01 * wave)).round();
                moved += *m - b;
            }
            if let (Some(c), Some(b)) = (app.cpu_percent.as_mut(), base.cpu_percent) {
                *c = ((b * (1.0 + 0.25 * wave)).max(0.0) * 10.0).round() / 10.0;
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
        let total = (self.base.memory.n8_mb + moved).max(0.0);
        self.now.memory.n8_mb = total;
        self.now.memory.text = format!("{} in all", traybay_core::util::mb_text(total));
    }

    /// What the host would do with a command, done to the sample. Returns
    /// false for what the page cannot do (an update, a real folder).
    pub fn apply(&mut self, command: Command) -> bool {
        let s = &mut self.now;
        match command {
            Command::SetCompact(on) => s.settings.compact = on,
            Command::SetWindowHeight(h) => {
                s.settings.window_height = h.name().into();
                s.settings.window_height_px = h.pixels();
            }
            Command::SetNotifications(on) => s.settings.notifications = on,
            Command::SetLaunchAtSignIn(on) => s.settings.launch_at_sign_in = on,
            Command::SetCheckUpdates(on) => s.settings.check_updates = on,
            Command::SetUpdateChannel(c) => {
                let name = match c {
                    Channel::Stable => "stable",
                    Channel::Beta => "beta",
                };
                s.settings.update_channel = name.into();
                s.update.channel = name.into();
            }
            Command::SetPinned { app, pinned } => with_app(s, &app, |a| {
                a.pinned = pinned;
                a.in_main_view = pinned;
            }),
            Command::SetEnabled { app, enabled } => with_app(s, &app, |a| a.enabled = enabled),
            Command::SetAutoStart { app, on } => with_app(s, &app, |a| a.auto_start = on),
            Command::SetOwnIcon { app, on } => with_app(s, &app, |a| a.hosted = !on),
            Command::SetMemoryWarning { app, mb } => with_app(s, &app, |a| {
                a.memory_warning_mb = mb.map(|v| v as u32);
            }),
            Command::Action { app, action, .. } => {
                let base = self.base.apps.iter().find(|a| a.id == app).cloned();
                with_app(s, &app, |a| run_action(a, &action, base.as_ref()));
            }
            _ => return false,
        }
        recount(s);
        true
    }
}

fn with_app(s: &mut HostSnapshot, id: &str, f: impl FnOnce(&mut AppView)) {
    if let Some(app) = s.apps.iter_mut().find(|a| a.id == id) {
        f(app);
    }
}

/// Start, Stop and Restart, at once (the real host takes a moment and shows
/// "Starting"); the app's own actions do nothing.
fn run_action(app: &mut AppView, action: &str, base: Option<&AppView>) {
    let Some(kind) = app.actions.iter().find(|a| a.id == action).map(|a| a.kind) else {
        return;
    };
    let running = match kind {
        ActionKindView::Stop => false,
        ActionKindView::Start | ActionKindView::Restart => true,
        ActionKindView::App => return,
    };
    app.running = running;
    app.should_run = running;
    app.pending = None;
    if running {
        if let Some(b) = base.filter(|b| b.running) {
            app.state = b.state.clone();
            app.words = b.words.clone();
            app.level = b.level;
            app.summary = b.summary.clone();
            app.memory_mb = b.memory_mb;
            app.cpu_percent = b.cpu_percent;
        } else {
            app.state = "ready".into();
            app.words = "Ready".into();
            app.level = LevelName::Ok;
            app.memory_mb = Some(48.0);
            app.cpu_percent = Some(0.0);
        }
    } else {
        app.state = "stopped".into();
        app.words = "Stopped".into();
        app.level = LevelName::Off;
        app.memory_mb = Some(0.0);
        app.cpu_percent = Some(0.0);
        app.processes.clear();
    }
    for a in &mut app.actions {
        a.enabled = match a.kind {
            ActionKindView::Start => !running,
            ActionKindView::Stop | ActionKindView::Restart => running,
            ActionKindView::App => a.enabled,
        };
    }
}

fn recount(s: &mut HostSnapshot) {
    let hosted: Vec<&AppView> = s.apps.iter().filter(|a| a.hosted).collect();
    s.running = hosted.iter().filter(|a| a.running).count() as u32;
    s.total = hosted.len() as u32;
}

/// A day or a week of one app's memory and processor, made up around the
/// app's figures now (the history view's chart), the same every visit.
pub fn history(
    snapshot: &HostSnapshot,
    id: &str,
    hours: u32,
    points: usize,
) -> traybay_core::model::HistoryView {
    let (mem, cpu) = snapshot
        .apps
        .iter()
        .find(|a| a.id == id)
        .map(|a| {
            // An app in WSL reports its memory from inside (`namespacedMb`).
            let mem = match a.memory_mb {
                Some(m) if m > 0.0 => m,
                _ => a.namespaced_mb.unwrap_or(0.0),
            };
            (mem, a.cpu_percent.unwrap_or(0.0))
        })
        .unwrap_or((60.0, 0.4));
    let seed = id.bytes().map(f64::from).sum::<f64>();
    let interval = hours * 3600 / points.max(1) as u32;
    let mut memory_mb = Vec::with_capacity(points);
    let mut cpu_percent = Vec::with_capacity(points);
    for i in 0..points {
        let x = i as f64 / points as f64;
        let day = (x * std::f64::consts::TAU * f64::from(hours) / 24.0 + seed).sin();
        let ripple = (i as f64 * 0.37 + seed).sin() * 0.3;
        let m = if mem <= 0.0 {
            0.0
        } else {
            (mem * (0.85 + 0.12 * day + 0.05 * ripple)).max(1.0)
        };
        memory_mb.push((m * 10.0).round() / 10.0);
        let c = (cpu + 0.6) * (1.0 + 0.8 * day.max(0.0) + ripple.abs());
        cpu_percent.push((c * 10.0).round() / 10.0);
    }
    traybay_core::model::HistoryView {
        interval_seconds: interval,
        memory_mb,
        cpu_percent,
    }
}
