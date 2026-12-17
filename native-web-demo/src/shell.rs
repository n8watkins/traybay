//! What runs the window in a page: the web demo's `view::session::Host`.
//!
//! The Windows shell (`native/src/shell.rs`) runs the window beside the
//! host thread, the tray and the desktop; this one runs it on the sample
//! host (`crate::sample`). What the window asks is carried out by the app's
//! own code (`view::session`); this shell only does what the Windows one
//! does around it, for a page: it sends commands to the sample, sizes the
//! canvas to the view as the Windows shell sizes the window, reads the
//! sample's history and the browser's clipboard. What only Traybay on
//! Windows can do (open a file or folder, install an update, start at sign
//! in, an app's own action) it says in the window's own tooltip, where the
//! click was: "On Windows, this opens Traybay's log."
//!
//! The page reads how the demo is doing from the canvas's `data-` attributes
//! (`data-ready`, `data-scene`, `data-view`, `data-look`, `data-failed`) and
//! two events (`traybay-demo-ready`, `traybay-demo-error`), not from any
//! function (D61).

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::winit::keyboard::{Key, NamedKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use traybay_core::command::Command;
use traybay_core::folders::Folders;
use wasm_bindgen::prelude::*;

use crate::sample::{self, Applied, SAMPLE, SampleHost};
use crate::ui::{FlyoutWindow, Theme, Tip, View};
use crate::view::intent::Range;
use crate::view::session::{self, HistoryDone, Host, Session};
use crate::view::theme::{Choice, NIGHT_SKY};

/// The window's width, as the Windows shell's (`window.rs`).
const WIDTH: f32 = 380.0;
/// A reading every 2 seconds (the real host's pace is close).
const TICK: Duration = Duration::from_secs(2);
/// How long a "On Windows, this ..." tip stays.
const TIP_FOR: Duration = Duration::from_millis(3500);

#[wasm_bindgen(inline_js = r#"
export function copy_text(text) {
  try { navigator.clipboard.writeText(text).catch(() => {}); return true; } catch (e) { return false; }
}
export function prefers(query) {
  try { return matchMedia(query).matches; } catch (e) { return false; }
}
export function mark(name, value) {
  const canvas = document.getElementById("canvas");
  if (canvas) canvas.dataset[name] = value;
}
export function ready() {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  canvas.dataset.ready = "true";
  canvas.dispatchEvent(new CustomEvent("traybay-demo-ready", { bubbles: true }));
}
// winit writes the window's layout limits into the canvas's inline style
// (a `max-width` of 1 px, since the window's size is set from Rust), which
// collapses the canvas on any host page that does not override it. The
// canvas takes no limits: its inline style says so with !important (which
// beats a page's own rules) and ignores later writes of them.
export function free_canvas() {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  const style = canvas.style;
  const free = { "max-width": "none", "max-height": "none", "min-width": "0", "min-height": "0" };
  const set = style.setProperty.bind(style);
  const remove = style.removeProperty.bind(style);
  for (const [name, value] of Object.entries(free)) set(name, value, "important");
  style.setProperty = (name, value, priority) => (name in free ? undefined : set(name, value, priority));
  style.removeProperty = (name) => (name in free ? "" : remove(name));
  true_device_pixels(canvas);
}
// winit sizes the canvas's drawing buffer from the resize observer's
// `devicePixelContentBoxSize`, and the window's scale from
// `devicePixelRatio`. When a browser reports the first in CSS pixels while
// the second is 2.625 (DevTools' device mode, Playwright's
// `deviceScaleFactor`, some embedded views), the buffer stays 380 x 400 and
// the window is drawn 2.6 times too large and cropped. For this canvas only,
// a size that is not its CSS size times the ratio (within a pixel) is
// replaced by that product.
function true_device_pixels(canvas) {
  const proto = globalThis.ResizeObserverEntry && ResizeObserverEntry.prototype;
  const own = proto && Object.getOwnPropertyDescriptor(proto, "devicePixelContentBoxSize");
  if (!own || !own.get) return;
  Object.defineProperty(proto, "devicePixelContentBoxSize", {
    ...own,
    get() {
      const reported = own.get.call(this);
      if (this.target !== canvas) return reported;
      const css = this.contentBoxSize && this.contentBoxSize[0];
      const device = reported && reported[0];
      if (!css || !device) return reported;
      const ratio = devicePixelRatio;
      const want = { inlineSize: css.inlineSize * ratio, blockSize: css.blockSize * ratio };
      const near = (a, b) => Math.abs(a - b) <= 1;
      if (near(device.inlineSize, want.inlineSize) && near(device.blockSize, want.blockSize)) return reported;
      return [{ inlineSize: Math.round(want.inlineSize), blockSize: Math.round(want.blockSize) }];
    },
  });
}
export function failed(message) {
  const canvas = document.getElementById("canvas");
  if (!canvas) return;
  canvas.style.visibility = "hidden";
  canvas.dataset.failed = "true";
  canvas.dispatchEvent(new CustomEvent("traybay-demo-error", { bubbles: true, detail: message }));
}
"#)]
extern "C" {
    fn copy_text(text: &str) -> bool;
    fn prefers(query: &str) -> bool;
    fn mark(name: &str, value: &str);
    fn ready();
    fn free_canvas();
    fn failed(message: &str);
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    /// Where the pointer last was, in the window's logical pixels: where a
    /// tip shows.
    static POINTER: Cell<(f32, f32)> = const { Cell::new((WIDTH / 2.0, 40.0)) };
}

/// Runs `f` on the shell now, if it runs. Called only at the top of an event
/// loop turn (a posted closure, a timer, an export), so never re-entered.
pub fn with(f: impl FnOnce(&mut Shell)) {
    SHELL.with(|cell| {
        if let Ok(mut shell) = cell.try_borrow_mut()
            && let Some(shell) = shell.as_mut()
        {
            f(shell);
        }
    });
}

/// How `view::session` reaches this shell's `Host`.
fn reach(f: &mut dyn FnMut(&mut dyn Host)) {
    with(|s| f(s));
}

/// The look the page asked for.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Light,
    Dark,
    Contrast,
    /// The browser's: light or dark, and High Contrast under forced colors.
    System,
}

