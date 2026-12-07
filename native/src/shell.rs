//! One shell on the UI thread: the host's handle and latest snapshot, the
//! tray icon and the window. Everything that happens elsewhere (host
//! events, the taskbar's colour, tray and menu clicks, requests from a later
//! copy) is posted to the UI thread with `slint::invoke_from_event_loop`
//! and handled here, one at a time.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};
use traybay_core::PRODUCT_NAME;
use traybay_core::folders::Folders;
use traybay_core::host::{Command, Event, HostHandle};
use traybay_core::model::HostSnapshot;
use traybay_core::placement::Rect;
use traybay_platform::single::Request;
use traybay_platform::theme::{self, Taskbar};

use crate::commands::{self, Opened};
use crate::tray::{Clicked, Tray};
use crate::ui::View;
use crate::view::intent::{self, Effect, HistoryOf, HistoryReply, Intent, Range, Reply};
use crate::window::Hub;

/// Start-up touches far more memory than an idle tray keeps (D19).
const TRIM_AFTER_START: Duration = Duration::from_secs(30);

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Runs `f` on the shell, if there is one. Called only at the top of an
/// event loop turn (a posted closure or a timer), so it is never re-entered.
pub fn with(f: impl FnOnce(&mut Shell)) {
    SHELL.with(|cell| match cell.try_borrow_mut() {
        Ok(mut shell) => {
            if let Some(shell) = shell.as_mut() {
                f(shell);
            }
        }
        Err(_) => warn!("The shell was busy; a request was dropped"),
    });
}

/// Runs `f` on the shell on a later turn of the event loop, from any thread.
pub fn defer(f: impl FnOnce(&mut Shell) + Send + 'static) {
    if slint::invoke_from_event_loop(move || with(f)).is_err() {
        // The event loop is gone: Traybay is exiting.
    }
}

/// The end of the Windows session or an installer's close request, from any
/// thread: on the event loop's next turn the host stops and the loop ends,
/// as on Exit, then `main` takes the shell apart and exits. The loop ends
/// even when no shell is installed yet.
pub fn end_session() {
    // An error means the event loop is gone: Traybay is exiting already.
    let _ = slint::invoke_from_event_loop(|| {
        with(|s| s.shutdown());
        let _ = slint::quit_event_loop();
    });
}

pub struct Shell {
    folders: Folders,
    host: Option<HostHandle>,
    latest: Option<Arc<HostSnapshot>>,
    tray: Option<Tray>,
    taskbar: Taskbar,
    pub hub: Hub,
    startup_trim: slint::Timer,
    /// The process's exit code once the event loop ends.
    exit_code: i32,
}

/// Starts the host for `folders`, its events going to the shell: at start,
/// and again in place after an update's setup did not start.
pub fn start_host(
    folders: &Folders,
    migrated: &traybay_core::migrate::Started,
) -> Result<HostHandle, String> {
    let mut options = traybay_core::host::Options::new(folders.clone());
    options.check_updates = true;
    // What the move from the old folders asks of the host: the apps it
    // stopped, started again; and why it has to wait, if it does.
    options.start_first = migrated.start_first.clone();
    options.notices = migrated.notices.clone();
    // Step 4 of the move (the apps' folders) is the host's, with the old
    // host lock the move held; test builds end the process after it as
    // they do after the earlier steps.
    options.move_pending = migrated.move_pending;
    options.old_lock = migrated.old_lock.clone();
    let hook = crate::update::migration_crash_hook();
    options.migration_hook = Some(std::sync::Arc::new(move |step| {
        let _ = hook(step);
    }));
    // The sign-in entry follows the setting, as the Tauri app's does: the
    // same value, `"<this exe>" --autostart`, so the entry 0.6.x wrote for
    // the same install folder is already ours (D47). A home of its own
    // (`TRAYBAY_HOME`, tests) never touches the real entry.
    if !folders.isolated {
        options.autostart_command = std::env::current_exe()
            .ok()
            .map(|exe| traybay_platform::autostart::command_for(&exe, &["--autostart"]));
    }
    traybay_core::host::start(options, |event| defer(move |s| s.on_event(event)))
        .map_err(|e| e.to_string())
}

