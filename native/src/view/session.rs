//! The window's session (kit, owned by the shell): what the window does
//! with whatever runs it, apart from the window's life on the desktop.
//!
//! [`Session`] holds the window's half of the shell: the window while it
//! exists, the router (which view shows, Back, the armed actions), the
//! latest snapshot and Traybay's folders. The functions here carry out what
//! the views and `Nav` ask for: going to a view, Back and Escape, pressing an
//! app's action (and disarming it again), the views' intents
//! (`view::intent`), a history, Copy status.
//!
//! What only the thing that runs the window can do is behind [`Host`]:
//! sending a command to the host, opening a file, folder or link, installing
//! an update, reading a history, the clipboard, fitting the window to a new
//! view and hiding it. The Windows shell (`crate::shell`) implements it with
//! the host thread, the window's life and the desktop; the web demo
//! (`native-web-demo/`) with its sample host. What the window reads besides
//! the snapshot (an app's icon, the recent warnings) is a [`Source`]: the
//! app's files and log ([`FILES`]), or the demo's compiled-in samples.
//!
//! Views reach the session only through [`defer`] (from a Slint callback)
//! and [`with`]; the shell names how to reach its `Host` once, at start
//! ([`install`]).
#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use slint::{ComponentHandle, Image};
use tracing::{info, warn};
use traybay_core::command::Command;
use traybay_core::folders::Folders;
use traybay_core::model::{ActionView, AppView, HistoryView, HostSnapshot, WarningView};

use super::Instant;
use super::confirm::{self, Press};
use super::intent::{self, Effect, HistoryOf, HistoryReply, Intent, Range, Reply};
use super::router::{self, Escape, Models, Router};
use crate::ui::{FlyoutWindow, Nav, RowFocus, Theme, View};

/// What runs the window: the Windows shell, or the web demo's page.
pub trait Host {
    /// The window's session, which this host keeps.
    fn session(&mut self) -> &mut Session;
    /// Sends `command` to the host.
    fn send(&mut self, command: Command);
    /// Opens a file, folder or link that the snapshot or Traybay's folders
    /// named (never one a view passed).
    fn open(&mut self, target: &str);
    /// Installs the available update.
    fn install_update(&mut self);
    /// Reads the histories of `ids` over `range`, off the UI thread if it
    /// likes; `done` hears once, from any thread, with each id's history in
    /// the order asked (none when there is nothing to read).
    fn read_history(&mut self, ids: Vec<String>, range: Range, done: HistoryDone);
    /// Puts `text` on the clipboard; whether it worked.
    fn copy(&mut self, text: &str) -> bool;
    /// Another view shows (it is filled already): fit the window to it.
    fn navigated(&mut self);
    /// Hides the window (Close, or Escape on the hub).
    fn hide(&mut self);
}

/// Where a history read goes: each id's history, in the order asked.
pub type HistoryDone = Box<dyn FnOnce(Vec<(String, HistoryView)>) + Send + 'static>;

/// What the window reads besides the snapshot.
pub trait Source {
    /// An app's icon, by the file its manifest names, or why it is not shown.
    fn icon(&self, path: &Path) -> Result<Image, &'static str>;
    /// The recent warnings and errors, newest first (Recent warnings).
    fn warnings(&self) -> Vec<WarningView>;
}

/// The app's source: icon files from the apps' folders (`icons::read_file`)
/// and the warnings of Traybay's own log (`crate::recent`).
pub struct Files;

pub static FILES: Files = Files;

impl Source for Files {
    fn icon(&self, path: &Path) -> Result<Image, &'static str> {
        super::icons::read_file(path)
    }

    fn warnings(&self) -> Vec<WarningView> {
        intent::warnings()
    }
}

/// How the shell reaches its `Host` on the UI thread: it runs `f` on it, if
/// there is one (`crate::shell::with` in the app).
pub type Reach = fn(&mut dyn FnMut(&mut dyn Host));

static REACH: OnceLock<Reach> = OnceLock::new();

/// Names how to reach the shell's `Host`, once at start.
pub fn install(reach: Reach) {
    if REACH.set(reach).is_err() {
        warn!("The window's host was named twice; the first stays");
    }
}

/// Runs `f` on the host now, if there is one. Called only at the top of an
/// event loop turn (a posted closure or a timer), so it is never re-entered.
pub fn with(f: impl FnOnce(&mut dyn Host)) {
    let Some(reach) = REACH.get() else { return };
    let mut f = Some(f);
    reach(&mut |host| {
        if let Some(f) = f.take() {
            f(host);
        }
    });
}

