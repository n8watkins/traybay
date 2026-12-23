//! The window, in lane N0 a placeholder: created on demand off screen and
//! without activation, placed 2 px from the tray icon by
//! `traybay_core::placement` inside the work area of the icon's monitor,
//! shown with or without activation as today, hidden when it loses a focus
//! it had (D39) or on Escape, and dropped 10 s after it was hidden, then the
//! working set trimmed (D17). The rules are `crate::life`'s; this carries
//! them out. What the window shows and does inside (the router, filling,
//! the armed actions, the views' requests) is `view::session`'s, which the
//! web demo shares.
//!
//! Slint re-activates a window every time it shows it, so after the first
//! show (off screen, never activated) the window is shown and hidden only
//! through Win32 (`traybay_platform::window`); Slint keeps thinking it is
//! visible until it is dropped.
#![forbid(unsafe_code)]

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use slint::ComponentHandle;
use tracing::{info, warn};
use traybay_core::folders::Folders;
use traybay_core::host::Command;
use traybay_core::model::HostSnapshot;
use traybay_core::placement::{self, Rect};

use crate::life::{Life, Step, WhenHidden};
use crate::ui::{FlyoutWindow, Theme, View};
use crate::view::session::{self, Session};

/// How long a hidden window is kept before it is dropped (D17).
pub const KEEP_HIDDEN: Duration = Duration::from_secs(10);
/// The window's width in logical pixels; its height is the Window height
/// setting's (`Session::content_height`).
const WIDTH: f64 = 380.0;
/// After a drop, how long to wait before trimming (what the window left
/// behind is freed by then).
const TRIM_AFTER_DROP: Duration = Duration::from_secs(2);
/// Between two looks for the native window.
const WAIT_TURN: Duration = Duration::from_millis(10);

pub fn when_hidden_from_env() -> WhenHidden {
    WhenHidden::parse(std::env::var("TRAYBAY_WINDOW").ok().as_deref())
}

pub struct Hub {
    life: Life,
    /// The window's content: the window itself while it exists, the router,
    /// the latest snapshot.
    pub session: Session,
    hwnd: Option<isize>,
    /// The tray icon's rectangle, in physical pixels.
    anchor: Option<Rect>,
    wait: slint::Timer,
    retire: slint::Timer,
    trim: slint::Timer,
    /// The next step of a glide to a new height (`place`); runs only while
    /// the height is on its way.
    glide: slint::Timer,
    /// Where the window says it opened or closed (`Command::WindowOpen`).
    host: Option<Sender<Command>>,
    /// The window opened on a view: put the focus at its top once shown.
    pending_focus: bool,
    /// Where the window was last put (`set_rect`'s arguments), so a refresh
    /// that changes nothing moves nothing.
    placed: Option<(i32, i32, i32, i32)>,
    /// When the view last changed, for the log of a foreground nobody asked
    /// for (D39).
    view_changed: Option<Instant>,
    /// Hears which window comes to the front while the window shows (D39).
    foreground: Option<traybay_platform::window::Watch>,
}

impl Hub {
    pub fn new(when_hidden: WhenHidden, folders: Folders) -> Hub {
        Hub {
            life: Life::new(when_hidden),
            session: Session::new(folders, &session::FILES),
            hwnd: None,
            anchor: None,
            wait: slint::Timer::default(),
            retire: slint::Timer::default(),
            trim: slint::Timer::default(),
            glide: slint::Timer::default(),
            host: None,
            pending_focus: false,
            placed: None,
            view_changed: None,
            foreground: None,
        }
    }

    pub fn set_host(&mut self, host: Sender<Command>) {
        self.host = Some(host);
    }

    /// The native window's handle, while it exists.
    pub fn native(&self) -> Option<isize> {
        self.hwnd
    }

    /// The session moved to another view and filled it (`session::Host`'s
    /// `navigated`): fit the window to it. Nothing here activates the window
    /// (D39).
    pub fn navigated(&mut self) {
        self.view_changed = Some(Instant::now());
        let steps = self.life.navigated();
        self.run(steps, None);
    }

    /// Testing on a PC someone uses: shown without taking the focus.
    fn activate() -> bool {
        std::env::var_os("TRAYBAY_NO_ACTIVATE").is_none()
    }