/// Puts a new shell on this thread.
pub fn install(folders: Folders) {
    let shell = Shell {
        folders,
        host: None,
        latest: None,
        tray: None,
        // Where the platform cannot say, the art for a dark taskbar.
        taskbar: theme::taskbar().unwrap_or_default(),
        hub: Hub::new(crate::window::when_hidden_from_env()),
        startup_trim: slint::Timer::default(),
        exit_code: 0,
    };
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
}

/// Takes the shell off this thread, once the event loop has ended.
pub fn take() -> Option<Shell> {
    SHELL.with(|cell| cell.borrow_mut().take())
}

impl Shell {
    pub fn set_host(&mut self, host: HostHandle) {
        self.hub.set_host(host.sender());
        self.host = Some(host);
        self.startup_trim
            .start(slint::TimerMode::SingleShot, TRIM_AFTER_START, || {
                traybay_platform::memory::trim_own_working_set();
            });
    }

    fn send(&self, command: Command) {
        if let Some(host) = &self.host {
            host.send(command);
        }
    }

    /// The tray icon, its menu and its events, and the taskbar watch.
    pub fn create_tray(&mut self) {
        traybay_platform::window::allow_dark_menus();
        match Tray::create(self.taskbar) {
            Ok(mut tray) => {
                if let Some(snapshot) = &self.latest {
                    tray.update(snapshot);
                }
                self.tray = Some(tray);
            }
            Err(e) => {
                // As the Tauri app, which fails its setup: no hosting without
                // an icon to reach Traybay by (apps keep running).
                tracing::error!("The tray icon could not be created: {e}; {PRODUCT_NAME} exits");
                self.exit_code = 1;
                self.exit();
                return;
            }
        }
        tray_icon::TrayIconEvent::set_event_handler(Some(|event| {
            if let tray_icon::TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let rect = crate::tray::click_rect(rect);
                defer(move |s| s.toggle(Some(rect)));
            }
        }));
        tray_icon::menu::MenuEvent::set_event_handler(Some(Arc::new(
            |event: tray_icon::menu::MenuEvent| {
                let id = event.id.0;
                defer(move |s| s.on_menu(&id));
            },
        )));
        let taskbar = self.taskbar;
        let watch = theme::watch_taskbar(|report| match report {
            Ok(taskbar) => defer(move |s| s.set_taskbar(taskbar)),
            Err(e) => warn!("The tray icon stopped following the taskbar's colour: {e}"),
        });
        // The icon's size follows the display scale: a layout, resolution or
        // scale change makes Explorer ask for another size.
        if !theme::watch_display(|| defer(|s| s.refresh_tray_size())) {
            info!("The tray icon's size is not followed on this platform");
        }
        match watch {
            Ok(true) => info!("The tray icon follows the taskbar's colour ({taskbar:?} now)"),
            Ok(false) => info!("The tray icon uses the art for a {taskbar:?} taskbar"),
            Err(e) => warn!("The tray icon cannot follow the taskbar's colour: {e}"),
        }
    }

    fn refresh_tray_size(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.refresh_size();
        }
    }

    fn set_taskbar(&mut self, taskbar: Taskbar) {
        self.taskbar = taskbar;
        if let Some(tray) = &mut self.tray {
            tray.set_taskbar(taskbar);
        }
    }

    pub fn on_event(&mut self, event: Event) {
        match event {
            Event::Snapshot(snapshot) => {
                if let Some(tray) = &mut self.tray {
                    tray.update(&snapshot);
                }
                self.hub.refresh(&snapshot);
                self.latest = Some(snapshot);
            }
            Event::Notify { title, body } => {
                crate::notify::show(&self.folders, &title, &body);
            }
        }
    }

    /// A request from a later copy of Traybay.
    pub fn on_request(&mut self, request: Request) {
        match request {
            Request::Show => self.show(None),
            Request::Hide => self.hub.hide(false),
            Request::Exit => {
                info!("Asked to exit by another copy of {PRODUCT_NAME}");
                self.exit();
            }
        }
    }

    /// Opens the window by the tray icon, on the hub (every open shows the
    /// hub, as today).
    pub fn show(&mut self, anchor: Option<Rect>) {
        self.show_view(View::Hub, "", anchor);
    }

    /// Opens the window by the tray icon on `view` (`id` names the app of a
    /// panel or of one app's history), with no way back but to the hub: the
    /// tray's status line opens the status details this way.
    pub fn show_view(&mut self, view: View, id: &str, anchor: Option<Rect>) {
        let anchor = anchor.or_else(|| self.tray.as_ref().and_then(Tray::rect));
        self.hub.show_view(view, id, anchor, self.latest.as_deref());
    }

    /// What a view asked for (`view::intent::send`).
    pub fn intent(&mut self, intent: Intent) {
        let what = format!("{intent:?}");
        match intent::resolve(intent, self.latest.as_deref(), &self.folders) {
            Ok(Effect::Send(command)) => self.send(command),
            Ok(Effect::Open(target)) => crate::open::open(&target),
            Ok(Effect::InstallUpdate) => self.install_update(),
            Ok(Effect::Press {
                app,
                action,
                component,
            }) => self.hub.press_action(&app, &action, component.as_deref()),
            Err(e) => warn!("The window asked for {what}: {e}"),
        }
    }

    /// Reads a history on a worker thread and hands it to `done` on the UI
    /// thread (`view::intent::history`).
    /// Whatever happens, `done` hears once while the window exists: with no
    /// items when there is nothing to read, so a view never waits forever.
    pub fn history(&mut self, of: HistoryOf, range: Range, done: Reply<HistoryReply>) {
        let ids = match self.latest.as_deref() {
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
            self.hub.with_models(|ui| done(ui, reply));
            return;
        }
        // The worker takes `done` from here; if no worker starts, it is
        // still here to hear the empty reply.
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
        let worker = slot.clone();
        let dir = self.folders.history.clone();
        let asked = of.clone();
        let spawned = std::thread::Builder::new()
            .name("traybay-history".into())
            .spawn(move || {
                let items = intent::read_history(&dir, &ids, range, chrono::Utc::now());
                let reply = HistoryReply { of, range, items };
                let Some(done) = worker.lock().ok().and_then(|mut d| d.take()) else {
                    return;
                };
                if slint::invoke_from_event_loop(move || {
                    with(|s| s.hub.with_models(|ui| done(ui, reply)));
                })
                .is_err()
                {
                    // The event loop is gone: Traybay is exiting.
                }
            });
        if let Err(e) = spawned {
            warn!("The history could not be read: {e}");
            if let Some(done) = slot.lock().ok().and_then(|mut d| d.take()) {
                let reply = HistoryReply {
                    of: asked,
                    range,
                    items: Vec::new(),
                };
                self.hub.with_models(|ui| done(ui, reply));
            }
        }
    }

    /// Copy status: the latest snapshot's status text on the clipboard.
    pub fn copy_status(&mut self, done: Reply<bool>) {
        let text = self.latest.as_deref().map(intent::status_text);
        match text {
            Some(text) => self.copy(&text, done),
            None => self.hub.with_models(|ui| done(ui, false)),
        }
    }

    /// `text` on the clipboard; `done` hears whether it worked.
    pub fn copy(&mut self, text: &str, done: Reply<bool>) {
        // The window that copies owns the clipboard (null without one).
        let copied = match traybay_platform::clipboard::set_text(self.hub.native(), text) {
            Ok(()) => true,
            Err(e) => {
                warn!("Could not copy: {e}");
                false
            }
        };
        self.hub.with_models(|ui| done(ui, copied));
    }

    fn toggle(&mut self, anchor: Option<Rect>) {
        self.hub.toggle(anchor, self.latest.as_deref());
    }

    fn on_menu(&mut self, id: &str) {
        let snapshot = self.latest.clone();
        match crate::tray::clicked(id) {
            // As today: the window opens on the status details.
            Clicked::Status => self.show_view(View::Details, "", None),
            Clicked::SignIn => {
                if let Some(command) = crate::tray::sign_in_command(snapshot.as_deref()) {
                    self.send(command);
                }
            }
            Clicked::Settings => self.open_host("settings"),
            Clicked::Folder => self.open_host("folder"),
            Clicked::Log => self.open_host("log"),
            Clicked::Update => self.install_update(),
            Clicked::Restart => self.restart(),
            Clicked::Exit => {
                info!("Exit from the tray menu; apps keep running");
                self.exit();
            }
            Clicked::Action { app, action } => {
                self.send(commands::module_action(app, action, None));
            }
            Clicked::Open { app, kind, key } => {
                match commands::open_item(snapshot.as_deref(), &app, &kind, &key) {
                    Ok(Opened::Target(target)) => crate::open::open(&target),
                    Ok(Opened::Command(command)) => self.send(command),
                    Err(e) => warn!("Cannot open {kind} {key} of {app}: {e}"),
                }
            }
            Clicked::Nothing => {}
        }
    }

    /// Install update, from the window or the tray menu: downloads, verifies
    /// and installs the available update (`crate::update`) from the channel's
    /// feeds. A copy in a home of its own without a test feed opens the
    /// release page instead (`update::installs_enabled`).
    pub fn install_update(&mut self) {
        if !crate::update::installs_enabled(&self.folders) {
            info!(
                "A home of its own installs nothing without a test feed (TRAYBAY_UPDATE_FEED); opening the release page"
            );
            match commands::open_update(self.latest.as_deref()) {
                Ok(url) => crate::open::open(&url),
                Err(e) => warn!("Install update: {e}"),
            }
            return;
        }
        let Some(host) = &self.host else {
            warn!("Install update: the host is not running");
            return;
        };
        let channel = match self.latest.as_deref().map(|s| s.update.channel.as_str()) {
            Some("beta") => traybay_core::settings::Channel::Beta,
            _ => traybay_core::settings::Channel::Stable,
        };
        crate::update::install_on_click(
            channel,
            host.sender(),
            // The verified setup is ready: stop the host (its lock and lease
            // are released; apps keep running), then the worker starts it.
            |stopped| {
                defer(move |s| {
                    info!(
                        "Stopping the host for the update (its lock and lease are released; apps keep running)"
                    );
                    s.shutdown();
                    let _ = stopped.send(());
                });
            },
            |started, ticket| defer(move |s| s.after_hand_off(started, ticket)),
        );
    }

    /// The setup started, or did not. Started: this copy exits at once, as
    /// the Tauri plugin does, so the copy the setup starts finds the
    /// single-instance name and the tray free. Not started: the host starts
    /// again in place and shows the failure; if even that fails, Traybay
    /// exits with code 1 so the next start is clean.
    fn after_hand_off(
        &mut self,
        started: Result<(), n8_update::Error>,
        ticket: crate::update::Ticket,
    ) {
        match started {
            Ok(()) => {
                ticket.handed_off();
                info!("{PRODUCT_NAME} exits for the update's setup");
                self.hub.close();
                drop(self.tray.take());
                crate::exit_now(0);
            }
            Err(e) => {
                tracing::error!("The update's setup did not start: {e}");
                match start_host(&self.folders, &Default::default()) {
                    Ok(host) => {
                        info!("The host started again after the failed update");
                        let sender = host.sender();
                        self.set_host(host);
                        ticket.fail(Some(sender), format!("the setup did not start: {e}"));
                    }
                    Err(again) => {
                        tracing::error!(
                            "The host could not start again ({again}); {PRODUCT_NAME} exits"
                        );
                        drop(ticket);
                        self.exit_code = 1;
                        self.exit();
                    }
                }
            }
        }
    }

    fn open_host(&self, target: &str) {
        match commands::open_host(&self.folders, target) {
            Ok(path) => crate::open::open(&path.display().to_string()),
            Err(e) => warn!("Cannot open {target}: {e}"),
        }
    }

    /// Stops the host (apps keep running) and ends the event loop.
    pub fn exit(&mut self) {
        self.shutdown();
        let _ = slint::quit_event_loop();
    }

    /// Stops the host; safe to call twice.
    pub fn shutdown(&mut self) {
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
    }

    /// Starts a new copy that waits for this one, then exits.
    fn restart(&mut self) {
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(e) => {
                warn!("Cannot restart: {e}");
                return;
            }
        };
        info!("Restarting {PRODUCT_NAME}");
        self.shutdown();
        let spawned = std::process::Command::new(exe)
            .args(["--restart-after", &std::process::id().to_string()])
            .spawn();
        match spawned {
            Ok(_) => {
                let _ = slint::quit_event_loop();
            }
            Err(e) => warn!("Cannot restart: {e}"),
        }
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    /// Takes the tray icon out of the notification area and drops the window.
    pub fn close(mut self) {
        self.shutdown();
        self.hub.close();
        drop(self.tray.take());
    }
}
