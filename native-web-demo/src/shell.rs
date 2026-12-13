//! What `native/src/shell.rs` and `window.rs` do around the window, for the
//! browser: the same `with` and `defer` the views call through
//! `view::intent`, a hub that keeps the router and fills the window, and the
//! sample host in place of traybay-core's. Kept to what a page can do: no
//! tray, no placement by the taskbar, no focus rules, no updater, no files.

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use slint::ComponentHandle;
use traybay_core::folders::Folders;
use traybay_core::model::HostSnapshot;
use wasm_bindgen::prelude::*;

use crate::sample::{self, SampleHost};
use crate::ui::{FlyoutWindow, Nav, RowFocus, Theme, View};
use crate::view::Instant;
use crate::view::confirm::{self, Press};
use crate::view::intent::{self, Effect, HistoryOf, HistoryReply, Intent, Range, Reply};
use crate::view::router::{self, Escape, Models, Router};
use crate::view::theme::{Choice, NIGHT_SKY};

/// The window's width, as the native shell's (`window.rs`).
const WIDTH: f32 = 380.0;
/// A reading every 2 seconds (the real host's pace is close).
const TICK: Duration = Duration::from_secs(2);

#[wasm_bindgen(inline_js = "export function copy_text(t) { \
    try { navigator.clipboard.writeText(t); return true; } catch (e) { return false; } }")]
