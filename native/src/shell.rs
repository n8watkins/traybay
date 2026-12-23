//! One shell on the UI thread: the host's handle and latest snapshot, the
//! tray icon and the window. Everything that happens elsewhere (host
//! events, the taskbar's color, tray and menu clicks, requests from a later
//! copy) is posted to the UI thread with `slint::invoke_from_event_loop`
//! and handled here, one at a time.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tracing::{info, warn};
use traybay_core::PRODUCT_NAME;
use traybay_core::folders::Folders;
use traybay_core::host::{Command, Event, HostHandle};
use traybay_core::model::HostSnapshot;
use traybay_core::placement::Rect;
use traybay_platform::single::Request;
use traybay_platform::theme::{self, Taskbar};

use crate::auto_update;
use crate::commands::{self, Opened};
use crate::tray::{Clicked, Tray};
use crate::ui::View;
use crate::view::intent::{self, Range};
use crate::view::session::{self, HistoryDone, Host, Session};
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
    /// Install automatically: the update kept ready for the next start.
    stage: Stage,
}

/// What Install automatically has done this run (D72).
#[derive(Default)]
struct Stage {
    /// A worker is making an update ready.
    busy: bool,
    /// The version kept ready, and the channel it is for.
    ready: Option<(String, String)>,
    /// The last version tried, with the check that named it: a failed try
    /// is tried again after the next check, not on every snapshot.
    tried: Option<(String, Option<String>)>,
}