/// Runs `f` on the host on a later turn of the event loop, from any thread
/// (the views ask while Slint handles a click).
pub fn defer(f: impl FnOnce(&mut dyn Host) + Send + 'static) {
    if slint::invoke_from_event_loop(move || with(f)).is_err() {
        // The event loop is gone: Traybay is exiting.
    }
}

/// The window's half of the shell.
pub struct Session {
    /// The window, while it exists (the app drops a hidden one, D17).
    pub ui: Option<FlyoutWindow>,
    /// Which view shows, the armed actions and the icons.
    pub router: Router,
    /// The snapshot the window shows.
    pub latest: Option<HostSnapshot>,
    /// Traybay's folders: what Log, the folder and the settings file open.
    pub folders: Folders,
    /// Fires when an armed action stops waiting for its second click.
    disarm: slint::Timer,
    /// The window's height on its way to a new one (`window_height`).
    glide: Glide,
}

/// How long the window takes to ease to a new height: View (Normal or
/// Compact) or Window height changed while it shows (D63, round 5).
pub const GLIDE: Duration = Duration::from_millis(240);
/// Between two steps of a glide: a frame at 60 Hz.
pub const GLIDE_STEP: Duration = Duration::from_millis(16);

/// The window's height on its way from one height to another, eased out
/// (fast, then settling), so a change of View or Window height is seen as
/// the window growing or shrinking, not as a jump.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Glide {
    from: f32,
    to: f32,
    /// When the glide began; `None` once it has landed.
    start: Option<Instant>,
}

impl Glide {
    /// The height at `now` for a window that should be `target` tall. A new
    /// target starts a glide from wherever the height is; `ease` false (no
    /// motion, or the window is about to show) lands on it at once.
    pub fn toward(&mut self, target: f32, now: Instant, ease: bool) -> f32 {
        let unset = self.start.is_none() && self.to == 0.0;
        if !ease || unset {
            *self = Glide {
                from: target,
                to: target,
                start: None,
            };
            return target;
        }
        if (target - self.to).abs() >= 0.5 {
            *self = Glide {
                from: self.at(now),
                to: target,
                start: Some(now),
            };
        }
        let at = self.at(now);
        if !self.moving(now) {
            self.start = None;
        }
        at
    }

    /// The height at `now`.
    pub fn at(&self, now: Instant) -> f32 {
        let Some(start) = self.start else {
            return self.to;
        };
        let t = now.saturating_duration_since(start).as_secs_f32() / GLIDE.as_secs_f32();
        if t >= 1.0 {
            return self.to;
        }
        // Cubic ease-out.
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }

    /// Still on its way at `now`: ask again in a frame (`GLIDE_STEP`).
    pub fn moving(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|s| now.saturating_duration_since(s) < GLIDE)
    }
}

impl Session {
    /// A session with no window yet, its icons and warnings from `source`.
    pub fn new(folders: Folders, source: &'static dyn Source) -> Session {
        Session {
            ui: None,
            router: Router::new(source),
            latest: None,
            folders,
            disarm: slint::Timer::default(),
            glide: Glide::default(),
        }
    }

    /// A new window: the router starts it afresh (its icons are read again,
    /// nothing is armed), wires its views and `Nav`, and keeps it.
    pub fn adopt_window(&mut self, ui: FlyoutWindow) {
        self.router.new_window();
        router::wire(&ui);
        wire(&ui);
        self.ui = Some(ui);
    }

    /// Fills the view that shows from the latest snapshot, with Compact and
    /// the height limit as the snapshot's settings say. When the view's app
    /// left the snapshot it falls back to the hub, and the focus moves to
    /// the hub's top.
    pub fn fill(&mut self) {
        let (Some(ui), Some(snapshot)) = (&self.ui, &self.latest) else {
            return;
        };
        super::theme::apply_settings(&ui.global::<Theme>(), &snapshot.settings);
        if self.router.fill(ui, snapshot) {
            arrived(ui);
        }
    }

    /// Runs `f` with the window's models, if the window exists (a reply to
    /// a view's request, `view::intent`).
    pub fn with_models(&self, f: impl FnOnce(&dyn Models)) {
        if let Some(ui) = &self.ui {
            f(ui);
        }
    }

    /// The window opens (or is shown again) on `view`, with nothing to go
    /// back to but the hub and nothing armed.
    pub fn open_at(&mut self, view: View, id: &str) {
        self.disarm.stop();
        self.router.open_at(view, id);
    }

    /// The window hides: nothing stays armed, so a second click after it
    /// opens again never runs an action armed before.
    pub fn disarm_all(&mut self) {
        self.disarm.stop();
        if self.router.confirms.next_expiry().is_some() {
            self.router.confirms.clear();
            self.fill();
        }
    }