    /// A left click on the tray icon: open on the hub, or close when open.
    pub fn toggle(&mut self, anchor: Option<Rect>, snapshot: Option<&HostSnapshot>) {
        if anchor.is_some() {
            self.anchor = anchor;
        }
        let steps = self.life.toggle(Instant::now(), Self::activate());
        if steps.contains(&Step::Fill) {
            // Opening: every open shows the hub, as today (`hub.rs`).
            self.opening(View::Hub, "");
        }
        self.run(steps, snapshot);
        self.reveal();
    }

    /// Opens the window next to the tray icon (`anchor`, or where it was) on
    /// `view`, with nothing to go back to but the hub; shown again while
    /// open, it moves to `view` as today's window does.
    pub fn show_view(
        &mut self,
        view: View,
        id: &str,
        anchor: Option<Rect>,
        snapshot: Option<&HostSnapshot>,
    ) {
        if anchor.is_some() {
            self.anchor = anchor;
        }
        let steps = self.life.show(Self::activate());
        self.opening(view, id);
        self.run(steps, snapshot);
        self.reveal();
    }

    /// The window opens (or is shown again) on `view`.
    fn opening(&mut self, view: View, id: &str) {
        self.session.open_at(view, id);
        self.pending_focus = true;
    }

    /// Shows the window once its native window exists (Slint creates it
    /// during its first show; it may take an event loop turn).
    pub fn reveal(&mut self) {
        if self.hwnd.is_none()
            && let Some(hwnd) = self.session.ui.as_ref().and_then(native_handle)
        {
            self.adopt(hwnd);
        }
        let steps = self.life.reveal();
        self.run(steps, None);
    }

    /// Hides the window. Nothing stays armed: a second click after the
    /// window opens again never runs an action armed before.
    pub fn hide(&mut self, from_blur: bool) {
        let steps = self.life.hide(Instant::now(), from_blur);
        self.run(steps, None);
        self.session.disarm_all();
    }

    /// The window got the focus; `foreground` says whether it was then the
    /// foreground window (`None` where the OS cannot say).
    pub fn focused(&mut self, foreground: Option<bool>) {
        let front = foreground.unwrap_or(true);
        if front && self.life.visible() && !self.life.had_focus() {
            // A click into a window shown without the focus, or something
            // that activated it unasked (D39): say which view change it
            // followed, so a desktop test can tell.
            let since = self
                .view_changed
                .map(|t| format!("{} ms after the last view change", t.elapsed().as_millis()))
                .unwrap_or_else(|| "with no view change since it opened".into());
            info!("The window came to the front after it was shown, {since}");
        }
        self.life.focused(front);
    }

    /// `window` came to the front at `at` (D39): this window has the focus
    /// then, and another one hides a window Windows refused the foreground.
    pub fn foreground_moved(&mut self, window: isize, at: Instant) {
        if self.hwnd == Some(window) {
            self.focused(Some(true));
            return;
        }
        let steps = self.life.foreground_moved(false, at, Instant::now());
        if !steps.is_empty() {
            info!("Another window came to the front of a window that never had the focus: hidden");
        }
        self.run(steps, None);
    }

    /// The window lost the focus: a shown window that had it hides (D25,
    /// D39).
    pub fn blurred(&mut self) {
        let steps = self.life.blurred(Instant::now());
        self.run(steps, None);
    }

    fn retire(&mut self, generation: u64) {
        let steps = self.life.retire(generation);
        self.run(steps, None);
    }

    /// The snapshot changed while the window is open.
    pub fn refresh(&mut self, snapshot: &HostSnapshot) {
        self.session.latest = Some(snapshot.clone());
        if self.session.ui.is_some() && self.life.visible() {
            self.session.fill();
            self.place(Place::Fit);
        }
    }

    /// The next step of the window's glide to a new height, while it shows.
    fn glide_step(&mut self) {
        if self.life.visible() {
            self.place(Place::Fit);
        }
    }

    /// The display scale changed under a shown window.
    pub fn rescaled(&mut self) {
        if self.life.visible() {
            self.place(Place::Again);
        }
    }

    /// Drops the window now (the shell is exiting).
    pub fn close(&mut self) {
        let steps = self.life.close();
        self.run(steps, None);
    }