impl Look {
    fn name(self) -> &'static str {
        match self {
            Look::Light => "light",
            Look::Dark => "dark",
            Look::Contrast => "contrast",
            Look::System => "system",
        }
    }
}

/// A scene: one view of one sample, as the build page tells its story.
/// They are data (`scenes.json`, which the test and the release's
/// `demo.json` read too), so the ids can change with the window's views
/// while the page keeps calling `set_scene(id)`.
#[derive(Clone)]
struct Scene {
    id: String,
    fixture: String,
    update: bool,
    compact: bool,
    view: View,
    app: String,
}

/// The scenes in `scenes.json`, the first the one `reset` shows.
fn scenes() -> Vec<Scene> {
    let doc: serde_json::Value =
        serde_json::from_str(include_str!("../scenes.json")).expect("scenes.json reads");
    let text = |s: &serde_json::Value, key: &str| s[key].as_str().unwrap_or_default().to_string();
    let flag = |s: &serde_json::Value, key: &str| s[key].as_bool().unwrap_or(false);
    doc["scenes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Scene {
            id: text(s, "id"),
            fixture: text(s, "fixture"),
            update: flag(s, "update"),
            compact: flag(s, "compact"),
            view: match s["view"].as_str() {
                Some("all-apps") => View::AllApps,
                Some("panel") => View::Panel,
                Some("details") => View::Details,
                Some("history") => View::History,
                Some("settings") => View::Settings,
                Some("about") => View::About,
                _ => View::Hub,
            },
            app: text(s, "app"),
        })
        .collect()
}

pub struct Shell {
    session: Session,
    host: SampleHost,
    look: Look,
    /// The browser asks for less motion: no drift, no animations.
    still: bool,
    /// Counts scenes, so a step of an action started in the last one does
    /// nothing in this one.
    scene_count: u64,
    /// From `scenes.json`.
    scenes: Vec<Scene>,
    ticker: slint::Timer,
    tip: slint::Timer,
}

/// Starts the window, on the hub, in the browser's look.
pub fn run() -> Result<(), slint::PlatformError> {
    // A panic aborts: the page hides the canvas and keeps its poster.
    std::panic::set_hook(Box::new(|info| {
        failed(&format!("The Traybay demo stopped: {info}"))
    }));
    let font = crate::test_font::TestFont::new()?;
    // Inter stays registered for as long as the page lives.
    std::mem::forget(font);
    free_canvas();
    let ui = FlyoutWindow::new()?;
    hear_window(&ui);
    let mut session = Session::new(Folders::under(Path::new("/traybay")), &SAMPLE);
    session.adopt_window(ui);
    let shell = Shell {
        session,
        host: SampleHost::new("busy", false),
        look: Look::System,
        still: false,
        scene_count: 0,
        scenes: scenes(),
        ticker: slint::Timer::default(),
        tip: slint::Timer::default(),
    };
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
    session::install(reach);
    let mut shown = Ok(());
    with(|s| {
        s.apply_look();
        s.reset();
        s.ticker
            .start(slint::TimerMode::Repeated, TICK, || with(Shell::tick));
        if let Some(ui) = &s.session.ui {
            shown = ui.show();
        }
    });
    shown?;
    fit_after_frames();
    slint::run_event_loop()
}