    /// The window's height in logical pixels, one for every view (D63): the
    /// Window height setting, 85% of it with Compact rows
    /// (`FlyoutWindow.content-height`). It does not follow the content, so
    /// `Host::navigated` fits the window to the same height whatever view
    /// or card shows, and its edges stay where they are; the view's scroll
    /// area takes what does not fit.
    pub fn content_height(&self) -> Option<f32> {
        let ui = self.ui.as_ref()?;
        let limit = ui.global::<Theme>().get_height_limit();
        Some(ui.get_content_height().clamp(80.0, limit.max(80.0)))
    }

    /// The height to give the window at `now`: `content_height`, reached by
    /// a glide of `GLIDE` when it changed while the window shows (View or
    /// Window height in Settings). `ease` false (the window is about to
    /// show, or a scene of the web demo starts) and `Theme.reduce-motion`
    /// (Windows' animation effects off, the tests) land on it at once. While
    /// `gliding`, the shell asks again every `GLIDE_STEP`.
    pub fn window_height(&mut self, now: Instant, ease: bool) -> Option<f32> {
        let target = self.content_height()?;
        let still = self.ui.as_ref()?.global::<Theme>().get_reduce_motion();
        Some(self.glide.toward(target, now, ease && !still))
    }

    /// The window's height is still on its way (`window_height`).
    pub fn gliding(&self, now: Instant) -> bool {
        self.glide.moving(now)
    }

    /// Fills again when the next armed action stops waiting.
    fn arm_disarm(&mut self, now: Instant) {
        if let Some(at) = self.router.confirms.next_expiry() {
            self.disarm.start(
                slint::TimerMode::SingleShot,
                at.saturating_duration_since(now) + Duration::from_millis(10),
                || {
                    with(|host| {
                        let s = host.session();
                        if s.router.confirms.expire(Instant::now()) {
                            s.fill();
                        }
                        s.arm_disarm(Instant::now());
                    })
                },
            );
        }
    }
}

/// Navigation from the views, on a later turn: they ask while Slint handles
/// a click.
fn wire(ui: &FlyoutWindow) {
    let nav = ui.global::<Nav>();
    nav.on_go(|view, id| defer(move |h| go(h, view, &id)));
    nav.on_back(|| defer(back));
    nav.on_close(|| defer(|h| h.hide()));
}

/// After the router changed the view: fill it, put the focus at its top
/// (inside the window: Slint's focus, never the OS's), stop waiting for a
/// second click, and let the host fit the window to it. Nothing here
/// activates the window (D39).
fn navigated(host: &mut dyn Host) {
    let s = host.session();
    s.disarm.stop();
    s.fill();
    if let Some(ui) = &s.ui {
        arrived(ui);
    }
    host.navigated();
}

/// A view asked for another (`Nav.go`).
pub fn go(host: &mut dyn Host, view: View, id: &str) {
    if host.session().router.go(view, id) {
        navigated(host);
    }
}

/// Back (`Nav.back`).
pub fn back(host: &mut dyn Host) {
    host.session().router.back();
    navigated(host);
}

/// Escape: back (a card or the status layer closes, a page is left), or in
/// the hub hide the window.
pub fn escape(host: &mut dyn Host) {
    match host.session().router.escape() {
        Escape::Hide => host.hide(),
        Escape::Back => navigated(host),
    }
}

/// A click on an action of an app (or of one of its components): it runs,
/// or it is armed for a second click when it asks to confirm. The armed
/// state is the router's, by app, action and component, so it survives a
/// refresh or a reordered list, and is shared by every view until the view
/// changes or the window hides. Views reach it through
/// `view::intent::send(Intent::Action { .. })`.
pub fn press_action(host: &mut dyn Host, app: &str, action: &str, component: Option<&str>) {
    let s = host.session();
    let Some(found_app) = s
        .latest
        .as_ref()
        .and_then(|snap| snap.apps.iter().find(|a| a.id == app))
    else {
        warn!("No app {app}");
        return;
    };
    let Some(found) = found_app.actions.iter().find(|x| x.id == action) else {
        warn!("No action {action} for {app}");
        return;
    };
    // As the button shows it (`view::action::action_ui`): an action that is
    // not possible now, or any action while the app is busy with another,
    // does nothing, even from a stale click or a key.
    if let Err(why) = pressable(found_app, found) {
        info!("{action} of {app} not run: {why}");
        return;
    }
    let confirm = found.confirm;
    let now = Instant::now();
    let key = confirm::key(app, action, component);
    let run = s.router.confirms.press(key, confirm, now) == Press::Run;
    if run {
        host.send(crate::commands::module_action(
            app.into(),
            action.into(),
            component.map(String::from),
        ));
    }
    let s = host.session();
    s.fill();
    s.arm_disarm(now);
}