/// Starts the host for `folders`, its events going to the shell: at start,
/// and again in place after an update's setup did not start.
pub fn start_host(folders: &Folders) -> Result<HostHandle, String> {
    let mut options = traybay_core::host::Options::new(folders.clone());
    options.check_updates = true;
    // The sign-in entry follows the setting, as the old app's did: the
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
        hub: Hub::new(crate::window::when_hidden_from_env(), folders.clone()),
        folders,
        host: None,
        latest: None,
        tray: None,
        // Where the platform cannot say, the art for a dark taskbar.
        taskbar: theme::taskbar().unwrap_or_default(),
        startup_trim: slint::Timer::default(),
        exit_code: 0,
        stage: Stage::default(),
    };
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
    // The window's session reaches this shell as its `Host`.
    session::install(|f| with(|s| f(s)));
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
                // As the old app, which failed its setup: no hosting without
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
            Err(e) => warn!("The tray icon stopped following the taskbar's color: {e}"),
        });
        // The icon's size follows the display scale: a layout, resolution or
        // scale change makes Explorer ask for another size.
        if !theme::watch_display(|| defer(|s| s.refresh_tray_size())) {
            info!("The tray icon's size is not followed on this platform");
        }
        match watch {
            Ok(true) => info!("The tray icon follows the taskbar's color ({taskbar:?} now)"),
            Ok(false) => info!("The tray icon uses the art for a {taskbar:?} taskbar"),
            Err(e) => warn!("The tray icon cannot follow the taskbar's color: {e}"),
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
                self.follow_updates(&snapshot);
                self.latest = Some(snapshot);
            }
            Event::Notify { title, body } => {
                crate::notify::show(&self.folders, &title, &body);
            }
        }
    }

    /// What the start found (`auto_update::at_start`), once the host runs:
    /// an install at start that did not install shows in the window, and
    /// the first start of a new version says so once (when Update
    /// notifications is on).
    pub fn after_start_report(&mut self, report: auto_update::Report, toasts: bool) {
        if let Some(version) = report.auto_failed {
            self.send(Command::UpdateAutoFailed(Some(version)));
        }
        if let Some(version) = report.updated_to
            && toasts
        {
            crate::notify::show(
                &self.folders,
                &format!("{PRODUCT_NAME}: Updated"),
                &format!("{PRODUCT_NAME} updated to {version}."),
            );
        }
    }

    /// Install automatically (D72), on every snapshot: when a check has
    /// found a newer version, a worker downloads and verifies it and keeps
    /// it ready for the next start; it ends when that is done, so nothing
    /// stays running while idle. What was kept ready is dropped when the
    /// choice is no longer Install automatically or the channel changed.
    fn follow_updates(&mut self, s: &HostSnapshot) {
        if !crate::update::installs_enabled(&self.folders) {
            return;
        }
        let dir = auto_update::dir(&self.folders);
        let auto = s.settings.update_mode == "auto";
        if let Some((version, channel)) = &self.stage.ready
            && (!auto || *channel != s.update.channel)
        {
            info!(
                "The update {version} kept ready is dropped (the update choice or channel changed)"
            );
            auto_update::discard(&dir);
            self.stage.ready = None;
            self.send(Command::UpdateStaged(None));
        }
        // A settings file that cannot be read changes nothing (D66), and a
        // click's install runs on its own.
        let installing = matches!(s.update.install.as_str(), "downloading" | "installing");
        if !auto || self.stage.busy || s.settings.error.is_some() || installing {
            return;
        }
        let Some(version) = s.update.available.clone() else {
            return;
        };
        if self
            .stage
            .ready
            .as_ref()
            .is_some_and(|(v, _)| *v == version)
        {
            return;
        }
        let attempt = (version.clone(), s.update.checked_at.clone());
        if self.stage.tried.as_ref() == Some(&attempt) {
            return;
        }
        self.stage.tried = Some(attempt);
        let channel_name = s.update.channel.clone();
        let channel = if channel_name == "beta" {
            traybay_core::settings::Channel::Beta
        } else {
            traybay_core::settings::Channel::Stable
        };
        let skip = auto_update::failed_version(&dir, traybay_core::VERSION);
        let feeds = traybay_core::update::feed_urls(channel);
        self.stage.busy = true;
        let spawned = std::thread::Builder::new()
            .name("traybay-stage".into())
            .spawn(move || {
                let result = auto_update::stage(
                    &dir,
                    &feeds,
                    channel,
                    crate::update::PUBLIC_KEY,
                    &crate::update::limits(),
                    skip.as_deref(),
                );
                defer(move |s| s.on_staged(result, channel_name));
            });
        if let Err(e) = spawned {
            warn!("The update could not be made ready: {e}");
            self.stage.busy = false;
        }
    }

    /// The worker of `follow_updates` is done.
    fn on_staged(&mut self, result: Result<Option<String>, String>, channel: String) {
        self.stage.busy = false;
        let dir = auto_update::dir(&self.folders);
        match result {
            Ok(Some(version)) => {
                let latest = self.latest.clone();
                let still = latest.as_deref().is_some_and(|s| {
                    s.settings.update_mode == "auto" && s.update.channel == channel
                });
                if !still {
                    info!(
                        "The update {version} is not kept: the update choice or channel changed meanwhile"
                    );
                    auto_update::discard(&dir);
                    return;
                }
                self.stage.ready = Some((version.clone(), channel));
                self.send(Command::UpdateStaged(Some(version.clone())));
                let toasts = latest
                    .as_deref()
                    .is_some_and(|s| s.settings.update_notifications);
                if toasts && auto_update::first_notice(&dir, &version) {
                    crate::notify::show(
                        &self.folders,
                        &format!("{PRODUCT_NAME}: Update ready"),
                        &format!(
                            "{PRODUCT_NAME} {version} is ready. It installs the next time {PRODUCT_NAME} starts."
                        ),
                    );
                }
            }
            Ok(None) => {}
            Err(e) => warn!(
                "The update could not be made ready ({e}); it is tried again after the next check"
            ),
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

    fn toggle(&mut self, anchor: Option<Rect>) {
        self.hub.toggle(anchor, self.latest.as_deref());
    }

    fn on_menu(&mut self, id: &str) {
        let snapshot = self.latest.clone();
        match crate::tray::clicked(id) {
            // As today: the window opens on the status details.
            Clicked::Status => self.show_view(View::Details, "", None),
            Clicked::SignIn => {
                if let Some(command) = commands::sign_in_command(snapshot.as_deref()) {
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
    /// the old app's updater did, so the copy the setup starts finds the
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
                match start_host(&self.folders) {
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

/// What the window's session asks of the Windows shell (`view::session`):
/// the host thread, the desktop and the window's life.
impl Host for Shell {
    fn session(&mut self) -> &mut Session {
        &mut self.hub.session
    }

    fn send(&mut self, command: Command) {
        Shell::send(self, command);
    }

    fn open(&mut self, target: &str) {
        crate::open::open(target);
    }

    fn install_update(&mut self) {
        Shell::install_update(self);
    }

    /// Reads the day files on a worker thread. Whatever happens, `done`
    /// hears once: with no items when no worker starts.
    fn read_history(&mut self, ids: Vec<String>, range: Range, done: HistoryDone) {
        // The worker takes `done` from here; if no worker starts, it is
        // still here to hear the empty reply.
        let slot = Arc::new(Mutex::new(Some(done)));
        let worker = slot.clone();
        let dir = self.folders.history.clone();
        let spawned = std::thread::Builder::new()
            .name("traybay-history".into())
            .spawn(move || {
                let items = intent::read_history(&dir, &ids, range, chrono::Utc::now());
                if let Some(done) = worker.lock().ok().and_then(|mut d| d.take()) {
                    done(items);
                }
            });
        if let Err(e) = spawned {
            warn!("The history could not be read: {e}");
            if let Some(done) = slot.lock().ok().and_then(|mut d| d.take()) {
                done(Vec::new());
            }
        }
    }

    fn copy(&mut self, text: &str) -> bool {
        // The window that copies owns the clipboard (null without one).
        match traybay_platform::clipboard::set_text(self.hub.native(), text) {
            Ok(()) => true,
            Err(e) => {
                warn!("Could not copy: {e}");
                false
            }
        }
    }

    fn navigated(&mut self) {
        self.hub.navigated();
    }

    fn hide(&mut self) {
        self.hub.hide(false);
    }
}