/// After every frame: the canvas has the window's height again (it changes
/// with Compact rows and the Window height setting, which a click in
/// Settings changes). The first frame also tells the page the demo is
/// ready.
fn fit_after_frames() {
    with(|s| {
        let Some(ui) = &s.session.ui else { return };
        let first = Cell::new(true);
        let set = ui.window().set_rendering_notifier(move |state, _| {
            if let slint::RenderingState::AfterRendering = state {
                slint::Timer::single_shot(Duration::ZERO, || with(|s| s.place()));
                if first.replace(false) {
                    ready();
                }
            }
        });
        if let Err(e) = set {
            failed(&format!("The Traybay demo cannot draw: {e}"));
        }
    });
}

/// What the window hears from the browser before Slint does: where the
/// pointer is (for tips), and Escape (Back, as on Windows).
fn hear_window(ui: &FlyoutWindow) {
    ui.window().on_winit_window_event(|window, event| {
        let scale = window.scale_factor();
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                POINTER.set((position.x as f32 / scale, position.y as f32 / scale));
            }
            WindowEvent::Touch(touch) => {
                POINTER.set((
                    touch.location.x as f32 / scale,
                    touch.location.y as f32 / scale,
                ));
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                session::defer(session::escape);
                return EventResult::PreventDefault;
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

impl Shell {
    /// The first scene, its sample new (`crate::reset`).
    pub fn reset(&mut self) {
        if let Some(first) = self.scenes.first().map(|s| s.id.clone()) {
            self.set_scene(&first);
        }
    }

    /// Shows a scene, its sample new (`crate::set_scene`); an unknown id
    /// shows the first.
    pub fn set_scene(&mut self, id: &str) {
        let Some(scene) = self
            .scenes
            .iter()
            .find(|s| s.id == id)
            .or(self.scenes.first())
            .cloned()
        else {
            return;
        };
        self.scene_count += 1;
        self.host = SampleHost::new(&scene.fixture, scene.update);
        if scene.compact {
            self.host.apply(Command::SetCompact(true));
        }
        self.hide_tip();
        self.session.latest = Some(self.host.now.clone());
        self.session.open_at(scene.view, &scene.app);
        self.session.fill();
        if let Some(ui) = &self.session.ui {
            session::arrived(ui);
        }
        mark("scene", &scene.id);
        self.shown();
    }

    /// `light`, `dark`, `contrast` or `system` (`crate::set_look`).
    pub fn set_look(&mut self, look: &str) {
        self.look = match look {
            "light" => Look::Light,
            "dark" => Look::Dark,
            "contrast" => Look::Contrast,
            _ => Look::System,
        };
        self.apply_look();
        self.session.fill();
        self.shown();
    }

    /// The look on the window's `Theme`, as the golden pictures set it
    /// (`view::gallery`): the choice, then Inter and its metrics. Under
    /// `system`, the browser's light or dark and forced colors; and less
    /// motion when the browser asks for it, whatever the look.
    fn apply_look(&mut self) {
        let Some(ui) = &self.session.ui else { return };
        let (dark, contrast) = match self.look {
            Look::Light => (false, false),
            Look::Dark => (true, false),
            Look::Contrast => (true, true),
            Look::System => (
                prefers("(prefers-color-scheme: dark)"),
                prefers("(forced-colors: active)"),
            ),
        };
        let theme = ui.global::<Theme>();
        crate::view::theme::apply(
            &theme,
            &Choice {
                dark: dark || contrast,
                contrast: contrast.then_some(NIGHT_SKY),
                font: "Inter",
            },
        );
        // Inter's ascent and descent (`hhea`): 1984 and 494 of 2048 units.
        theme.set_ascent(1984.0 / 2048.0);
        theme.set_descent(494.0 / 2048.0);
        self.still = prefers("(prefers-reduced-motion: reduce)");
        theme.set_reduce_motion(self.still);
        mark("look", self.look.name());
    }

    /// A reading: the sample drifts (unless the browser asks for less
    /// motion), and a `system` look follows the browser's.
    fn tick(&mut self) {
        self.apply_look();
        if !self.still {
            self.host.tick();
        }
        self.refresh();
    }

    /// The sample changed: the window shows it.
    fn refresh(&mut self) {
        self.session.latest = Some(self.host.now.clone());
        self.session.fill();
        self.shown();
    }

    /// After a fill: the canvas has the window's height on the next turn,
    /// as the Windows shell fits its window.
    fn shown(&mut self) {
        // The update banner's words, for the test: the canvas has no text a
        // page can read.
        let line = crate::view::format::update_line(&self.host.now.update);
        mark(
            "update",
            &line
                .map(|l| match l.detail {
                    Some(d) => format!("{}. {d}", l.text),
                    None => l.text,
                })
                .unwrap_or_default(),
        );
        mark(
            "view",
            &format!("{:?}", self.session.router.view()).to_lowercase(),
        );
        slint::Timer::single_shot(Duration::ZERO, || with(|s| s.place()));
    }

    /// The canvas as the window: 380 wide, and one height whatever shows
    /// (Settings, Window height; 85% of it with Compact rows). A new height
    /// lands at once: the Windows shell's window glides there, but a canvas
    /// cannot. Slint resets the canvas's drawing on every resize and draws
    /// again only on the next frame, so a step each frame would leave the
    /// window blank for the whole glide (D63).
    fn place(&mut self) {
        let now = crate::view::Instant::now();
        let Some(height) = self.session.window_height(now, false) else {
            return;
        };
        let Some(ui) = &self.session.ui else { return };
        let size = slint::LogicalSize::new(WIDTH, height.round());
        let window = ui.window();
        if window.size().to_logical(window.scale_factor()) != size {
            window.set_size(size);
        }
    }

    /// The next step of an app's Start, Stop or Restart, after `ms`.
    fn later(&mut self, steps: Vec<(u32, String)>) {
        let scene = self.scene_count;
        for (ms, app) in steps {
            slint::Timer::single_shot(Duration::from_millis(ms.into()), move || {
                with(|s| {
                    if s.scene_count == scene {
                        s.host.step(&app);
                        s.refresh();
                    }
                })
            });
        }
    }

    /// What only Traybay on Windows does, in the window's tooltip where the
    /// click was: "On Windows, this opens Traybay's log."
    fn on_windows(&mut self, what: &str) {
        let Some(ui) = &self.session.ui else { return };
        let (x, y) = POINTER.get();
        let tip = ui.global::<Tip>();
        let text = format!("On Windows, this {what}.");
        mark("tip", &text);
        tip.set_text(text.into());
        tip.set_x(x - 24.0);
        tip.set_y(y + 20.0);
        tip.set_above(y - 8.0);
        tip.set_shown(true);
        self.tip.start(slint::TimerMode::SingleShot, TIP_FOR, || {
            with(Shell::hide_tip)
        });
    }

    fn hide_tip(&mut self) {
        self.tip.stop();
        mark("tip", "");
        if let Some(ui) = &self.session.ui {
            let tip = ui.global::<Tip>();
            if tip.get_text().starts_with("On Windows, this ") {
                tip.set_shown(false);
                tip.set_text("".into());
            }
        }
    }

    /// What opening `target` does on Windows, in words.
    fn opens(&self, target: &str) -> String {
        let folders = &self.session.folders;
        let path = Path::new(target);
        if path.starts_with(&folders.logs) {
            "opens Traybay's log".into()
        } else if path == folders.base() {
            "opens Traybay's folder, where its settings file is".into()
        } else if target.starts_with("http://") || target.starts_with("https://") {
            format!("opens {target} in your browser")
        } else {
            format!("opens {target}")
        }
    }
}

impl Host for Shell {
    fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    fn send(&mut self, command: Command) {
        match self.host.apply(command) {
            Applied::Done => self.refresh(),
            Applied::Later(steps) => {
                self.refresh();
                self.later(steps);
            }
            Applied::Windows(what) => {
                self.refresh();
                self.on_windows(&what);
            }
            Applied::Nothing => {}
        }
    }

    fn open(&mut self, target: &str) {
        let what = self.opens(target);
        self.on_windows(&what);
    }

    fn install_update(&mut self) {
        let update = &self.host.now.update;
        let version = update.available.clone().unwrap_or_default();
        // A kept update is already downloaded: Install now only installs it.
        let what = if update.staged.is_some() {
            format!("installs Traybay {version} now and starts it again")
        } else {
            format!("downloads Traybay {version} and installs it")
        };
        self.on_windows(&what);
    }

    fn read_history(&mut self, ids: Vec<String>, range: Range, done: HistoryDone) {
        let (hours, points) = range.hours_and_points();
        let items = ids
            .into_iter()
            .map(|id| {
                let history = sample::history(&self.host.now, &id, hours, points);
                (id, history)
            })
            .collect();
        done(items);
    }

    fn copy(&mut self, text: &str) -> bool {
        copy_text(text)
    }

    fn navigated(&mut self) {
        self.hide_tip();
        self.shown();
    }

    fn hide(&mut self) {
        self.on_windows("hides the window until you click Traybay in the tray");
    }
}