/// Whether an app's action may run now: it is possible (`enabled`) and the
/// app is not busy with another (`pending`), as its button says.
fn pressable(app: &AppView, action: &ActionView) -> Result<(), &'static str> {
    if app.pending.is_some() {
        Err("the app is busy")
    } else if !action.enabled {
        Err("not possible now")
    } else {
        Ok(())
    }
}

/// What a view asked for (`view::intent::send`).
pub fn intent(host: &mut dyn Host, intent: Intent) {
    let what = format!("{intent:?}");
    let s = host.session();
    match intent::resolve(intent, s.latest.as_ref(), &s.folders) {
        Ok(Effect::Send(command)) => host.send(command),
        Ok(Effect::Open(target)) => host.open(&target),
        Ok(Effect::InstallUpdate) => host.install_update(),
        Ok(Effect::Press {
            app,
            action,
            component,
        }) => press_action(host, &app, &action, component.as_deref()),
        Err(e) => warn!("The window asked for {what}: {e}"),
    }
}

/// Reads a history through the host and hands it to `done` on the UI
/// thread (`view::intent::history`). Whatever happens, `done` hears once
/// while the window exists: with no items when there is nothing to read, so
/// a view never waits forever.
pub fn history(host: &mut dyn Host, of: HistoryOf, range: Range, done: Reply<HistoryReply>) {
    let s = host.session();
    let ids = match &s.latest {
        Some(snapshot) => intent::history_ids(snapshot, &of),
        None => {
            warn!("History asked for before the first snapshot");
            Vec::new()
        }
    };
    if ids.is_empty() {
        warn!("No history for {of:?}");
        let reply = HistoryReply {
            of,
            range,
            items: Vec::new(),
        };
        s.with_models(|ui| done(ui, reply));
        return;
    }
    host.read_history(
        ids,
        range,
        Box::new(move |items| {
            let reply = HistoryReply { of, range, items };
            defer(move |h| h.session().with_models(|ui| done(ui, reply)));
        }),
    );
}

/// Copy status: the latest snapshot's status text on the clipboard.
pub fn copy_status(host: &mut dyn Host, done: Reply<bool>) {
    let s = host.session();
    let text = s
        .latest
        .as_ref()
        .map(|snapshot| crate::report::status_text(snapshot, &s.router.icons.source().warnings()));
    match text {
        Some(text) => copy(host, &text, done),
        None => s.with_models(|ui| done(ui, false)),
    }
}

/// `text` on the clipboard; `done` hears whether it worked.
pub fn copy(host: &mut dyn Host, text: &str, done: Reply<bool>) {
    let copied = host.copy(text);
    host.session().with_models(|ui| done(ui, copied));
}

/// A new view shows: no row waits for the focus any more, and the focus is
/// at the view's top, where a screen reader says the view's title.
pub fn arrived(ui: &FlyoutWindow) {
    ui.global::<RowFocus>().invoke_cancel();
    ui.invoke_focus_top();
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn a_new_height_glides_out_and_lands() {
        let t0 = Instant::now();
        let mut g = Glide::default();
        assert_eq!(g.toward(400.0, t0, true), 400.0, "the first height lands");
        assert!(!g.moving(t0));
        // Compact: 400 to 340, eased out.
        assert_eq!(g.toward(340.0, t0, true), 400.0, "it starts where it was");
        assert!(g.moving(t0));
        let early = g.toward(340.0, t0 + GLIDE / 4, true);
        let half = g.toward(340.0, t0 + GLIDE / 2, true);
        assert!(
            early < 400.0 && half < early && half > 340.0,
            "{early} {half}"
        );
        assert!(
            400.0 - half > 0.75 * 60.0,
            "eased out: most of the way by half time ({half})"
        );
        assert_eq!(g.toward(340.0, t0 + GLIDE, true), 340.0);
        assert!(!g.moving(t0 + GLIDE));
    }

    #[test]
    fn a_change_on_the_way_starts_from_where_it_is() {
        let t0 = Instant::now();
        let mut g = Glide::default();
        g.toward(400.0, t0, false);
        g.toward(600.0, t0, true);
        let mid = g.toward(600.0, t0 + MS(60), true);
        assert_eq!(g.toward(500.0, t0 + MS(60), true), mid, "no jump");
        assert!(g.moving(t0 + MS(60) + GLIDE - MS(1)));
        assert_eq!(g.toward(500.0, t0 + MS(60) + GLIDE, true), 500.0);
    }

    #[test]
    fn without_motion_it_lands_at_once() {
        let t0 = Instant::now();
        let mut g = Glide::default();
        g.toward(400.0, t0, true);
        assert_eq!(g.toward(600.0, t0, false), 600.0);
        assert!(!g.moving(t0));
    }
}