    /// Carries out the life's steps, in order.
    fn run(&mut self, steps: Vec<Step>, snapshot: Option<&HostSnapshot>) {
        for step in steps {
            match step {
                Step::StopTimers => {
                    self.wait.stop();
                    self.retire.stop();
                    self.trim.stop();
                    self.glide.stop();
                }
                Step::Create => match create() {
                    Ok(ui) => {
                        self.session.adopt_window(ui);
                        self.hwnd = None;
                    }
                    Err(e) => {
                        warn!("The window could not be created: {e}");
                        self.life.create_failed();
                        return;
                    }
                },
                Step::Fill => {
                    if let Some(snapshot) = snapshot {
                        self.session.latest = Some(snapshot.clone());
                    }
                    self.session.fill();
                }
                Step::WaitForNative => {
                    self.wait
                        .start(slint::TimerMode::SingleShot, WAIT_TURN, || {
                            crate::shell::with(|s| s.hub.reveal())
                        });
                }
                Step::Reveal { activate } => self.reveal_native(activate),
                Step::Hide => {
                    self.glide.stop();
                    if let Some(hwnd) = self.hwnd {
                        traybay_platform::window::hide(hwnd);
                    }
                }
                Step::Fit => self.place(Place::Fit),
                Step::Open(open) => {
                    // Which window is in front matters only while it shows.
                    self.foreground = if open {
                        traybay_platform::window::watch_foreground(|window, at| {
                            crate::shell::defer(move |s| s.hub.foreground_moved(window, at));
                        })
                    } else {
                        None
                    };
                    if let Some(host) = &self.host {
                        let _ = host.send(Command::WindowOpen(open));
                    }
                }
                Step::StartRetire { generation } => {
                    self.retire
                        .start(slint::TimerMode::SingleShot, KEEP_HIDDEN, move || {
                            crate::shell::with(|s| s.hub.retire(generation))
                        });
                }
                Step::Drop => {
                    if let Some(ui) = self.session.ui.take() {
                        let _ = ui.hide();
                        drop(ui);
                        if self.hwnd.is_some() {
                            info!("The window was dropped to free its memory");
                        } else {
                            warn!("The window had no native window after 2 s; dropped");
                        }
                    }
                    self.hwnd = None;
                    self.placed = None;
                }
                Step::StartTrim => {
                    self.trim
                        .start(slint::TimerMode::SingleShot, TRIM_AFTER_DROP, || {
                            traybay_platform::memory::trim_own_working_set();
                        });
                }
                Step::TrimNow => {
                    info!("The window was hidden for {KEEP_HIDDEN:?}: kept, memory trimmed");
                    traybay_platform::memory::trim_own_working_set();
                }
            }
        }
    }

    fn reveal_native(&mut self, activate: bool) {
        let Some(hwnd) = self.hwnd else { return };
        // The theme and High Contrast as they are now, and Compact and the
        // height limit as the latest snapshot says, on every reveal.
        if let Some(ui) = &self.session.ui {
            let theme = ui.global::<Theme>();
            crate::view::theme::apply(&theme, &crate::view::theme::for_window(ui.window()));
            // No transitions where the user asked Windows for none (and in
            // the tests, which look at what shows when one is over).
            theme.set_reduce_motion(cfg!(test) || traybay_platform::contrast::reduce_motion());
            if let Some(snapshot) = &self.session.latest {
                crate::view::theme::apply_settings(&theme, &snapshot.settings);
            }
        }
        self.place(Place::Reveal);
        if activate {
            // In front, it has the focus a click elsewhere takes away; when
            // Windows refused the foreground it has not (D39).
            if traybay_platform::window::show_active(hwnd) {
                self.life.focused(true);
            } else {
                info!(
                    "Windows kept the foreground elsewhere: the window hides when another window comes to the front"
                );
                self.life.refused(Instant::now());
            }
        } else {
            traybay_platform::window::show_inactive(hwnd);
        }
        if let Some(ui) = &self.session.ui {
            if std::mem::take(&mut self.pending_focus) {
                session::arrived(ui);
            }
            ui.window().request_redraw();
        }
        // Moving between monitors of different scale can resize the window
        // behind our back: place it once more now that it is shown.
        self.place(Place::Again);
    }

    /// The native window exists: hide it at once (Slint showed it off
    /// screen), style it as a flyout and listen to it.
    fn adopt(&mut self, hwnd: isize) {
        traybay_platform::window::hide(hwnd);
        traybay_platform::window::style_flyout(hwnd);
        self.hwnd = Some(hwnd);
        self.life.native_found();
        let Some(ui) = &self.session.ui else { return };
        crate::view::theme::apply(
            &ui.global::<Theme>(),
            &crate::view::theme::for_window(ui.window()),
        );
        listen(ui);
        // D25: the old app's frameless window kept 7 px invisible borders; say what
        // this one keeps, so the placement code path stays honest.
        let insets = traybay_platform::window::frame_insets(hwnd);
        info!("The window's frame insets (left, top, right, bottom): {insets:?}");
    }