extern "C" {
    fn copy_text(text: &str) -> bool;
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn log(s: &str);
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    pub fn console_error(s: &str);
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Runs `f` on the shell now (the native shell's `with`).
pub fn with(f: impl FnOnce(&mut Shell)) {
    SHELL.with(|cell| match cell.try_borrow_mut() {
        Ok(mut shell) => {
            if let Some(shell) = shell.as_mut() {
                f(shell);
            }
        }
        Err(_) => log("traybay demo: the shell was busy; a request was dropped"),
    });
}

/// Runs `f` on the shell on the event loop's next turn (the native shell's
/// `defer`, which the views' `view::intent` calls).
pub fn defer(f: impl FnOnce(&mut Shell) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

pub struct Shell {
    folders: Folders,
    host: SampleHost,
    pub hub: Hub,
    look: &'static str,
    ticker: slint::Timer,
}

pub fn run() -> Result<(), slint::PlatformError> {
    let font = crate::test_font::TestFont::new()?;
    std::mem::forget(font);
    let ui = FlyoutWindow::new()?;
    let nav = ui.global::<Nav>();
    nav.on_go(|view, id| defer(move |s| s.hub.go(view, &id)));
    nav.on_back(|| defer(|s| s.hub.back()));
    // Close hides the window on Windows; the page has nothing to hide to,
    // so it goes home.
    nav.on_close(|| defer(|s| s.hub.go(View::Hub, "")));
    router::wire(&ui);
    let mut shell = Shell {
        folders: Folders::under(Path::new("/traybay-demo")),
        host: SampleHost::new("busy"),
        hub: Hub {
            ui,
            router: Router::default(),
            latest: None,
            disarm: slint::Timer::default(),
        },
        look: "light",
        ticker: slint::Timer::default(),
    };
    shell.apply_look();
    shell.refresh();
    shell.ticker.start(slint::TimerMode::Repeated, TICK, || {
        with(|s| {
            s.host.tick();
            s.refresh();
        })
    });
    shell.hub.ui.show()?;
    shell.hub.place();
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
    slint::run_event_loop()
}

impl Shell {
    fn refresh(&mut self) {
        let snapshot = self.host.now.clone();
        self.hub.refresh(snapshot);
    }

    pub fn set_fixture(&mut self, name: &str) {
        self.host = SampleHost::new(name);
        self.refresh();
    }

    /// Design exploration: which look the window draws (`Theme.variant`:
    /// 0 today's, 1 Refined, 2 Pulse family, 3 Triage).
    pub fn set_variant(&mut self, variant: i32) {
        self.hub.ui.global::<Theme>().set_variant(variant.clamp(0, 3));
        self.hub.fill();
    }

    /// Compact rows on or off, as the Settings switch sets it.
    pub fn set_compact(&mut self, on: bool) {
        self.host.apply(traybay_core::host::Command::SetCompact(on));
        self.refresh();
    }

    pub fn set_look(&mut self, look: &str) {
        self.look = match look {
            "dark" => "dark",
            "contrast" => "contrast",
            _ => "light",
        };
        self.apply_look();
        self.hub.fill();
    }

    fn apply_look(&self) {
        let theme = self.hub.ui.global::<Theme>();
        // As the golden pictures (`view::gallery::set_look`): the choice,
        // then Inter and its metrics.
        crate::view::theme::apply(
            &theme,
            &Choice {
                dark: self.look != "light",
                contrast: (self.look == "contrast").then_some(NIGHT_SKY),
                font: "Inter",
            },
        );
        theme.set_ascent(1984.0 / 2048.0);
        theme.set_descent(494.0 / 2048.0);
    }

    pub fn go_named(&mut self, view: &str, app: &str) {
        let view = match view {
            "all-apps" => View::AllApps,
            "panel" => View::Panel,
            "details" => View::Details,
            "settings" => View::Settings,
            "about" => View::About,
            "history" => View::History,
            _ => View::Hub,
        };
        self.hub.go(view, app);
    }

    /// What a view asks for (`view::intent::send`), as the native shell
    /// resolves it; what needs Windows is logged and dropped.
    pub fn intent(&mut self, intent: Intent) {
        let what = format!("{intent:?}");
        match intent::resolve(intent, Some(&self.host.now), &self.folders) {
            Ok(Effect::Send(command)) => {
                let shown = format!("{command:?}");
                if self.host.apply(command) {
                    self.refresh();
                } else {
                    log(&format!("traybay demo: not in a browser: {shown}"));
                }
            }
            Ok(Effect::Open(target)) => log(&format!("traybay demo: would open {target}")),
            Ok(Effect::InstallUpdate) => log("traybay demo: no updates in a browser"),
            Ok(Effect::Press {
                app,
                action,
                component,
            }) => {
                if let Some(command) = self.hub.press_action(&app, &action, component.as_deref()) {
                    self.host.apply(command);
                    self.refresh();
                }
            }
            Err(e) => log(&format!("traybay demo: the window asked for {what}: {e}")),
        }
    }

    /// A made-up day or week for each app asked (`view::intent::history`).
    pub fn history(&mut self, of: HistoryOf, range: Range, done: Reply<HistoryReply>) {
        let snapshot = &self.host.now;
        let ids = intent::history_ids(snapshot, &of);
        let (hours, points) = range.hours_and_points();
        let items = ids
            .iter()
            .map(|id| (id.clone(), sample::history(snapshot, id, hours, points)))
            .collect();
        let reply = HistoryReply { of, range, items };
        self.hub.with_models(|ui| done(ui, reply));
    }

    pub fn copy_status(&mut self, done: Reply<bool>) {
        let text = intent::status_text(&self.host.now);
        self.copy(&text, done);
    }

    pub fn copy(&mut self, text: &str, done: Reply<bool>) {
        let copied = copy_text(text);
        self.hub.with_models(|ui| done(ui, copied));
    }
}

/// The window and its router (`native/src/window.rs`'s `Hub`, without the
/// native window's life, placement and focus rules).
pub struct Hub {
    ui: FlyoutWindow,
    router: Router,
    latest: Option<HostSnapshot>,
    disarm: slint::Timer,
}

impl Hub {
    pub fn fill(&mut self) {
        let Some(snapshot) = &self.latest else { return };
        crate::view::theme::apply_settings(&self.ui.global::<Theme>(), &snapshot.settings);
        if self.router.fill(&self.ui, snapshot) {
            arrived(&self.ui);
        }
        // The view's preferred height is known once Slint has laid out what
        // the fill changed: size the window on the next turn.
        slint::Timer::single_shot(Duration::ZERO, || with(|s| s.hub.place()));
        // The variants' hub makes or drops rows and cards as states change
        // (Triage moves an app between groups), which Slint does at its next
        // layout: size once more when that has happened.
        slint::Timer::single_shot(Duration::from_millis(80), || with(|s| s.hub.place()));
    }

    fn refresh(&mut self, snapshot: HostSnapshot) {
        self.latest = Some(snapshot);
        self.fill();
    }

    pub fn with_models(&self, f: impl FnOnce(&dyn Models)) {
        f(&self.ui);
    }

    fn navigated(&mut self) {
        self.disarm.stop();
        self.fill();
        arrived(&self.ui);
    }

    pub fn go(&mut self, view: View, id: &str) {
        if self.router.go(view, id) {
            self.navigated();
        }
    }

    pub fn back(&mut self) {
        self.router.back();
        self.navigated();
    }

    pub fn escape(&mut self) {
        if self.router.escape() == Escape::Back {
            self.navigated();
        }
    }

    /// As the native hub's `press_action`: a confirming action arms first;
    /// the command to send when it runs.
    fn press_action(
        &mut self,
        app: &str,
        action: &str,
        component: Option<&str>,
    ) -> Option<traybay_core::host::Command> {
        let found_app = self.latest.as_ref()?.apps.iter().find(|a| a.id == app)?;
        let found = found_app.actions.iter().find(|x| x.id == action)?;
        if found_app.pending.is_some() || !found.enabled {
            return None;
        }
        let confirm = found.confirm;
        let now = Instant::now();
        let key = confirm::key(app, action, component);
        let run = match self.router.confirms.press(key, confirm, now) {
            Press::Run => Some(crate::commands::module_action(
                app.into(),
                action.into(),
                component.map(String::from),
            )),
            Press::Armed => None,
        };
        self.fill();
        self.arm_disarm(now);
        run
    }

    fn arm_disarm(&mut self, now: Instant) {
        if let Some(at) = self.router.confirms.next_expiry() {
            self.disarm.start(
                slint::TimerMode::SingleShot,
                at.saturating_duration_since(now) + Duration::from_millis(10),
                || {
                    with(|s| {
                        if s.hub.router.confirms.expire(Instant::now()) {
                            s.hub.fill();
                        }
                        s.hub.arm_disarm(Instant::now());
                    })
                },
            );
        }
    }

    /// The window's size, as the native shell sets it: 380 wide, as tall as
    /// the view wants up to the height limit (Settings, Window height).
    pub fn place(&self) {
        let limit = self.ui.global::<Theme>().get_height_limit();
        let height = self.ui.get_content_height().clamp(80.0, limit.max(80.0));
        let size = slint::LogicalSize::new(WIDTH, height);
        if self
            .ui
            .window()
            .size()
            .to_logical(self.ui.window().scale_factor())
            != size
        {
            self.ui.window().set_size(size);
        }
    }

    pub fn content_height(&self) -> f32 {
        let limit = self.ui.global::<Theme>().get_height_limit();
        self.ui.get_content_height().clamp(80.0, limit.max(80.0))
    }

    pub fn view_name(&self) -> String {
        format!("{:?}", self.router.view())
    }
}

fn arrived(ui: &FlyoutWindow) {
    ui.global::<RowFocus>().invoke_cancel();
    ui.invoke_focus_top();
}