    /// Sizes the window to its content and places it next to the icon,
    /// inside the work area of the icon's monitor. A refresh that changes
    /// nothing moves nothing (`Place::Fit`).
    ///
    /// The top and the height change in one `SetWindowPos`, so a window by a
    /// bottom taskbar keeps its bottom on the taskbar as its content grows or
    /// shrinks; whether a frame at the old size shows in between is only
    /// visible on a real desktop (D36).
    fn place(&mut self, how: Place) {
        let log = how == Place::Reveal;
        let now = Instant::now();
        // A new height while the window shows (View or Window height in
        // Settings) is reached by a glide, a step each frame; showing, or
        // placed again, it lands at once.
        let content = self.session.window_height(now, how == Place::Fit);
        let (Some(hwnd), Some(content)) = (self.hwnd, content) else {
            return;
        };
        let test = test_anchor(std::env::var("TRAYBAY_ANCHOR").ok().as_deref());
        let anchor = test.map(|(rect, _)| rect).or(self.anchor);
        let monitor = anchor
            .and_then(|a| {
                traybay_platform::window::monitor_at(a.x + a.width / 2, a.y + a.height / 2)
            })
            .or_else(traybay_platform::window::primary_monitor);
        let Some(monitor) = monitor else {
            return;
        };
        if !monitor.scale_from_monitor {
            warn!(
                "The monitor's own scale is unknown; placing at the system's ({})",
                monitor.scale
            );
        }
        let rect = |(x, y, w, h): (i32, i32, i32, i32)| Rect::new(x, y, w, h);
        let screen = rect(monitor.bounds);
        let work = test
            .and_then(|(_, work)| work)
            .unwrap_or(rect(monitor.work));
        // Without an icon (no tray rectangle yet): the corner of the work
        // area by the taskbar, bottom-right by default.
        let anchor = anchor.unwrap_or(Rect::new(work.right(), work.bottom(), 1, 1));
        let scale = monitor.scale;
        // As tall as the Window height setting says, whatever shows (D63);
        // the view's scroll area takes the rest (`Session::content_height`).
        let content = f64::from(content);
        let width = (WIDTH * scale).round() as i32;
        let wanted = (content * scale).round() as i32;
        let room = placement::place(width, wanted, anchor, screen, work, placement::GAP).max_height;
        let height = wanted.min(room);
        let spot = placement::place(width, height, anchor, screen, work, placement::GAP);
        // What users see is the visible frame; any invisible border the OS
        // keeps around it sits outside the spot (D25).
        let (l, t, r, b) = traybay_platform::window::frame_insets(hwnd).unwrap_or((0, 0, 0, 0));
        let frame = (spot.x - l, spot.y - t, width + l + r, height + t + b);
        if how != Place::Fit || self.placed != Some(frame) {
            // Slint is told the size too. It made the window at the size
            // its content asked for, and applies that size again after a
            // size it was not told of; with one height for every view
            // (D63) no later change of the content would put it right.
            if let Some(ui) = self.session.ui.as_ref() {
                ui.window()
                    .set_size(slint::PhysicalSize::new(width as u32, height as u32));
            }
            traybay_platform::window::set_rect(hwnd, frame.0, frame.1, frame.2, frame.3);
            self.placed = Some(frame);
        }
        if self.session.gliding(now) {
            self.glide
                .start(slint::TimerMode::SingleShot, session::GLIDE_STEP, || {
                    crate::shell::with(|s| s.hub.glide_step())
                });
        } else {
            self.glide.stop();
        }
        if log {
            info!(
                "The window opens at {},{} ({width}x{height}, scale {scale}) by the {:?} taskbar; icon at {},{} ({}x{}), work area {},{} ({}x{})",
                spot.x,
                spot.y,
                spot.edge,
                anchor.x,
                anchor.y,
                anchor.width,
                anchor.height,
                work.x,
                work.y,
                work.width,
                work.height
            );
        }
    }
}

/// Why the window is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// It is about to show: placed, and the spot logged.
    Reveal,
    /// Placed again even where it was (the OS may have resized it).
    Again,
    /// Its content may have changed: moved only if the spot did.
    Fit,
}

fn create() -> Result<FlyoutWindow, slint::PlatformError> {
    let started = Instant::now();
    let ui = FlyoutWindow::new()?;
    // Slint creates the native window here, off screen and not activated
    // (the attributes in `main.rs`); `adopt` hides it right away. The
    // session wires `Nav` and the views (`Session::adopt_window`).
    ui.show()?;
    info!(
        "The window was created in {} ms",
        started.elapsed().as_millis()
    );
    Ok(ui)
}

/// Whether the window is the foreground window now (`None` where the OS
/// cannot say).
fn in_front(window: &slint::Window) -> Option<bool> {
    window_handle(window).and_then(traybay_platform::window::is_foreground)
}

/// Focus, focus loss, Escape, a close request and a scale change. Each is
/// handled on a later turn of the event loop: Win32 sends some of them while
/// the shell is busy showing or hiding the window.
fn listen(ui: &FlyoutWindow) {
    use slint::winit_030::winit::event::{ElementState, TouchPhase, WindowEvent};
    use slint::winit_030::winit::keyboard::{Key, NamedKey};
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    ui.window()
        .on_winit_window_event(|window, event| match event {
            // Whether it is in front is asked now, not on the later turn: the
            // foreground may have moved on by then (D39).
            WindowEvent::Focused(true) => {
                let front = in_front(window);
                crate::shell::defer(move |s| s.hub.focused(front));
                EventResult::Propagate
            }
            // A press inside the window while it is in front: the user is in
            // it, even when the toolkit saw no new focus (it may have had one
            // inside Traybay only since the window opened).
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => {
                if in_front(window) == Some(true) {
                    crate::shell::defer(|s| s.hub.focused(Some(true)));
                }
                EventResult::Propagate
            }
            WindowEvent::Touch(touch) if touch.phase == TouchPhase::Started => {
                if in_front(window) == Some(true) {
                    crate::shell::defer(|s| s.hub.focused(Some(true)));
                }
                EventResult::Propagate
            }
            WindowEvent::Focused(false) => {
                crate::shell::defer(|s| s.hub.blurred());
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                // Back, or in the hub hide the window (today's Escape).
                session::defer(session::escape);
                EventResult::PreventDefault
            }
            WindowEvent::CloseRequested => {
                crate::shell::defer(|s| s.hub.hide(false));
                EventResult::PreventDefault
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                crate::shell::defer(|s| s.hub.rescaled());
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        });
}

/// The native window's handle (an `HWND` on Windows).
fn native_handle(ui: &FlyoutWindow) -> Option<isize> {
    window_handle(ui.window())
}

fn window_handle(window: &slint::Window) -> Option<isize> {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window
        .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        })
        .flatten()
}

/// `TRAYBAY_ANCHOR=x,y,w,h[;x,y,w,h]`: a tray icon rectangle, and optionally
/// a work area, in physical pixels, instead of the real ones. For testing
/// placement on taskbar edges the PC does not have, and for measuring.
pub fn test_anchor(value: Option<&str>) -> Option<(Rect, Option<Rect>)> {
    let rect = |text: &str| -> Option<Rect> {
        let n: Vec<i32> = text
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        (n.len() == 4).then(|| Rect::new(n[0], n[1], n[2], n[3]))
    };
    let mut parts = value?.split(';');
    let anchor = rect(parts.next()?)?;
    Some((anchor, parts.next().and_then(rect)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fixture;
    use crate::ui::{Nav, RowFocus};
    use crate::view::confirm;
    use crate::view::intent::Range;
    use crate::view::router::Router;
    use crate::view::session::{HistoryDone, Host, arrived};

    /// The shell's window on the headless platform, filled by a router.
    fn headless_window() -> (FlyoutWindow, Router, HostSnapshot) {
        crate::view::gallery::headless().unwrap();
        let ui = FlyoutWindow::new().unwrap();
        let snapshot = fixture("busy");
        let mut router = Router::default();
        router.fill(&ui, &snapshot);
        (ui, router, snapshot)
    }

    /// As today's `go` (`main.tsx`): a new view puts the keyboard focus at
    /// its top, where a screen reader hears the view's title, and Tab goes
    /// on from there to the view's controls.
    #[test]
    fn a_new_view_has_the_focus_at_its_top() {
        let (ui, mut router, snapshot) = headless_window();
        ui.show().unwrap();
        assert!(!ui.get_top_focused());
        assert!(router.go(View::Settings, ""));
        router.fill(&ui, &snapshot);
        arrived(&ui);
        assert!(ui.get_top_focused());
        assert_eq!(ui.global::<Nav>().get_title(), "Settings");
        assert_eq!(ui.global::<Nav>().get_view(), View::Settings);
        let tab: slint::SharedString = slint::platform::Key::Tab.into();
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: tab.clone() });
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: tab });
        assert!(!ui.get_top_focused(), "Tab goes on to the first control");
        // A request for a row no row took is dropped with the view.
        ui.global::<RowFocus>().invoke_to_id("voicedock".into(), 0);
        arrived(&ui);
        assert!(!ui.global::<RowFocus>().get_pending());
        ui.hide().unwrap();
    }

    /// The shell as the session sees it, around a hub: the commands it was
    /// sent are kept for the test to read.
    struct Probe {
        hub: Hub,
        sent: Vec<Command>,
    }

    impl Host for Probe {
        fn session(&mut self) -> &mut Session {
            &mut self.hub.session
        }
        fn send(&mut self, command: Command) {
            self.sent.push(command);
        }
        fn open(&mut self, _target: &str) {}
        fn install_update(&mut self) {}
        fn read_history(&mut self, _ids: Vec<String>, _range: Range, done: HistoryDone) {
            done(Vec::new());
        }
        fn copy(&mut self, _text: &str) -> bool {
            false
        }
        fn navigated(&mut self) {
            self.hub.navigated();
        }
        fn hide(&mut self) {
            self.hub.hide(false);
        }
    }

    /// A hub with no window yet, in a shell that keeps what it was sent.
    fn hub_with(snapshot: &HostSnapshot) -> Probe {
        crate::view::gallery::headless().unwrap();
        let mut hub = Hub::new(WhenHidden::Drop, Folders::under(std::path::Path::new("/t")));
        hub.session.latest = Some(snapshot.clone());
        Probe {
            hub,
            sent: Vec::new(),
        }
    }

    /// The owner's PC, 2026-11-29: a window shown without the focus (as a
    /// screen reader meets it) moves to Settings and back; the toolkit then
    /// reports a focus that never reached the front, and a blur. The window
    /// stays shown, and the next blur after the user clicked into it hides
    /// it, as today's flyout does.
    #[test]
    fn a_view_change_in_a_window_without_the_focus_does_not_hide_it() {
        let mut p = hub_with(&fixture("busy"));
        p.hub.life.show(false);
        p.hub.life.native_found();
        p.hub.life.reveal();
        for view in [View::Settings, View::Hub, View::Details] {
            session::go(&mut p, view, "");
            p.hub.focused(Some(false));
            p.hub.blurred();
            assert!(p.hub.life.visible(), "{view:?}");
        }
        session::back(&mut p);
        assert!(p.hub.life.visible());
        p.hub.focused(Some(true));
        p.hub.blurred();
        assert!(!p.hub.life.visible());
    }

    /// Opened from the tray icon while Windows kept the foreground
    /// elsewhere: moving between views keeps it, its own window coming to
    /// the front gives it the focus, and on another open another window
    /// coming to the front hides it.
    #[test]
    fn a_window_refused_the_foreground_hides_when_another_comes_to_the_front() {
        let mut p = hub_with(&fixture("busy"));
        p.hub.hwnd = Some(7);
        p.hub.life.show(true);
        p.hub.life.native_found();
        p.hub.life.reveal();
        let refused = Instant::now();
        p.hub.life.refused(refused);
        session::go(&mut p, View::Settings, "");
        p.hub.blurred();
        assert!(p.hub.life.visible());
        p.hub
            .foreground_moved(7, refused + Duration::from_millis(5));
        assert!(p.hub.life.had_focus());
        p.hub
            .foreground_moved(8, refused + Duration::from_millis(10));
        assert!(p.hub.life.visible(), "it had the focus: its blur hides it");
        p.hub.hide(false);

        p.hub.life.show(true);
        p.hub.life.reveal();
        let refused = Instant::now();
        p.hub.life.refused(refused);
        p.hub
            .foreground_moved(8, refused + Duration::from_millis(5));
        assert!(!p.hub.life.visible());
    }

    /// An app with Stop, which asks to confirm.
    fn confirming_stop(s: &mut HostSnapshot) -> (String, String) {
        let app = s
            .apps
            .iter_mut()
            .find(|a| crate::view::format::row_action(a).is_some())
            .expect("an app with an action");
        app.pending = None;
        let id = app.id.clone();
        let action = crate::view::format::row_action(app).unwrap().id.clone();
        for a in &mut app.actions {
            if a.id == action {
                a.enabled = true;
                a.confirm = true;
            }
        }
        (id, action)
    }

    /// Hiding the window disarms: a second press after it opens again
    /// arms again, it does not run what was armed before.
    #[test]
    fn hiding_clears_armed_actions() {
        let mut s = fixture("busy");
        let (app, action) = confirming_stop(&mut s);
        let mut p = hub_with(&s);
        session::press_action(&mut p, &app, &action, None);
        let key = confirm::key(&app, &action, None);
        assert!(p.hub.session.router.confirms.is_armed(&key, Instant::now()));
        p.hub.hide(false);
        assert!(!p.hub.session.router.confirms.is_armed(&key, Instant::now()));
        session::press_action(&mut p, &app, &action, None);
        assert!(p.sent.is_empty(), "armed again, not run");
    }

    /// A press on an action that is not possible now, or while the app is
    /// busy, sends nothing and arms nothing.
    #[test]
    fn a_disabled_action_or_a_busy_app_runs_nothing() {
        let mut s = fixture("busy");
        let (app, action) = confirming_stop(&mut s);
        let key = confirm::key(&app, &action, None);
        let set = |s: &mut HostSnapshot, enabled: bool, pending: Option<&str>| {
            let a = s.apps.iter_mut().find(|a| a.id == app).unwrap();
            a.pending = pending.map(String::from);
            for x in &mut a.actions {
                x.confirm = false;
                if x.id == action {
                    x.enabled = enabled;
                }
            }
        };
        let mut disabled = s.clone();
        set(&mut disabled, false, None);
        let mut busy = s.clone();
        set(&mut busy, true, Some("Stopping"));
        for snapshot in [disabled, busy] {
            let mut p = hub_with(&snapshot);
            session::press_action(&mut p, &app, &action, None);
            assert!(p.sent.is_empty());
            assert!(!p.hub.session.router.confirms.is_armed(&key, Instant::now()));
        }
        let mut fine = s.clone();
        set(&mut fine, true, None);
        let mut p = hub_with(&fine);
        session::press_action(&mut p, &app, &action, None);
        assert!(matches!(p.sent.first(), Some(Command::Action { .. })));
    }

    /// Compact and the window height come from the snapshot's settings
    /// (D35), and say when they changed.
    #[test]
    fn compact_and_the_height_limit_follow_the_settings() {
        let (ui, _router, snapshot) = headless_window();
        let theme = ui.global::<Theme>();
        let mut settings = snapshot.settings.clone();
        settings.compact = false;
        settings.window_height = "short".into();
        settings.window_height_px = 400;
        crate::view::theme::apply_settings(&theme, &settings);
        assert!(!crate::view::theme::apply_settings(&theme, &settings));
        settings.compact = true;
        settings.window_height = "tall".into();
        settings.window_height_px = 600;
        assert!(crate::view::theme::apply_settings(&theme, &settings));
        assert!(theme.get_compact());
        assert_eq!(theme.get_height_limit(), 600.0);
        // The fixture with Compact on and the tall window.
        let tall = fixture("compactTall");
        assert!(tall.settings.compact);
        crate::view::theme::apply_settings(&theme, &tall.settings);
        assert_eq!(
            theme.get_height_limit(),
            tall.settings.window_height_px as f32
        );
    }

    #[test]
    fn a_test_anchor_names_an_icon_and_maybe_a_work_area() {
        assert_eq!(test_anchor(None), None);
        assert_eq!(
            test_anchor(Some("2400,1400,24,40")),
            Some((Rect::new(2400, 1400, 24, 40), None))
        );
        assert_eq!(
            test_anchor(Some("2400, 1400, 24, 40;0,0,2560,1392")),
            Some((
                Rect::new(2400, 1400, 24, 40),
                Some(Rect::new(0, 0, 2560, 1392))
            ))
        );
        assert_eq!(test_anchor(Some("1,2,3")), None);
        assert_eq!(test_anchor(Some("a,b,c,d")), None);
        assert_eq!(
            test_anchor(Some("1,2,3,4;nonsense")),
            Some((Rect::new(1, 2, 3, 4), None))
        );
    }
}
