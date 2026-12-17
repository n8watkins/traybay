//! The host: one thread that owns every app and runs a tick about once a
//! second. Commands from the tray and the window come in on a channel; the
//! result goes out as a [`HostSnapshot`] whenever it changed. Slow work (HTTP
//! actions, `exec` actions, update checks) runs on short-lived worker threads
//! and reports back to the tick, so a hung app never stalls the tray.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, Utc};
use tracing::{debug, error, info, warn};
use traybay_contract::action::{ActionResult, Outcome};
use traybay_contract::manifest::{
    ActionKind, LifecycleFeature, Manifest, Run, StatusSource, StopKind,
};
use traybay_platform::autostart::{self, Autostart, Location};
use traybay_platform::container::Container;
use traybay_platform::gpu::{GpuSampler, GpuUse};
use traybay_platform::process::Processes;
use traybay_platform::spawn::{SpawnSpec, spawn};
use traybay_platform::{folders as pfolders, memory, signal};

use crate::PRODUCT_NAME;
use crate::alerts::Budget;
use crate::app_log;
use crate::control;
use crate::demand::{self, DemandState};
use crate::discovery::{self, Problem};
use crate::folders::Folders;
use crate::history::{self, History};
use crate::lease::{HostLock, LeaseWriter};
use crate::logging::Limiter;
use crate::model::{
    HostSnapshot, LevelName, MemoryView, ProblemView, SettingsView, TrayUsage, UpdateView,
};
use crate::pressure::{HourlySummary, Hysteresis};
use crate::resolve;
use crate::settings::{self, Channel};
use crate::status_io::{self, ActionError, Http, Observation};
use crate::supervisor::{AppRuntime, Context, Root, Stopping, list_order, mib};
use crate::update;
use crate::util::round1;
use crate::verify::{self, ProcessTable, Reported};

/// How the host runs.
#[derive(Clone)]
pub struct Options {
    pub folders: Folders,
    /// The command line the sign-in entry starts; `None` leaves sign-in alone.
    pub autostart_command: Option<String>,
    pub autostart_location: Location,
    /// Look for updates (off in tests).
    pub check_updates: bool,
    /// The tick's period.
    pub tick: StdDuration,
    /// How often the host measures every process while the window is open,
    /// or while something is happening (plan 3.2).
    pub sample_open: StdDuration,
    /// How often it measures while the window is closed.
    pub sample_closed: StdDuration,
    /// The waits before restarting an app after its first, second and third
    /// crash in 10 minutes (D14: 5 s, 30 s, 2 min); shorter only in tests.
    pub restart_delays: [StdDuration; 3],
}

impl Options {
    pub fn new(folders: Folders) -> Options {
        Options {
            folders,
            autostart_command: None,
            autostart_location: Location::User,
            check_updates: false,
            tick: StdDuration::from_secs(1),
            sample_open: StdDuration::from_secs(3),
            sample_closed: StdDuration::from_secs(10),
            restart_delays: crate::supervisor::RESTART_DELAYS,
        }
    }
}

/// What the tray and the window hear from the host.
#[derive(Debug, Clone)]
pub enum Event {
    Snapshot(Arc<HostSnapshot>),
    /// A notification to show (problems only, once per episode).
    Notify {
        title: String,
        body: String,
    },
}

/// What the tray and the window ask of the host (its own module since the
/// web demo speaks it without a host).
pub use crate::command::Command;

#[derive(Debug)]
pub enum StartError {
    /// Another Traybay holds the host lock.
    AnotherHost,
    /// No runtime folder (Linux without `XDG_RUNTIME_DIR`).
    NoRunDir,
    Io(io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AnotherHost => write!(f, "another {PRODUCT_NAME} is running"),
            Self::NoRunDir => {
                f.write_str("there is no runtime folder (XDG_RUNTIME_DIR is not set)")
            }
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

pub struct HostHandle {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl HostHandle {
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn sender(&self) -> Sender<Command> {
        self.commands.clone()
    }

    /// Stops the host and waits for it. Apps keep running.
    pub fn shutdown(mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the host on its own thread.
pub fn start(
    options: Options,
    on_event: impl Fn(Event) + Send + 'static,
) -> Result<HostHandle, StartError> {
    let run = options.folders.run.clone().ok_or(StartError::NoRunDir)?;
    pfolders::ensure_private_dir(&run).map_err(StartError::Io)?;
    let lock = HostLock::acquire(&run)
        .map_err(StartError::Io)?
        .ok_or(StartError::AnotherHost)?;
    std::fs::create_dir_all(&options.folders.modules).map_err(StartError::Io)?;
    app_log::prune(&options.folders.logs, crate::logging::LOG_KEEP_DAYS);
    let (commands, receiver) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("traybay-host".into())
        .spawn(move || {
            run_supervised(options, lock, receiver, Box::new(on_event));
        })
        .map_err(StartError::Io)?;
    Ok(HostHandle {
        commands,
        thread: Some(thread),
    })
}

/// How often the modules folder is read again when it cannot be watched.
const UNWATCHED_RESCAN: StdDuration = StdDuration::from_secs(60);

/// Failures within this time count together; this many and the host stops.
const FAILURE_WINDOW: StdDuration = StdDuration::from_secs(10 * 60);
const FAILURES_BEFORE_GIVING_UP: usize = 3;
/// How long a restarted host keeps showing that it failed.
const FAILURE_SHOWN_MINUTES: i64 = 10;

/// Runs the host, and starts it again when it fails (a panic: a bug in the
/// host). The tray shows the failure as a Problem with a plain message and,
/// after repeated failures, says that the host stopped instead of going on
/// showing the last snapshot as if nothing happened. Apps keep running.
fn run_supervised(
    options: Options,
    _lock: HostLock,
    commands: Receiver<Command>,
    on_event: Box<dyn Fn(Event) + Send>,
) {
    let last: Rc<RefCell<Option<Arc<HostSnapshot>>>> = Rc::default();
    let emit: Rc<dyn Fn(Event)> = {
        let last = Rc::clone(&last);
        Rc::new(move |event: Event| {
            if let Event::Snapshot(snapshot) = &event {
                *last.borrow_mut() = Some(Arc::clone(snapshot));
            }
            on_event(event);
        })
    };
    let mut failures: Vec<Instant> = Vec::new();
    let mut restart: Option<Restart> = None;
    loop {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let mut host = Host::new(options.clone(), Rc::clone(&emit), restart.take());
            host.run(&commands);
        }));
        let Err(payload) = result else {
            return;
        };
        let what = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "an unknown error".into());
        let now = Utc::now();
        failures.retain(|t| t.elapsed() < FAILURE_WINDOW);
        failures.push(Instant::now());
        let gave_up = failures.len() >= FAILURES_BEFORE_GIVING_UP;
        let (reason, note) = if gave_up {
            error!(
                "The {PRODUCT_NAME} host failed ({what}) {} times in 10 minutes; it is not started again. Apps keep running.",
                failures.len()
            );
            (
                format!(
                    "{PRODUCT_NAME}'s app monitor stopped after repeated errors; quit {PRODUCT_NAME} and open it again (apps keep running)"
                ),
                format!("App monitor stopped: open {PRODUCT_NAME} again"),
            )
        } else {
            error!("The {PRODUCT_NAME} host failed ({what}); starting it again");
            (failure_reason(now), FAILURE_NOTE.to_string())
        };
        let previous = last.borrow().clone();
        let intent = previous
            .iter()
            .flat_map(|s| s.apps.iter())
            .map(|a| (a.id.clone(), a.should_run))
            .collect();
        if let Some(last) = previous {
            let mut shown = (*last).clone();
            shown.level = LevelName::Problem;
            shown.headline = "Problem".into();
            shown.reason = Some(reason.clone());
            shown.tooltip = crate::tooltip::format(
                &crate::tooltip::status_line(
                    &format!("{PRODUCT_NAME}: Problem"),
                    shown.tray.own_ram_mb(),
                ),
                &[],
                0,
                &[note],
            );
            emit(Event::Snapshot(Arc::new(shown)));
        }
        if settings::load(&options.folders.settings_file)
            .settings
            .notifications
        {
            emit(Event::Notify {
                title: format!("{PRODUCT_NAME}: Problem"),
                body: reason,
            });
        }
        if gave_up {
            // Stay until the app quits, so a command finds a receiver.
            while let Ok(command) = commands.recv() {
                if command == Command::Shutdown {
                    break;
                }
            }
            return;
        }
        restart = Some(Restart {
            failed_at: now,
            intent,
        });
    }
}

/// What a host started again after a failure takes over from the one before.
struct Restart {
    failed_at: DateTime<Utc>,
    /// Whether the user wanted each app running.
    intent: HashMap<String, bool>,
}

/// The tray's hover note while a restarted host shows its failure.
const FAILURE_NOTE: &str = "App monitor restarted after an error";

/// The plain reason a restarted host shows.
fn failure_reason(at: DateTime<Utc>) -> String {
    format!(
        "{PRODUCT_NAME}'s app monitor hit an error and restarted at {}; details are in the log",
        at.with_timezone(&chrono::Local).format("%H:%M")
    )
}

/// A status reader for one HTTP app, on its own thread.
struct Poller {
    latest: Arc<Mutex<Observation>>,
    stop: Arc<AtomicBool>,
    url: String,
}

impl Poller {
    fn start(
        id: &str,
        url: &str,
        interval: StdDuration,
        timeout: StdDuration,
        run: std::path::PathBuf,
    ) -> Poller {
        let latest = Arc::new(Mutex::new(Observation::Absent));
        let stop = Arc::new(AtomicBool::new(false));
        let (id, url_owned) = (id.to_string(), url.to_string());
        let (latest_t, stop_t) = (Arc::clone(&latest), Arc::clone(&stop));
        let _ = std::thread::Builder::new()
            .name(format!("traybay-status-{id}"))
            .spawn(move || {
                let http = Http::new();
                let mut token = status_io::read_token(&run, &id);
                while !stop_t.load(Ordering::Relaxed) {
                    if token.is_none() {
                        token = status_io::read_token(&run, &id);
                    }
                    let mut seen = http.status(&url_owned, &id, token.as_deref(), timeout);
                    if seen == Observation::Unauthorized {
                        // The app restarted with a new token (spec section 9).
                        token = status_io::read_token(&run, &id);
                        seen = http.status(&url_owned, &id, token.as_deref(), timeout);
                    }
                    *latest_t.lock().unwrap() = seen;
                    let until = Instant::now() + interval;
                    while Instant::now() < until && !stop_t.load(Ordering::Relaxed) {
                        std::thread::sleep(StdDuration::from_millis(100));
                    }
                }
            });
        Poller {
            latest,
            stop,
            url: url.to_string(),
        }
    }

    fn latest(&self) -> Observation {
        self.latest.lock().unwrap().clone()
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A worker's report.
enum Done {
    Action {
        app: String,
        action: String,
        result: Result<ActionResult, String>,
    },
    Update(Result<update::Outcome, String>),
    Pressure {
        app: String,
        level: LevelName,
        accepted: bool,
    },
}

#[derive(Default)]
struct UpdateState {
    checked_at: Option<DateTime<Utc>>,
    outcome: Option<update::Outcome>,
    error: Option<String>,
    in_flight: bool,
    install: update::Install,
    /// What the app keeps ready for the next start (D72).
    staged: Option<String>,
    /// The version an install at start did not install (D72).
    auto_failed: Option<String>,
}

struct Host {
    options: Options,
    on_event: Rc<dyn Fn(Event)>,
    settings: settings::Loaded,
    apps: BTreeMap<String, AppRuntime>,
    problems: Vec<Problem>,
    pollers: HashMap<String, Poller>,
    processes: Processes,
    table: ProcessTable,
    table_at: Option<Instant>,
    lease: LeaseWriter,
    _watcher: Option<notify::RecommendedWatcher>,
    rescan: Receiver<()>,
    rescan_due: Option<Instant>,
    /// The settings file is watched too (D73): a hand edit applies by itself.
    _settings_watcher: Option<notify::RecommendedWatcher>,
    settings_changed: Receiver<()>,
    settings_due: Option<Instant>,
    settings_checked: Instant,
    /// When the modules folders were last read.
    scanned_at: Instant,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    pid: u32,
    started_at: DateTime<Utc>,
    limiter: Limiter,
    last: Option<Arc<HostSnapshot>>,
    /// When the status file was written, and the states it had.
    status_written: Option<(Instant, String)>,
    update: UpdateState,
    sign_in_foreign: bool,
    window_open: bool,
    /// Keeps an unpinned app in the main view 30 s after its trouble (D32),
    /// on the snapshot's clock.
    trouble_hold: crate::pins::TroubleHold,
    cpus: u32,
    gpu_sampler: Option<GpuSampler>,
    gpu: HashMap<u32, GpuUse>,
    gpu_at: Option<Instant>,
    history: History,
    /// The memory pressure level pushed to apps with the `pressure` feature,
    /// from the system's free memory (D21). It is sent to apps only: it
    /// never colors the tray or notifies (D34).
    push_pressure: Hysteresis,
    /// The level over the hour, for the one INFO line an hour.
    pressure_summary: HourlySummary,
    /// When the host before this one failed (a restart after a panic).
    failed_at: Option<DateTime<Utc>>,
    /// Whether the user wanted each app running, from the host before this
    /// one; used once per app instead of its auto-start setting.
    intent: HashMap<String, bool>,
    /// Stops another program asked for (`control`), answered once done.
    asked_stops: Vec<AskedStop>,
}

/// A stop another program asked for, until the app's process has ended.
struct AskedStop {
    nonce: String,
    app: String,
    deadline: DateTime<Utc>,
}

impl Host {
    fn new(options: Options, on_event: Rc<dyn Fn(Event)>, restart: Option<Restart>) -> Host {
        let pid = std::process::id();
        let mut processes = Processes::new();
        let table = processes
            .snapshot()
            .map(ProcessTable::new)
            .unwrap_or_default();
        let started_at = table
            .get(pid)
            .map(|p| p.started_at)
            .unwrap_or_else(Utc::now);
        let run = options.folders.run.clone().expect("checked in start");
        let (rescan_tx, rescan) = mpsc::channel();
        let watcher = match discovery::watch(&options.folders.modules, rescan_tx) {
            Ok(w) => Some(w),
            Err(e) => {
                warn!("The modules folder is not watched ({e}); it is read again every minute");
                None
            }
        };
        let (settings_tx, settings_changed) = mpsc::channel();
        let settings_watcher =
            match discovery::watch_file(&options.folders.settings_file, settings_tx) {
                Ok(w) => Some(w),
                Err(e) => {
                    warn!("The settings file is not watched ({e}); it is read again every minute");
                    None
                }
            };
        let mut intent: HashMap<String, bool> = HashMap::new();
        let settings = settings::load(&options.folders.settings_file);
        log_loaded(&settings, "read");
        let (done_tx, done_rx) = mpsc::channel();
        let history_dir = options.folders.history.clone();
        let keep_days = settings.settings.history.keep_days;
        let attention = settings.settings.memory.attention_below_gib;
        let problem = settings.settings.memory.problem_below_gib;
        info!(
            "{PRODUCT_NAME} {} host started, pid {pid}, modules {}, runtime {}",
            crate::VERSION,
            options.folders.modules.display(),
            run.display()
        );
        if let Some(restart) = &restart {
            intent.extend(restart.intent.clone());
        }
        Host {
            lease: LeaseWriter::new(&run, pid, started_at),
            options,
            on_event,
            settings,
            apps: BTreeMap::new(),
            problems: Vec::new(),
            pollers: HashMap::new(),
            processes,
            table,
            table_at: Some(Instant::now()),
            _watcher: watcher,
            rescan,
            rescan_due: Some(Instant::now()),
            _settings_watcher: settings_watcher,
            settings_changed,
            settings_due: None,
            settings_checked: Instant::now(),
            scanned_at: Instant::now(),
            done_tx,
            done_rx,
            pid,
            started_at,
            limiter: Limiter::default(),
            last: None,
            status_written: None,
            update: UpdateState::default(),
            sign_in_foreign: false,
            window_open: false,
            trouble_hold: crate::pins::TroubleHold::default(),
            cpus: traybay_platform::process::logical_cpus(),
            gpu_sampler: GpuSampler::new(),
            gpu: HashMap::new(),
            gpu_at: None,
            history: History::new(&history_dir, keep_days),
            push_pressure: Hysteresis::push(attention, problem),
            pressure_summary: HourlySummary::default(),
            failed_at: restart.as_ref().map(|r| r.failed_at),
            intent,
            asked_stops: Vec::new(),
        }
    }

    fn run(&mut self, commands: &Receiver<Command>) {
        self.apply_sign_in();
        // Find the apps before the first command, so a command that waited
        // while the host (re)started finds its app.
        self.tick();
        loop {
            match commands.recv_timeout(self.options.tick) {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(command) => {
                    self.handle(command);
                    while let Ok(next) = commands.try_recv() {
                        if next == Command::Shutdown {
                            info!("{PRODUCT_NAME} host stopped; apps keep running");
                            return;
                        }
                        self.handle(next);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
        info!("{PRODUCT_NAME} host stopped; apps keep running");
    }

    fn run_dir(&self) -> std::path::PathBuf {
        self.options.folders.run.clone().expect("checked in start")
    }

    // ---- the tick -------------------------------------------------------

    fn tick(&mut self) {
        let now = Utc::now();
        while let Ok(done) = self.done_rx.try_recv() {
            self.finish(done, now);
        }
        while self.rescan.try_recv().is_ok() {
            self.rescan_due = Some(Instant::now() + StdDuration::from_millis(300));
        }
        // No watcher: the folder is read again every minute.
        if self.rescan_due.is_none()
            && self._watcher.is_none()
            && self.scanned_at.elapsed() >= UNWATCHED_RESCAN
        {
            self.rescan_due = Some(Instant::now());
        }
        if self.rescan_due.is_some_and(|due| Instant::now() >= due) {
            self.rescan_due = None;
            self.reconcile();
        }
        self.watch_settings();
        let interval = if self.window_open || self.busy() {
            self.options.sample_open
        } else {
            self.options.sample_closed
        };
        let mut sampled = false;
        if self.table_at.is_none_or(|t| t.elapsed() >= interval) {
            match self.processes.snapshot() {
                Ok(snapshot) => {
                    let table = ProcessTable::new(snapshot).with_cpu_from(&self.table, self.cpus);
                    self.table = table;
                    self.table_at = Some(Instant::now());
                    sampled = true;
                }
                Err(e) => {
                    self.table_at = Some(Instant::now());
                    if self.limiter.due("snapshot", &e.to_string(), now) {
                        warn!("The process table could not be read: {e}");
                    }
                }
            }
        }
        self.observe(now);
        if sampled {
            self.sample(now);
        }
        self.auto_start(now);
        self.supervise(now);
        self.serve_requests(now);
        let hosting = self.hosting();
        if let Err(e) = self.lease.tick(now, &hosting) {
            if self.limiter.due("lease", &e.to_string(), now) {
                warn!(
                    "Could not write the host lease {}: {e}",
                    self.lease.path().display()
                );
            }
        } else {
            self.limiter.clear("lease");
        }
        self.maybe_check_updates(now);
        self.publish(now);
    }

    /// Reads the settings file again when it changed since it was read or
    /// saved here: a hand edit applies by itself, as a changed manifest does
    /// (D73). Without a watcher the file is looked at every minute.
    fn watch_settings(&mut self) {
        while self.settings_changed.try_recv().is_ok() {
            self.settings_due = Some(Instant::now() + StdDuration::from_millis(300));
        }
        if self.settings_due.is_none()
            && self._settings_watcher.is_none()
            && self.settings_checked.elapsed() >= UNWATCHED_RESCAN
        {
            self.settings_due = Some(Instant::now());
        }
        if self.settings_due.is_some_and(|due| Instant::now() >= due) {
            self.settings_due = None;
            self.settings_checked = Instant::now();
            if self.settings.changed_on_disk() {
                self.reload_settings("reloaded: the file changed");
            }
        }
    }

    /// Writes the migrated file once, notes the apps without a manifest and
    /// forgets the settings of those gone for 30 days (D73). Saves only when
    /// something changed.
    fn tidy_settings(&mut self, present: &BTreeSet<String>) {
        if self.settings.error.is_some() {
            return;
        }
        let now = Utc::now();
        let mut next = self.settings.settings.clone();
        if !next.note_manifests(present, now) && !self.settings.migrated {
            return;
        }
        for id in self.settings.settings.apps.keys() {
            if !next.apps.contains_key(id) {
                info!(
                    "{id}: no manifest for {} days; its settings are removed",
                    settings::FORGET_AFTER_DAYS
                );
            }
        }
        self.change(|s| {
            s.note_manifests(present, now);
        });
    }

    /// Reads the modules folder again and brings the apps in line with it.
    fn reconcile(&mut self) {
        self.scanned_at = Instant::now();
        let found = discovery::discover(&self.options.folders.modules);
        for problem in &found.problems {
            let key = format!("problem:{}", problem.file.display());
            if self.limiter.due(&key, &problem.message, Utc::now()) {
                warn!("{}: {}", problem.file.display(), problem.message);
            }
        }
        // A manifest that does not read is still the app's: its settings stay.
        let present: BTreeSet<String> = found
            .apps
            .keys()
            .cloned()
            .chain(found.problems.iter().filter_map(|p| p.id.clone()))
            .collect();
        self.problems = found.problems;
        self.tidy_settings(&present);
        self.apps.retain(|id, _| found.apps.contains_key(id));
        self.pollers.retain(|id, _| found.apps.contains_key(id));
        let mut installed = Vec::new();
        for (id, discovered) in found.apps {
            match self.apps.get_mut(&id) {
                // Written again with the same content, as installers do:
                // nothing changes.
                Some(app) if app.found.manifest == discovered.manifest => {
                    app.found = discovered;
                }
                Some(app) => {
                    info!(
                        "{id}: manifest changed (version {})",
                        discovered.manifest.version
                    );
                    let change = what_runs_changed(
                        app.manifest(),
                        &discovered.manifest,
                        &self.options.folders,
                    );
                    if let Some(change) = change {
                        installed.push((id.clone(), change, app.manifest().version.clone()));
                    }
                    app.found = discovered;
                }
                None => {
                    info!(
                        "{id}: found {} {} ({})",
                        discovered.manifest.name,
                        discovered.manifest.version,
                        discovered.file.display()
                    );
                    self.apps.insert(id.clone(), AppRuntime::new(discovered));
                }
            }
            let app = &self.apps[&id];
            match app.manifest().status.origin() {
                Some(origin) => {
                    let url = status_io::status_url(origin);
                    let interval =
                        StdDuration::from_secs(app.manifest().status.interval_seconds() as u64);
                    let timeout =
                        StdDuration::from_millis(app.manifest().status.timeout_ms() as u64);
                    if self.pollers.get(&id).is_none_or(|p| p.url != url) {
                        let poller = Poller::start(&id, &url, interval, timeout, self.run_dir());
                        self.pollers.insert(id.clone(), poller);
                    }
                }
                _ => {
                    self.pollers.remove(&id);
                }
            }
        }
        let now = Utc::now();
        for (id, change, old_version) in installed {
            self.installed_again(&id, &change, old_version, now);
        }
    }

    /// An app's manifest changed what runs (a new version or install, D57).
    /// Running, and started by Traybay while the user wants it: stopped the
    /// manifest's way and started from the new manifest. Running, but not
    /// started by Traybay: left alone, with a line in Details. Not running:
    /// "start with Traybay" applies again, as for a newly installed app.
    fn installed_again(&mut self, id: &str, change: &str, old_version: String, now: DateTime<Utc>) {
        let enabled = self.settings.settings.app(id).enabled;
        let running = self.apps[id].running(&self.table);
        let app = self.apps.get_mut(id).unwrap();
        // The new install gets a fresh start: crashes and a failed start of
        // the old one count no more.
        app.gave_up = None;
        app.crashes.clear();
        app.start_error = None;
        if app.stopping.is_some() {
            // A stop in progress finishes as asked; a restart in progress
            // starts from the new manifest anyway.
            return;
        }
        if !running {
            app.restart_at = None;
            app.outdated = None;
            app.auto_start_applied = false;
            info!("{id}: {change}; start with {PRODUCT_NAME} applies again");
            return;
        }
        if !app.started_by_traybay() {
            app.outdated.get_or_insert(old_version);
            info!(
                "{id}: {change}; {PRODUCT_NAME} did not start the running copy, so it is not stopped"
            );
            return;
        }
        if !app.wanted || !enabled || app.manifest().run.is_none() {
            return;
        }
        info!("{id}: {change}; restarting it from the new manifest");
        app.restart_at = None;
        self.stop_app(id, true, now);
    }

    /// Reads every app's status and follows its root process.
    fn observe(&mut self, now: DateTime<Utc>) {
        let run = self.run_dir();
        let table = &self.table;
        for (id, app) in self.apps.iter_mut() {
            let observation = match &app.manifest().status {
                StatusSource::File { .. } => {
                    status_io::read_status_file(&run, id, now, |pid, started| {
                        table.is_alive(pid, started)
                    })
                }
                StatusSource::Http { .. } => self
                    .pollers
                    .get(id)
                    .map(Poller::latest)
                    .unwrap_or(Observation::Absent),
                StatusSource::Builtin => Observation::Absent,
            };
            if let Observation::Live(status) = &observation
                && !matches!(app.observation, Observation::Live(_))
            {
                info!(
                    "{id}: status {} ({})",
                    crate::supervisor::state_name(status.state),
                    status.summary
                );
            }
            app.observation = observation;
            // Keep a chatty app's error output small while it runs (D69): one
            // file-size read per started app and tick.
            if app.root.as_ref().is_some_and(|r| r.child.is_some()) {
                let file = app_log::path(&self.options.folders.logs, id);
                if let Err(e) = app_log::trim(&file) {
                    debug!("{id}: its error output was not trimmed ({e})");
                }
            }

            let install = resolve::install_dir(app.manifest(), &self.options.folders).ok();
            let owns = owns_matcher(app, &self.options.folders);
            let tools = self.options.folders.tools.clone();

            // An app found running is adopted only when the process its
            // status names is the app's: in its container (the host started
            // it), its program by location, or its interpreter running its
            // script.
            if app.root.is_none() && app.container.is_none() && app.status().is_some() {
                app.container = app.open_container();
            }
            let in_container = app
                .container
                .as_ref()
                .map(Container::pids)
                .unwrap_or_default();
            let script = app
                .manifest()
                .run
                .as_ref()
                .and_then(|r| r.interpreter.zip(r.script.clone()).zip(install.clone()));
            let exited = app.follow_root(table, |pid| {
                in_container.contains(&pid)
                    || location_ok(pid, install.as_deref(), &tools, &owns)
                    || script
                        .as_ref()
                        .is_some_and(|((kind, script), dir)| runs_script(pid, *kind, dir, script))
            });
            match exited {
                // Read before anything is decided: the app writes it before
                // its process ends (spec 5.5).
                Some(exit) if exit.on_purpose(&run, id, now) => {
                    app.stopped_on_purpose(now);
                    info!("{id}: stopped itself on purpose; not restarted");
                }
                // Every unexpected exit names how it ended, in the log and in
                // the app's kept error output (D69).
                Some(exit) => {
                    let words = crate::supervisor::exit_words(exit.status.as_ref());
                    crate::app_log::note(
                        &self.options.folders.logs,
                        id,
                        &format!("exited unexpectedly: {words}"),
                        now,
                    );
                    app.last_exit = Some(words.clone());
                    if app.wanted {
                        app.crashed(now, self.options.restart_delays);
                    }
                    match (app.wanted, &app.gave_up, app.restart_at) {
                        (true, Some(why), _) => warn!(
                            "{id}: exited ({words}); not restarted again: {why}. {}",
                            app.crash_detail(&self.options.folders)
                        ),
                        (true, None, Some(at)) => warn!(
                            "{id}: exited unexpectedly ({words}); restarting in {} s",
                            (at - now).num_seconds().max(0)
                        ),
                        _ => info!("{id}: exited ({words})"),
                    }
                }
                None => {}
            }
            // The copy from before an update is gone: its line in Details too.
            if app.outdated.is_some() && !app.running(table) {
                app.outdated = None;
            }

            // Ownership: the root's tree, the container, and what the app reports.
            let root = app
                .root
                .as_ref()
                .and_then(|r| r.started_at.map(|s| (r.pid, s)));
            let contained = app
                .container
                .as_ref()
                .map(Container::pids)
                .unwrap_or_default();
            let reported: Vec<Reported> = app
                .status()
                .map(|s| {
                    s.resources
                        .processes
                        .iter()
                        .map(|p| Reported {
                            pid: p.pid,
                            started_at: p.started_at,
                        })
                        .collect()
                })
                .unwrap_or_default();
            app.attribution = verify::attribute(table, root, &contained, &reported, |pid| {
                location_ok(pid, install.as_deref(), &tools, &owns)
            });
        }
    }

    /// Apps set to start with Traybay are started once, when first found:
    /// at host start, or when installed while the host runs; and again when
    /// a manifest changes what runs while the app is not running (D57). An
    /// app the user wanted running before that change stays wanted.
    fn auto_start(&mut self, now: DateTime<Utc>) {
        // A settings file that cannot be read, with no last good copy: no
        // app starts on its own until it reads (D66). Nothing is marked as
        // applied, so a reload that reads applies the user's choices.
        if self.settings.holds() {
            return;
        }
        let ids: Vec<String> = self
            .apps
            .iter()
            .filter(|(_, a)| !a.auto_start_applied)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            let settings = self.settings.settings.app(&id);
            let app = self.apps.get_mut(&id).unwrap();
            app.auto_start_applied = true;
            // After a restart of the host, what the user wanted before it
            // stands, not the start-with-Traybay setting.
            let wanted = match self.intent.remove(&id) {
                Some(wanted) => wanted && settings.enabled && app.supported(),
                None => {
                    settings.enabled && app.supported() && (app.auto_start(&settings) || app.wanted)
                }
            };
            if !wanted {
                continue;
            }
            app.wanted = true;
            // With a demand rule, it starts only while a demand process runs.
            if let Some(demand) = app
                .manifest()
                .lifecycle
                .as_ref()
                .and_then(|l| l.demand.clone())
                && !demand.processes.iter().any(|p| self.table.has_program(p))
            {
                app.demand = Some(DemandState::sleeping());
                info!(
                    "{id}: sleeping until one of {} runs",
                    demand.processes.join(", ")
                );
                continue;
            }
            if !app.running(&self.table) && app.manifest().run.is_some() {
                info!("{id}: starting with Traybay");
                if let Err(e) = self.start_app(&id, now) {
                    warn!("{id}: could not start: {e}");
                }
            }
        }
    }

    /// The tray's own processes: itself and its descendants (its window's
    /// WebView), without the apps it started, which are its children too.
    fn own_processes(&self) -> Vec<u32> {
        let apps: std::collections::HashSet<u32> = self
            .apps
            .values()
            .flat_map(|a| a.attribution.verdicts.keys().copied())
            .collect();
        let mut own = vec![self.pid];
        let mut stack = vec![self.pid];
        while let Some(pid) = stack.pop() {
            for child in self.table.children(pid) {
                if !apps.contains(&child) && !own.contains(&child) {
                    own.push(child);
                    stack.push(child);
                }
            }
        }
        own
    }

    /// Whether something is happening that needs the faster sampling:
    /// a start, a stop, an action, a planned restart or an app waiting for
    /// its demand process.
    fn busy(&self) -> bool {
        self.apps.values().any(|a| {
            a.pending.is_some()
                || a.stopping.is_some()
                || a.restart_at.is_some()
                || a.demand.as_ref().is_some_and(|d| d.idle)
                || a.root.as_ref().is_some_and(|r| r.started_at.is_none())
                || (a.root.is_some() && a.status().is_none())
        })
    }

    /// One measurement pass (plan 3.2 to 3.5, 5.3 and 5.5): GPU counters,
    /// system memory pressure, history, alerts, demand rules.
    fn sample(&mut self, now: DateTime<Utc>) {
        // GPU counters are the most expensive read: at most every 10 s.
        if let Some(sampler) = self.gpu_sampler.as_mut()
            && self
                .gpu_at
                .is_none_or(|t| t.elapsed() >= StdDuration::from_secs(10))
        {
            self.gpu = sampler.sample();
            self.gpu_at = Some(Instant::now());
        }

        // System memory, only for the pressure level pushed to apps (D21):
        // Traybay neither shows it nor raises its own level for it (D34).
        let settings = self.settings.settings.clone();
        self.push_pressure.attention_below = settings.memory.attention_below_gib;
        self.push_pressure.problem_below = settings.memory.problem_below_gib;
        match memory::system_memory() {
            Some(m) => {
                let free = m.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                let before = self.push_pressure.level();
                let level = self.push_pressure.step(free, now);
                // Every change of level goes to the log at DEBUG (the PC's free
                // memory swings many times an hour); the INFO log gets one
                // summary line an hour.
                if before != Some(level) {
                    debug!("Memory pressure for apps: {level:?}, {free:.1} GB free");
                }
                if let Some(summary) = self.pressure_summary.record(now, level, free) {
                    info!("{summary}");
                }
            }
            None => self.push_pressure.reset(),
        }
        let push = self.push_pressure.level().unwrap_or(LevelName::Ok);

        self.history.set_keep_days(settings.history.keep_days);
        let ids: Vec<String> = self.apps.keys().cloned().collect();
        let mut notices = Vec::new();
        let mut decisions = Vec::new();
        let mut pushes = Vec::new();
        for id in &ids {
            let app = self.apps.get_mut(id).unwrap();
            let user = settings.app(id);
            let measured = app.measure(&self.table, &self.gpu);
            app.track_mismatch(&measured, now);
            if measured.counted > 0 {
                let sample = history::Sample {
                    memory_mb: measured.memory_mb.unwrap_or(0.0),
                    private_mb: measured.private_mb,
                    cpu_percent: measured.cpu_percent,
                    gpu_mem_mb: measured.gpu.as_ref().and_then(|g| g.mem_mb),
                    processes: measured.counted,
                };
                if let Err(e) = self.history.record(id, now, &sample)
                    && self.limiter.due("history", &e.to_string(), now)
                {
                    warn!("Could not write the resource history: {e}");
                }
            }
            let budget = Budget::resolve(
                app.manifest()
                    .resources
                    .as_ref()
                    .and_then(|r| r.budget.as_ref()),
                user.budget.as_ref(),
            );
            let alert = app
                .alerts
                .step(measured.memory_mb, measured.cpu_percent, &budget, now);
            if let Some(text) = &alert.notify {
                notices.push((app.manifest().name.clone(), text.clone()));
            }
            if alert.text != app.alert.as_ref().and_then(|a| a.text.clone()) {
                match &alert.text {
                    Some(text) => warn!("{id}: {text}"),
                    None if app.alert.as_ref().is_some_and(|a| a.text.is_some()) => {
                        info!("{id}: back within its budget")
                    }
                    None => {}
                }
            }
            app.alert = Some(alert);

            // Memory pressure, to apps that take it, on every change and when they start.
            if app.manifest().has_feature(LifecycleFeature::Pressure) && app.status().is_some() {
                if app.pressure_due(push, now) {
                    app.pressure_pushed(push);
                    pushes.push((id.clone(), push));
                }
            } else {
                app.pressure_reset();
            }

            // Demand rules, for apps that should run.
            if let Some(rule) = app
                .manifest()
                .lifecycle
                .as_ref()
                .and_then(|l| l.demand.clone())
                && app.wanted
                && user.enabled
            {
                let present = rule.processes.iter().any(|p| self.table.has_program(p));
                let after = Duration::minutes(rule.stop_after_minutes.unwrap_or(10) as i64);
                let decision = app.demand.get_or_insert_default().step(present, now, after);
                decisions.push((id.clone(), decision, rule.processes.join(", ")));
            }
        }
        // The tray itself, in the history too.
        let tree = self.own_processes();
        let tray_mb: f64 = tree
            .iter()
            .filter_map(|&p| self.table.get(p))
            .map(|p| mib(p.rss_bytes))
            .sum();
        let tray_cpu: Option<f64> = tree.iter().map(|&p| self.table.cpu_percent(p)).sum();
        let _ = self.history.record(
            "traybay",
            now,
            &history::Sample {
                memory_mb: tray_mb,
                private_mb: self
                    .table
                    .get(self.pid)
                    .and_then(|p| p.private_bytes)
                    .map(mib),
                cpu_percent: tray_cpu,
                gpu_mem_mb: None,
                processes: tree.len(),
            },
        );

        for (title, body) in notices {
            self.notify(&title, &body);
        }
        for (id, decision, names) in decisions {
            match decision {
                demand::Decision::Stop => {
                    info!("{id}: none of {names} has run for a while; stopping it to save memory");
                    self.stop_app(&id, false, now);
                }
                demand::Decision::Start => {
                    info!("{id}: one of {names} runs again; starting it");
                    if !self.apps[&id].running(&self.table)
                        && let Err(e) = self.start_app(&id, now)
                    {
                        warn!("{id}: could not start: {e}");
                    }
                }
                demand::Decision::Nothing => {}
            }
        }
        for (id, level) in pushes {
            self.push_pressure_to(&id, level);
        }
    }

    fn notify(&self, title: &str, body: &str) {
        if self.settings.settings.notifications {
            (self.on_event)(Event::Notify {
                title: title.to_string(),
                body: body.to_string(),
            });
        }
    }

    /// `POST /traybay/v3/pressure` (spec 5.4), on a worker.
    fn push_pressure_to(&self, id: &str, level: LevelName) {
        let Some(origin) = self.apps[id].manifest().status.origin().map(str::to_string) else {
            return;
        };
        let pressure = match level {
            LevelName::Problem => traybay_contract::action::PressureLevel::Problem,
            LevelName::Attention => traybay_contract::action::PressureLevel::Attention,
            _ => traybay_contract::action::PressureLevel::Ok,
        };
        let (run, tx, app) = (self.run_dir(), self.done_tx.clone(), id.to_string());
        let _ = std::thread::Builder::new()
            .name(format!("traybay-pressure-{id}"))
            .spawn(move || {
                let accepted = status_io::read_token(&run, &app).is_some_and(|token| {
                    Http::new()
                        .pressure(&origin, &token, pressure, StdDuration::from_secs(2))
                        .is_ok()
                });
                // Said at INFO only when the app refuses it (`Done::Pressure`).
                if accepted {
                    debug!("{app}: memory pressure {pressure:?} sent");
                }
                let _ = tx.send(Done::Pressure {
                    app,
                    level,
                    accepted,
                });
            });
    }

    /// Stops in progress, restarts after crashes.
    fn supervise(&mut self, now: DateTime<Utc>) {
        let ids: Vec<String> = self.apps.keys().cloned().collect();
        for id in ids {
            let app = self.apps.get_mut(&id).unwrap();
            if let Some(stopping) = app.stopping.clone() {
                if app.root.is_none() {
                    app.stopping = None;
                    let outcome_message = stopping
                        .forced
                        .then(|| "Stopped by force after the grace period".to_string());
                    app.record("stop", Outcome::Ok, outcome_message, now);
                    info!("{id}: stopped");
                    if stopping.then_start
                        && let Err(e) = self.start_app(&id, now)
                    {
                        let app = self.apps.get_mut(&id).unwrap();
                        app.record("restart", Outcome::Failed, Some(e.clone()), now);
                        warn!("{id}: could not start again: {e}");
                    }
                } else if now >= stopping.deadline {
                    if stopping.forced {
                        app.stopping = None;
                        app.record(
                            "stop",
                            Outcome::Failed,
                            Some("It did not stop, even by force".into()),
                            now,
                        );
                        warn!("{id}: did not stop, even by force");
                    } else {
                        let forced = force_stop(app, &self.table);
                        match forced {
                            Ok(count) => {
                                warn!(
                                    "{id}: did not stop within its grace period; ended {count} verified processes"
                                );
                                app.stopping = Some(Stopping {
                                    deadline: now + Duration::seconds(5),
                                    forced: true,
                                    ..stopping
                                });
                            }
                            Err(why) => {
                                app.stopping = None;
                                app.record("stop", Outcome::Failed, Some(why.clone()), now);
                                warn!("{id}: did not stop: {why}");
                            }
                        }
                    }
                }
                continue;
            }
            if let Some(at) = app.restart_at
                && now >= at
            {
                app.restart_at = None;
                let settings = self.settings.settings.app(&id);
                if app.wanted && settings.enabled && !app.running(&self.table) {
                    info!("{id}: restarting after it exited");
                    if let Err(e) = self.start_app(&id, now) {
                        warn!("{id}: could not restart: {e}");
                    }
                }
            }
        }
    }

    // ---- requests from other programs ------------------------------------

    /// Requests from another program, such as an app's installer
    /// (`traybay --stop-app <id>` and `--start-app <id>`, [`control`]):
    /// taken from the runtime folder, carried out as the user's Stop and
    /// Start are, and answered once done. A stop is answered once the app's
    /// process has ended, and the app then stays stopped until it is started
    /// again (D68).
    fn serve_requests(&mut self, now: DateTime<Utc>) {
        let run = self.run_dir();
        for (nonce, request) in control::take(&run, now) {
            let id = request.app;
            let answer = match request.op {
                control::Op::StopApp => self.asked_to_stop(&nonce, &id, now),
                control::Op::StartApp => Some(self.asked_to_start(&id, now)),
            };
            if let Some(answer) = answer {
                self.send_answer(&nonce, &id, &answer);
            }
        }
        let mut i = 0;
        while i < self.asked_stops.len() {
            let asked = &self.asked_stops[i];
            let id = asked.app.as_str();
            let answer = match self.apps.get(id) {
                None => Some(failed(format!("{id} is no longer installed"))),
                Some(app) if app.stopping.is_some() => (now >= asked.deadline).then(|| {
                    failed(format!(
                        "{id} did not stop within {} s",
                        control::HOST_LIMIT_SECONDS
                    ))
                }),
                Some(app) if app.root.is_none() => Some(control::Answer {
                    outcome: control::Outcome::Done,
                    message: format!("{id} stopped; it stays stopped until it is started again"),
                }),
                Some(app) => Some(failed(
                    app.last_outcome
                        .as_ref()
                        .and_then(|(o, _)| o.message.clone())
                        .map(|why| format!("{id} did not stop: {why}"))
                        .unwrap_or_else(|| format!("{id} did not stop")),
                )),
            };
            match answer {
                Some(answer) => {
                    let asked = self.asked_stops.remove(i);
                    self.send_answer(&asked.nonce, &asked.app, &answer);
                }
                None => i += 1,
            }
        }
    }

    /// `--stop-app`: the user's Stop, then an answer once the process ended.
    /// A stop or restart already in progress ends as a stop.
    fn asked_to_stop(
        &mut self,
        nonce: &str,
        id: &str,
        now: DateTime<Utc>,
    ) -> Option<control::Answer> {
        let Some(running) = self.apps.get(id).map(|a| a.running(&self.table)) else {
            return Some(control::Answer {
                outcome: control::Outcome::Unknown,
                message: format!("{PRODUCT_NAME} has no app {id}"),
            });
        };
        let app = self.apps.get_mut(id).expect("checked above");
        info!("{id}: another program asks {PRODUCT_NAME} to stop it");
        if app.manifest().run.is_none() {
            return Some(failed(format!("{PRODUCT_NAME} does not stop {id}")));
        }
        if let Some(stopping) = app.stopping.as_mut() {
            stopping.then_start = false;
            app.wanted = false;
            app.restart_at = None;
            app.demand = None;
        } else if app.root.is_none() {
            if running {
                return Some(failed(format!(
                    "{id} runs, but {PRODUCT_NAME} does not follow its process, so it cannot stop it"
                )));
            }
            // Not running: it stays so, a planned restart included.
            app.wanted = false;
            app.restart_at = None;
            app.demand = None;
            return Some(control::Answer {
                outcome: control::Outcome::Already,
                message: format!("{id} is not running; it stays stopped"),
            });
        } else {
            self.action(id, "stop", None, now);
            let app = &self.apps[id];
            if app.stopping.is_none() {
                let why = app
                    .last_outcome
                    .as_ref()
                    .and_then(|(o, _)| o.message.clone())
                    .unwrap_or_else(|| "the stop could not begin".into());
                return Some(failed(format!("{id} did not stop: {why}")));
            }
        }
        self.asked_stops.push(AskedStop {
            nonce: nonce.to_string(),
            app: id.to_string(),
            deadline: now + Duration::seconds(control::HOST_LIMIT_SECONDS),
        });
        None
    }

    /// `--start-app`: the user's Start, answered at once (the process runs,
    /// or it could not start).
    fn asked_to_start(&mut self, id: &str, now: DateTime<Utc>) -> control::Answer {
        if !self.apps.contains_key(id) {
            return control::Answer {
                outcome: control::Outcome::Unknown,
                message: format!("{PRODUCT_NAME} has no app {id}"),
            };
        }
        info!("{id}: another program asks {PRODUCT_NAME} to start it");
        self.action(id, "start", None, now);
        let outcome = self.apps[id]
            .last_outcome
            .as_ref()
            .filter(|(o, _)| o.action == "start")
            .map(|(o, _)| o.clone());
        match outcome {
            Some(o) if o.outcome == "ok" => control::Answer {
                outcome: control::Outcome::Done,
                message: format!("{id} started"),
            },
            Some(o) if o.outcome == "already" => control::Answer {
                outcome: control::Outcome::Already,
                message: format!("{id} is already running"),
            },
            Some(o) => failed(format!(
                "{id} did not start: {}",
                o.message.unwrap_or_else(|| o.outcome.clone())
            )),
            None => failed(format!("{id} did not start")),
        }
    }

    fn send_answer(&self, nonce: &str, id: &str, answer: &control::Answer) {
        info!("{id}: answered another program: {}", answer.message);
        if let Err(e) = control::answer(&self.run_dir(), nonce, answer) {
            warn!("{id}: the answer to another program could not be written: {e}");
        }
    }

    // ---- start, stop, actions -------------------------------------------

    fn start_app(&mut self, id: &str, now: DateTime<Utc>) -> Result<(), String> {
        let folders = self.options.folders.clone();
        let app = self.apps.get_mut(id).ok_or("no such app")?;
        let result = (|| {
            let launch = resolve::launch(app.manifest(), &folders, None)?;
            let hard_cap = app
                .manifest()
                .resources
                .as_ref()
                .and_then(|r| r.hard_cap_mb);
            if Container::SUPPORTED {
                match Container::create(id, hard_cap) {
                    Ok(container) => app.container = Some(container),
                    Err(e) => warn!("{id}: no Job Object ({e}); it runs without one"),
                }
            }
            let mut env = Vec::new();
            if folders.isolated {
                if let Some(run) = &folders.run {
                    env.push(("TRAYBAY_RUN_DIR".to_string(), run.display().to_string()));
                }
                env.push((
                    "TRAYBAY_MODULES_DIR".to_string(),
                    folders.modules.display().to_string(),
                ));
            }
            // Its error output goes straight to a file of its own (D69); an
            // app still starts when that file cannot be opened.
            let what = format!("{} {}", id, app.manifest().version);
            let stderr = match app_log::open_for_run(&folders.logs, id, &what, now) {
                Ok(file) => Some(file),
                Err(e) => {
                    warn!("{id}: its error output is not kept ({e})");
                    None
                }
            };
            let child = spawn(
                &SpawnSpec {
                    program: &launch.program,
                    args: &launch.args,
                    cwd: &launch.cwd,
                    hidden: launch.hidden,
                    env: &env,
                    stderr,
                },
                app.container.as_ref(),
            )
            .map_err(|e| format!("{}: {e}", launch.program.display()))?;
            info!(
                "{id}: started {} (pid {})",
                launch.program.display(),
                child.id()
            );
            app.root = Some(Root {
                pid: child.id(),
                started_at: None,
                child: Some(child),
                launched_at: now,
            });
            app.outdated = None;
            Ok(())
        })();
        app.start_error = result.as_ref().err().cloned();
        result
    }

    /// Asks the app to stop the way its manifest says (spec 3.4).
    fn stop_app(&mut self, id: &str, then_start: bool, now: DateTime<Utc>) -> Outcome {
        let folders = self.options.folders.clone();
        let run = self.run_dir();
        let tx = self.done_tx.clone();
        let Some(app) = self.apps.get_mut(id) else {
            return Outcome::Failed;
        };
        if app.root.is_none() {
            return Outcome::Already;
        }
        match app.stop_kind() {
            StopKind::Http => {
                let origin = app.manifest().status.origin().map(str::to_string);
                let token = status_io::read_token(&run, id);
                match (origin, token) {
                    (Some(origin), Some(token)) => {
                        spawn_worker(tx, id, "stop.request", move || {
                            Http::new()
                                .action(&origin, &token, "stop", None, StdDuration::from_secs(10))
                                .map_err(|e| e.to_string())
                        });
                    }
                    _ => warn!(
                        "{id}: no status endpoint or token to ask it to stop; waiting for the grace period"
                    ),
                }
            }
            StopKind::Exec => {
                let args = app
                    .manifest()
                    .run
                    .as_ref()
                    .and_then(|r| r.stop.as_ref())
                    .and_then(|s| s.args.clone())
                    .unwrap_or_default();
                match resolve::launch(app.manifest(), &folders, Some(&args)) {
                    Ok(launch) => spawn_worker(tx, id, "stop.request", move || run_exec(&launch)),
                    Err(e) => warn!("{id}: cannot ask it to stop: {e}"),
                }
            }
            StopKind::Terminate => {
                let pid = app.root.as_ref().map(|r| r.pid).unwrap_or(0);
                if !signal::close_request(pid) {
                    info!("{id}: it has no window to close; the grace period decides");
                }
            }
        }
        app.stopping = Some(Stopping {
            deadline: now + app.grace(),
            then_start,
            forced: false,
        });
        Outcome::Ok
    }

    fn action(&mut self, id: &str, action: &str, component: Option<String>, now: DateTime<Utc>) {
        let Some(app) = self.apps.get(id) else {
            warn!("{id}: no such app for {action}");
            return;
        };
        let settings = self.settings.settings.app(id);
        let refuse = |host: &mut Host, why: &str| {
            info!("{id}: {action} refused: {why}");
            if let Some(app) = host.apps.get_mut(id) {
                app.record(action, Outcome::Refused, Some(why.to_string()), now);
            }
        };
        if !settings.enabled && action != "stop" {
            return refuse(self, "it is turned off in Traybay");
        }
        if app.pending.is_some() || app.stopping.is_some() {
            return refuse(self, "another action is still running");
        }
        let declared_restart = app.manifest().actions.iter().any(|a| a.id == "restart");
        match action {
            "start" => {
                if app.manifest().run.is_none() {
                    return refuse(self, &format!("{PRODUCT_NAME} does not start this app"));
                }
                if !app.supported() {
                    return refuse(self, "it does not run on this computer");
                }
                let running = app.running(&self.table);
                let app = self.apps.get_mut(id).unwrap();
                app.wanted = true;
                app.gave_up = None;
                app.crashes.clear();
                app.restart_at = None;
                // The user's start overrides a demand rule's sleep until the
                // rule decides again.
                app.demand = None;
                if running {
                    app.record("start", Outcome::Already, None, now);
                    return;
                }
                match self.start_app(id, now) {
                    Ok(()) => {
                        self.apps
                            .get_mut(id)
                            .unwrap()
                            .record("start", Outcome::Ok, None, now)
                    }
                    Err(e) => {
                        warn!("{id}: could not start: {e}");
                        self.apps.get_mut(id).unwrap().record(
                            "start",
                            Outcome::Failed,
                            Some(e),
                            now,
                        );
                    }
                }
            }
            "stop" => {
                if app.manifest().run.is_none() {
                    return refuse(self, &format!("{PRODUCT_NAME} does not stop this app"));
                }
                let app = self.apps.get_mut(id).unwrap();
                app.wanted = false;
                app.restart_at = None;
                app.demand = None;
                let outcome = self.stop_app(id, false, now);
                if outcome != Outcome::Ok {
                    self.apps
                        .get_mut(id)
                        .unwrap()
                        .record("stop", outcome, None, now);
                } else {
                    info!("{id}: stopping");
                }
            }
            "restart" if !declared_restart => {
                if app.manifest().run.is_none() {
                    return refuse(self, &format!("{PRODUCT_NAME} does not restart this app"));
                }
                let app = self.apps.get_mut(id).unwrap();
                app.wanted = true;
                app.gave_up = None;
                app.crashes.clear();
                if app.root.is_none() {
                    self.action(id, "start", None, now);
                } else {
                    info!("{id}: restarting");
                    self.stop_app(id, true, now);
                }
            }
            declared => self.declared_action(id, declared, component, now),
        }
    }

    /// An action the manifest declares (spec 3.5), and only those.
    fn declared_action(
        &mut self,
        id: &str,
        action_id: &str,
        component: Option<String>,
        now: DateTime<Utc>,
    ) {
        let run = self.run_dir();
        let folders = self.options.folders.clone();
        let tx = self.done_tx.clone();
        let app = self.apps.get_mut(id).unwrap();
        let Some(action) = app
            .manifest()
            .actions
            .iter()
            .find(|a| a.id == action_id)
            .cloned()
        else {
            app.record(
                action_id,
                Outcome::Refused,
                Some("the app does not declare this action".into()),
                now,
            );
            warn!("{id}: refused undeclared action {action_id}");
            return;
        };
        let listed: Vec<String> = app
            .status()
            .and_then(|s| s.components.as_ref())
            .map(|c| c.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default();
        let component = if action.per_component() {
            match component {
                Some(c) if listed.contains(&c) && resolve::valid_id(&c) => Some(c),
                Some(c) => {
                    app.record(
                        action_id,
                        Outcome::Refused,
                        Some(format!("{c} is not a component the app lists")),
                        now,
                    );
                    return;
                }
                None => {
                    app.record(
                        action_id,
                        Outcome::Refused,
                        Some("this action needs a component".into()),
                        now,
                    );
                    return;
                }
            }
        } else {
            None
        };
        let label = match &component {
            Some(c) => action.label.replace("{component}", c),
            None => action.label.clone(),
        };
        match action.kind {
            ActionKind::Http => {
                let Some(origin) = app.manifest().status.origin().map(str::to_string) else {
                    app.record(
                        action_id,
                        Outcome::Failed,
                        Some("no status endpoint".into()),
                        now,
                    );
                    return;
                };
                app.pending = Some(label);
                let id_owned = id.to_string();
                let action_owned = action_id.to_string();
                spawn_worker(tx, id, action_id, move || {
                    let http = Http::new();
                    let timeout = StdDuration::from_secs(10);
                    let token = status_io::read_token(&run, &id_owned)
                        .ok_or("the app has no token file")?;
                    match http.action(
                        &origin,
                        &token,
                        &action_owned,
                        component.as_deref(),
                        timeout,
                    ) {
                        Err(ActionError::Unauthorized) => {
                            let token = status_io::read_token(&run, &id_owned)
                                .ok_or("the app has no token file")?;
                            http.action(
                                &origin,
                                &token,
                                &action_owned,
                                component.as_deref(),
                                timeout,
                            )
                            .map_err(|e| e.to_string())
                        }
                        other => other.map_err(|e| e.to_string()),
                    }
                });
            }
            ActionKind::Exec => {
                let args = action.args.clone().unwrap_or_default();
                let args = match resolve::substitute(&args, component.as_deref(), &listed) {
                    Ok(args) => args,
                    Err(e) => {
                        app.record(action_id, Outcome::Refused, Some(e), now);
                        return;
                    }
                };
                match resolve::launch(app.manifest(), &folders, Some(&args)) {
                    Ok(launch) => {
                        app.pending = Some(label);
                        spawn_worker(tx, id, action_id, move || run_exec(&launch));
                    }
                    Err(e) => app.record(action_id, Outcome::Failed, Some(e), now),
                }
            }
        }
        info!("{id}: {action_id} requested");
    }

    fn finish(&mut self, done: Done, now: DateTime<Utc>) {
        match done {
            Done::Action {
                app,
                action,
                result,
            } => {
                let Some(runtime) = self.apps.get_mut(&app) else {
                    return;
                };
                if action == "stop.request" {
                    if let Err(e) = result {
                        warn!("{app}: the stop request failed ({e}); the grace period decides");
                    }
                    return;
                }
                runtime.pending = None;
                match result {
                    Ok(ActionResult::Outcome { outcome, message }) => {
                        info!(
                            "{app}: {action}: {outcome:?}{}",
                            message
                                .as_deref()
                                .map(|m| format!(" ({m})"))
                                .unwrap_or_default()
                        );
                        runtime.record(&action, outcome, message, now);
                    }
                    Ok(ActionResult::Job { job_id }) => {
                        info!("{app}: {action}: job {job_id} started");
                        runtime.record(
                            &action,
                            Outcome::Ok,
                            Some("Started; progress shows in the panel".into()),
                            now,
                        );
                    }
                    Err(e) => {
                        warn!("{app}: {action} failed: {e}");
                        runtime.record(&action, Outcome::Failed, Some(e), now);
                    }
                }
            }
            Done::Pressure {
                app,
                level,
                accepted,
            } => {
                if let Some(runtime) = self.apps.get_mut(&app) {
                    if accepted {
                        runtime.pressure_accepted();
                        self.limiter.clear(&format!("pressure:{app}"));
                    } else {
                        let wait = runtime.pressure_refused(level, now);
                        // Logged once per 5 minutes while it keeps refusing.
                        if self.limiter.due(&format!("pressure:{app}"), "refused", now) {
                            warn!(
                                "{app}: memory pressure {level:?} not accepted; trying again in {} s",
                                wait.num_seconds()
                            );
                        }
                    }
                }
            }
            Done::Update(result) => {
                self.update.in_flight = false;
                self.update.checked_at = Some(now);
                match result {
                    Ok(outcome) => {
                        if let update::Outcome::Available { version, .. } = &outcome {
                            info!("Update available: {version}");
                        }
                        self.update.outcome = Some(outcome);
                        self.update.error = None;
                    }
                    Err(e) => {
                        if self.limiter.due("update", &e, now) {
                            warn!("Update check failed: {e}");
                        }
                        self.update.error = Some(e);
                    }
                }
            }
        }
    }

    // ---- commands ---------------------------------------------------------

    fn handle(&mut self, command: Command) {
        let now = Utc::now();
        match command {
            Command::Action {
                app,
                action,
                component,
            } => self.action(&app, &action, component, now),
            Command::SetEnabled { app, enabled } => {
                self.change(|s| s.app_mut(&app).enabled = enabled);
                if !enabled && self.apps.get(&app).is_some_and(|a| a.root.is_some()) {
                    if let Some(runtime) = self.apps.get_mut(&app) {
                        runtime.wanted = false;
                    }
                    self.stop_app(&app, false, now);
                }
            }
            Command::SetAutoStart { app, on } => {
                self.change(|s| s.app_mut(&app).auto_start = Some(on))
            }
            Command::SetOwnIcon { app, on } => self.change(|s| s.app_mut(&app).own_icon = on),
            Command::SetPinned { app, pinned } => self.change(|s| s.app_mut(&app).pinned = pinned),
            Command::SetMemoryWarning { app, mb } => {
                if mb.is_some_and(|mb| !settings::MEMORY_WARNING_MB.contains(&mb)) {
                    warn!("{app}: a memory warning of {mb:?} MB is out of range, not saved");
                } else {
                    self.change(|s| s.app_mut(&app).set_memory_warning(mb));
                    self.rethreshold();
                }
            }
            Command::SetLaunchAtSignIn(on) => {
                self.change(|s| s.startup.launch_at_sign_in = on);
                self.apply_sign_in();
            }
            Command::SetNotifications(on) => self.change(|s| s.notifications = on),
            Command::SetUpdateChannel(channel) => {
                self.change(|s| s.updates.channel = channel);
                // What the app keeps ready, and a failure at start, belong
                // to the other channel's check; the app drops its copy too.
                self.update = UpdateState::default();
                self.update.checked_at = None;
            }
            Command::SetUpdateMode(mode) => {
                self.change(|s| s.updates.mode = mode);
                // Only Install automatically keeps an update ready for the
                // next start; the app removes the one it kept (D72).
                if mode != settings::UpdateMode::Auto {
                    self.update.staged = None;
                }
            }
            Command::SetUpdateNotifications(on) => self.change(|s| s.updates.notifications = on),
            Command::UpdateStaged(version) => {
                if let Some(v) = &version {
                    info!("Update {v} is ready; it installs the next time Traybay starts");
                    // A newer version than the one that failed at start is
                    // ready: that failure is behind it.
                    if self.update.auto_failed.as_ref().is_some_and(|f| f != v) {
                        self.update.auto_failed = None;
                    }
                }
                self.update.staged = version;
            }
            Command::UpdateAutoFailed(version) => self.update.auto_failed = version,
            Command::SetCompact(on) => self.change(|s| s.compact = on),
            Command::SetWindowHeight(height) => self.change(|s| s.window_height = height),
            Command::ReloadSettings => self.reload_settings("reloaded"),
            Command::CheckUpdates => self.start_update_check(),
            Command::UpdateInstall(install) => {
                match &install {
                    update::Install::Failed(e) => warn!("Update install failed: {e}"),
                    update::Install::Installing => {
                        info!("Update downloaded and verified; installing")
                    }
                    _ => {}
                }
                self.update.install = install;
            }
            Command::WindowOpen(open) => self.window_open = open,
            Command::Shutdown => {}
            Command::FailForTest => panic!("a failure asked for by a test"),
        }
    }

    /// Reads the settings file again and applies it (D66).
    fn reload_settings(&mut self, how: &str) {
        self.settings = settings::load(&self.options.folders.settings_file);
        log_loaded(&self.settings, how);
        self.apply_sign_in();
        self.rethreshold();
    }

    /// Changes and saves the settings, unless the file has an error. A file
    /// changed on disk since it was read (a hand edit) is read again first,
    /// so the change goes on top of the edit instead of undoing it.
    fn change(&mut self, edit: impl FnOnce(&mut settings::Settings)) {
        if self.settings.changed_on_disk() {
            self.reload_settings("read again: the file changed since it was read");
        }
        if let Some(error) = &self.settings.error {
            warn!("Setting not changed: the settings file has an error ({error})");
            return;
        }
        let before = self.settings.settings.clone();
        edit(&mut self.settings.settings);
        if let Err(e) = self.settings.save() {
            warn!("Settings not saved: {e}");
            self.settings.settings = before;
        }
    }

    /// Applies changed alert thresholds before the next sample (D38): the
    /// snapshot published after the command no longer shows an alert the
    /// user just turned off.
    fn rethreshold(&mut self) {
        let settings = &self.settings.settings;
        for (id, app) in &mut self.apps {
            if app.alert.is_none() {
                continue;
            }
            let budget = Budget::resolve(
                app.manifest()
                    .resources
                    .as_ref()
                    .and_then(|r| r.budget.as_ref()),
                settings.app(id).budget.as_ref(),
            );
            let alert = app.alerts.rethreshold(&budget);
            let was = app.alert.as_ref().and_then(|a| a.text.clone());
            if alert.text.is_none() && was.is_some() {
                info!("{id}: back within its budget");
            }
            app.alert = Some(alert);
        }
    }

    /// Makes the sign-in entry follow the setting (repaired at start). While
    /// the settings file cannot be read and there is no last good copy, the
    /// entry is left as it is and only shown as it is (D66).
    fn apply_sign_in(&mut self) {
        let Some(command) = self.options.autostart_command.clone() else {
            return;
        };
        let location = self.options.autostart_location.clone();
        let wanted = self.settings.settings.startup.launch_at_sign_in;
        let holds = self.settings.holds();
        let result = autostart::state(&location, &command).and_then(|state| {
            self.sign_in_foreign = matches!(state, Autostart::Foreign(_));
            if holds {
                self.settings.settings.startup.launch_at_sign_in =
                    matches!(state, Autostart::Ours | Autostart::Stale(_));
                info!("Start at sign-in: left as it is while the settings file cannot be read");
                return Ok(());
            }
            match (wanted, state) {
                (true, Autostart::Off | Autostart::Stale(_)) => {
                    info!("Start at sign-in: entry written");
                    autostart::enable(&location, &command)
                }
                (true, Autostart::Foreign(existing)) => {
                    warn!("Start at sign-in: an entry Traybay did not make exists ({existing}); left as it is");
                    Ok(())
                }
                (false, Autostart::Ours | Autostart::Stale(_)) => {
                    info!("Start at sign-in: entry removed");
                    autostart::disable(&location, &command)
                }
                _ => Ok(()),
            }
        });
        if let Err(e) = result {
            warn!("Start at sign-in could not be updated: {e}");
        }
    }

    fn maybe_check_updates(&mut self, now: DateTime<Utc>) {
        // Off makes no request at all (D72); "Check now" still asks.
        if !self.options.check_updates
            || !self.settings.settings.updates.mode.checks()
            || self.update.in_flight
        {
            return;
        }
        if now >= update::next_check(self.started_at, self.update.checked_at) {
            self.start_update_check();
        }
    }

    fn start_update_check(&mut self) {
        if self.update.in_flight {
            return;
        }
        self.update.in_flight = true;
        let channel = self.settings.settings.updates.channel;
        let tx = self.done_tx.clone();
        let _ = std::thread::Builder::new()
            .name("traybay-update".into())
            .spawn(move || {
                let http = Http::new();
                let result =
                    update::check_feeds(&update::feed_urls(channel), crate::VERSION, |url| {
                        http.fetch(url, StdDuration::from_secs(15))
                    });
                let _ = tx.send(Done::Update(result));
            });
    }

    // ---- the snapshot -----------------------------------------------------

    /// The apps the lease lists: shown in Traybay, turned on, for this OS.
    fn hosting(&self) -> Vec<String> {
        self.apps
            .values()
            .filter(|a| {
                let s = self.settings.settings.app(a.id());
                s.enabled && !s.own_icon && a.supported()
            })
            .map(|a| a.id().to_string())
            .collect()
    }

    fn publish(&mut self, now: DateTime<Utc>) {
        let snapshot = Arc::new(self.snapshot(now));
        let changed = self.last.as_deref() != Some(&*snapshot);
        let level_changed = self.last.as_ref().is_none_or(|l| l.level != snapshot.level);
        // The status file follows every change of level or of an app's state
        // at once, and the figures every 10 s.
        let mut states = format!("{:?}", snapshot.level);
        for app in &snapshot.apps {
            states.push_str(&format!(
                "|{}:{}:{}:{:?}",
                app.id, app.state, app.running, app.pending
            ));
        }
        if self.status_written.as_ref().is_none_or(|(t, written)| {
            *written != states || t.elapsed() >= StdDuration::from_secs(10)
        }) {
            match serde_json::to_vec_pretty(&*snapshot) {
                Ok(bytes) => {
                    if let Err(e) =
                        crate::util::write_atomic(&self.options.folders.status_file, &bytes)
                        && self.limiter.due("status-file", &e.to_string(), now)
                    {
                        warn!(
                            "Could not write {}: {e}",
                            self.options.folders.status_file.display()
                        );
                    }
                }
                Err(e) => warn!("Could not encode the status: {e}"),
            }
            self.status_written = Some((Instant::now(), states));
        }
        if level_changed && self.last.is_some() {
            info!(
                "Status: {}{}",
                snapshot.headline,
                snapshot
                    .reason
                    .as_deref()
                    .map(|r| format!(" ({r})"))
                    .unwrap_or_default()
            );
        }
        if changed {
            self.last = Some(Arc::clone(&snapshot));
            (self.on_event)(Event::Snapshot(snapshot));
        }
    }

    fn snapshot(&mut self, now: DateTime<Utc>) -> HostSnapshot {
        let mut apps = Vec::new();
        for app in self.apps.values() {
            let ctx = Context {
                folders: &self.options.folders,
                settings: self.settings.settings.app(app.id()),
                now,
                table: &self.table,
                gpu: &self.gpu,
                history: self.history.view(app.id(), now),
            };
            apps.push(app.view(&ctx));
        }
        apps.sort_by(list_order);
        self.trouble_hold.apply(&mut apps, now);

        // The tray itself: its process, and its window's processes (the
        // WebView runs as its children).
        let own = self.table.get(self.pid);
        let tree = self.own_processes();
        let window_mb: f64 = tree
            .iter()
            .filter(|&&pid| pid != self.pid)
            .filter_map(|&pid| self.table.get(pid))
            .map(|p| mib(p.rss_bytes))
            .sum();
        let window_private_mb: Option<f64> = tree
            .iter()
            .filter(|&&pid| pid != self.pid)
            .filter_map(|&pid| self.table.get(pid))
            .map(|p| p.private_bytes.map(mib))
            .sum::<Option<f64>>()
            .filter(|_| tree.len() > 1)
            .map(round1);
        let tray = TrayUsage {
            pid: self.pid,
            rss_mb: round1(own.map(|p| mib(p.rss_bytes)).unwrap_or(0.0)),
            window_mb: round1(window_mb),
            window_private_mb,
            private_mb: own.and_then(|p| p.private_bytes).map(|b| round1(mib(b))),
            ram_mb: own
                .and_then(|p| p.private_working_set_bytes)
                .map(|b| round1(mib(b))),
            cpu_percent: tree
                .iter()
                .map(|&p| self.table.cpu_percent(p))
                .sum::<Option<f64>>()
                .map(round1),
            history: self.history.view("traybay", now),
        };

        // Every app in the hub, pinned or not: the level, the reason, N8's
        // memory, `running` and `total` count them all; only the pinned
        // figures, `more` and the tooltip's names follow the pins (D32).
        let hosted: Vec<_> = apps.iter().filter(|a| crate::pins::in_hub(a)).collect();
        let counts = crate::pins::counts(&hosted);
        // The tray and its window count what they cost the system (private
        // memory, D24), not the WebView2 runtime code they share with Edge.
        let n8_mb = tray.private_mb.unwrap_or(tray.rss_mb)
            + tray.window_private_mb.unwrap_or(tray.window_mb)
            + hosted.iter().filter_map(|a| a.memory_mb).sum::<f64>();
        let memory = MemoryView {
            n8_mb: round1(n8_mb),
            text: format!("{} in all", crate::util::mb_text(n8_mb)),
        };

        // A settings file that cannot be read is a problem row of its own,
        // first, with the file and the error's line (D66).
        let settings_file = self.settings.path.display().to_string();
        let settings_message = self.settings.message();
        let mut problems: Vec<ProblemView> = settings_message
            .iter()
            .map(|message| ProblemView {
                file: settings_file.clone(),
                id: None,
                message: message.clone(),
            })
            .collect();
        problems.extend(self.problems.iter().map(|p| ProblemView {
            file: p.file.display().to_string(),
            id: p.id.clone(),
            message: p.message.clone(),
        }));

        // The apps' level only: the PC's free memory never raises it (D34).
        let (mut level, mut reason) = crate::pins::level(
            &hosted,
            problems
                .first()
                .map(|p| format!("{}: {}", p.file, p.message)),
        );
        // A restart after a failure of the host itself stays visible for a while.
        let failed_at = self
            .failed_at
            .filter(|at| now - *at < Duration::minutes(FAILURE_SHOWN_MINUTES));
        if let Some(at) = failed_at {
            level = LevelName::Problem;
            reason = Some(failure_reason(at));
        }
        let headline = crate::pins::headline(level).to_string();
        // The tooltip drops notes from the end when the list needs room, so
        // N8's memory goes last: it is the first to give way (D34).
        let mut notes = Vec::new();
        if failed_at.is_some() {
            notes.push(FAILURE_NOTE.into());
        }
        notes.push(memory.text.clone());
        let tooltip = crate::tooltip::format(
            &crate::tooltip::status_line(&format!("{PRODUCT_NAME}: {headline}"), tray.own_ram_mb()),
            &counts.shown_running,
            counts.more.as_ref().map_or(0, |m| m.running as usize),
            &notes,
        );
        let settings = &self.settings.settings;
        let update = UpdateView {
            channel: channel_name(settings.updates.channel).into(),
            available: match &self.update.outcome {
                Some(update::Outcome::Available { version, .. }) => Some(version.clone()),
                _ => None,
            },
            url: match &self.update.outcome {
                Some(update::Outcome::Available { url, .. }) => Some(url.clone()),
                _ => None,
            },
            checked_at: self.update.checked_at.map(crate::util::timestamp),
            error: self.update.error.clone(),
            install: self.update.install.name().into(),
            progress: match &self.update.install {
                update::Install::Downloading(p) => *p,
                _ => None,
            },
            install_error: match &self.update.install {
                update::Install::Failed(e) => Some(e.clone()),
                _ => None,
            },
            staged: self.update.staged.clone(),
            auto_failed: self.update.auto_failed.clone(),
        };
        HostSnapshot {
            version: crate::VERSION.into(),
            level,
            headline,
            reason,
            running: hosted.iter().filter(|a| a.running).count() as u32,
            total: hosted.len() as u32,
            pinned_running: counts.pinned_running,
            pinned_total: counts.pinned_total,
            pinned_text: counts.pinned_text,
            more: counts.more,
            pressure: self.push_pressure.level().unwrap_or(LevelName::Ok),
            memory,
            problems,
            apps,
            tray,
            tooltip,
            settings: SettingsView {
                launch_at_sign_in: settings.startup.launch_at_sign_in,
                sign_in_foreign: self.sign_in_foreign,
                notifications: settings.notifications,
                update_channel: channel_name(settings.updates.channel).into(),
                update_mode: settings.updates.mode.name().into(),
                update_notifications: settings.updates.notifications,
                compact: settings.compact,
                window_height: settings.window_height.name().into(),
                window_height_px: settings.window_height.pixels(),
                error: settings_message,
                file: settings_file,
            },
            update,
        }
    }
}

/// A failed answer to another program's request.
fn failed(message: String) -> control::Answer {
    control::Answer {
        outcome: control::Outcome::Failed,
        message,
    }
}

/// Logs how the settings file read, and after a good read keeps its last
/// good copy (D66).
fn log_loaded(loaded: &settings::Loaded, how: &str) {
    match loaded.message() {
        Some(message) => warn!(
            "Settings file {} cannot be read: {message}",
            loaded.path.display()
        ),
        None => {
            info!("Settings {how}");
            if let Err(e) = loaded.keep_last_good() {
                warn!("The settings' last good copy could not be written: {e}");
            }
        }
    }
}

fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "stable",
        Channel::Beta => "beta",
    }
}

/// What a changed manifest changes in what runs (D57), in a few words for
/// the log, or `None` when it changes nothing that runs. What runs is the
/// version, the install folder (compared after its placeholder is expanded)
/// and how the app is started: `run` without `stop` (program, interpreter
/// and script, arguments, working folder, console window). The name, the
/// description, the menu, the actions, the stop definition and the rest
/// change only what Traybay shows or how it acts, so they restart nothing.
fn what_runs_changed(old: &Manifest, new: &Manifest, folders: &Folders) -> Option<String> {
    if old.version != new.version {
        return Some(format!("new version {} (was {})", new.version, old.version));
    }
    let install =
        |m: &Manifest| resolve::install_dir(m, folders).map_err(|_| m.install_dir.clone());
    if install(old) != install(new) {
        return Some("new install folder".into());
    }
    let start = |m: &Manifest| m.run.clone().map(|run| Run { stop: None, ..run });
    if start(old) != start(new) {
        return Some("new way to start it".into());
    }
    None
}

/// Forces a stop: the whole Job Object on Windows, the verified tree on Unix.
/// Only an app the host started is ever forced (D12): one found running is
/// only asked to stop. Returns how many processes it ended.
fn force_stop(app: &mut AppRuntime, table: &ProcessTable) -> Result<usize, String> {
    const NOT_OURS: &str = "it did not stop in time, and Traybay force-stops only apps it started";
    if Container::SUPPORTED {
        // The Job Object exists only for an app this host started, and
        // ending it reaches nothing outside it.
        let Some(container) = app.container.as_ref() else {
            return Err(NOT_OURS.into());
        };
        let members = container.pids();
        if members.is_empty() {
            return Err(
                "it did not stop in time, and its processes are not in its Job Object".into(),
            );
        }
        container.terminate().map_err(|e| e.to_string())?;
        return Ok(members.len());
    }
    // No container here: only the tree of a root the host started itself
    // (it holds the handle) is forced.
    if !app.root.as_ref().is_some_and(Root::ours) {
        return Err(NOT_OURS.into());
    }
    let mut ended = 0;
    for pid in app.owned_pids() {
        // The table can be seconds old: end the pid only while it is still
        // the process that was verified.
        let verified = table.get(pid).map(|p| p.started_at);
        let now = traybay_platform::process::started_at(pid);
        let same = matches!((verified, now), (Some(a), Some(b)) if crate::util::same_start(a, b));
        if same && signal::force_stop(pid).is_ok() {
            ended += 1;
        }
    }
    Ok(ended)
}

/// Runs an `exec` action or stop and waits for it (up to 60 s).
fn run_exec(launch: &resolve::Launch) -> Result<ActionResult, String> {
    let mut child = spawn(
        &SpawnSpec {
            program: &launch.program,
            args: &launch.args,
            cwd: &launch.cwd,
            hidden: launch.hidden,
            env: &[],
            stderr: None,
        },
        None,
    )
    .map_err(|e| format!("{}: {e}", launch.program.display()))?;
    let deadline = Instant::now() + StdDuration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(ActionResult::Outcome {
                    outcome: if status.success() {
                        Outcome::Ok
                    } else {
                        Outcome::Failed
                    },
                    message: (!status.success()).then(|| format!("it exited with {status}")),
                });
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(StdDuration::from_millis(100))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it did not finish within 60 s".into());
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn spawn_worker(
    tx: Sender<Done>,
    app: &str,
    action: &str,
    work: impl FnOnce() -> Result<ActionResult, String> + Send + 'static,
) {
    let (app, action) = (app.to_string(), action.to_string());
    let _ = std::thread::Builder::new()
        .name(format!("traybay-action-{app}"))
        .spawn(move || {
            let result = work();
            let _ = tx.send(Done::Action {
                app,
                action,
                result,
            });
        });
}

/// The `owns` globs, expanded (spec 3.10).
struct Owns {
    globs: Vec<(globset::GlobMatcher, Option<String>)>,
}

fn owns_matcher(app: &AppRuntime, folders: &Folders) -> Owns {
    let install = resolve::install_dir(app.manifest(), folders).ok();
    let globs = app
        .manifest()
        .owns
        .iter()
        .filter_map(|owned| {
            let pattern = if owned.program.starts_with('%') {
                resolve::expand(&owned.program, folders).ok()?
            } else {
                install.as_ref()?.join(&owned.program)
            };
            let pattern = pattern.display().to_string().replace('\\', "/");
            let glob = globset::GlobBuilder::new(&pattern)
                .case_insensitive(cfg!(windows))
                .literal_separator(true)
                .build()
                .ok()?;
            Some((glob.compile_matcher(), owned.args_contain.clone()))
        })
        .collect();
    Owns { globs }
}

/// For an app run through an interpreter (spec 3.4): the process is that
/// interpreter, and the script it runs is the app's script file.
fn runs_script(
    pid: u32,
    kind: traybay_contract::manifest::Interpreter,
    install: &std::path::Path,
    script: &str,
) -> bool {
    let Some(exe) = traybay_platform::process::exe_path(pid) else {
        return false;
    };
    if !resolve::is_interpreter(kind, &exe) {
        return false;
    }
    let Some((args, cwd)) = traybay_platform::process::arguments_and_cwd(pid) else {
        return false;
    };
    let Some(argument) = resolve::script_argument(kind, &args) else {
        return false;
    };
    // A relative script is relative to the process's working folder (an app
    // that starts itself as `node server.js` from its folder).
    let argument = std::path::Path::new(argument);
    let running = if argument.is_absolute() {
        argument.to_path_buf()
    } else {
        match cwd {
            Some(cwd) => cwd.join(argument),
            None => return false,
        }
    };
    // The same file: both canonical, compared whole.
    match (
        std::fs::canonicalize(running),
        resolve::inside(install, script)
            .and_then(|s| std::fs::canonicalize(&s).map_err(|e| format!("{}: {e}", s.display()))),
    ) {
        (Ok(running), Ok(script)) => running == script,
        _ => false,
    }
}

/// Step 4 of ownership: the executable is the app's (spec 7.2).
fn location_ok(
    pid: u32,
    install: Option<&std::path::Path>,
    tools: &std::path::Path,
    owns: &Owns,
) -> bool {
    let Some(exe) = traybay_platform::process::exe_path(pid) else {
        return false;
    };
    if install.is_some_and(|dir| exe.starts_with(dir)) || exe.starts_with(tools) {
        return true;
    }
    let text = exe.display().to_string().replace('\\', "/");
    owns.globs.iter().any(|(glob, args)| {
        glob.is_match(&text)
            && args.as_ref().is_none_or(|needle| {
                traybay_platform::process::command_line(pid)
                    .is_some_and(|c| c.contains(needle.as_str()))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use traybay_contract::manifest::Interpreter;

    const SLEEP: &str = "setTimeout(() => {}, 60000);";

    /// A real `node` process with these arguments, started in `cwd`; killed
    /// on drop.
    struct Node(std::process::Child);

    impl Node {
        fn start(node: &std::path::Path, cwd: &std::path::Path, args: &[&std::ffi::OsStr]) -> Node {
            let child = std::process::Command::new(node)
                .args(args)
                .current_dir(cwd)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id();
            // The arguments are readable once the process has started.
            let end = Instant::now() + StdDuration::from_secs(10);
            while traybay_platform::process::arguments_and_cwd(pid)
                .is_none_or(|(a, _)| a.len() < args.len() + 1)
                && Instant::now() < end
            {
                std::thread::sleep(StdDuration::from_millis(50));
            }
            Node(child)
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }
    }

    impl Drop for Node {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A script app's process is its interpreter running its script, so it
    /// is adopted although the interpreter lives outside `installDir`; any
    /// other script, or the app's path merely somewhere on the command line,
    /// is not.
    #[test]
    fn an_interpreter_running_the_apps_script_is_the_apps() {
        let Some(node) = resolve::which("node") else {
            eprintln!("node is not installed; skipped");
            return;
        };
        let install = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let dir = install.path();
        for name in ["app.js", "app.js.bak", "other.js"] {
            std::fs::write(dir.join(name), SLEEP).unwrap();
        }
        std::fs::write(elsewhere.path().join("evil.js"), SLEEP).unwrap();
        let app = resolve::inside(dir, "app.js").unwrap();
        let bak = resolve::inside(dir, "app.js.bak").unwrap();
        let evil = elsewhere.path().join("evil.js");
        let is_app = |n: &Node| runs_script(n.pid(), Interpreter::Node, dir, "app.js");

        // The app's script by its full path, and as `node app.js` started
        // from the install folder (how VoiceDock starts itself).
        let full = Node::start(&node, elsewhere.path(), &[app.as_os_str()]);
        assert!(is_app(&full), "node running app.js is the app's");
        assert!(!runs_script(full.pid(), Interpreter::Node, dir, "other.js"));
        assert!(!runs_script(full.pid(), Interpreter::Pwsh, dir, "app.js"));
        let relative = Node::start(&node, dir, &["app.js".as_ref()]);
        assert!(is_app(&relative), "a relative script in its working folder");
        let options = Node::start(
            &node,
            dir,
            &["--no-warnings".as_ref(), "--".as_ref(), "./app.js".as_ref()],
        );
        assert!(is_app(&options), "options before the script");

        // Another script that names the app's path in its arguments, or a
        // file whose name only starts with it, is refused.
        let bypass = Node::start(&node, dir, &[evil.as_os_str(), bak.as_os_str()]);
        assert!(!is_app(&bypass), "evil.js with app.js.bak as an argument");
        let named = Node::start(&node, dir, &[evil.as_os_str(), app.as_os_str()]);
        assert!(!is_app(&named), "evil.js with app.js as an argument");
        let suffix = Node::start(&node, dir, &[bak.as_os_str()]);
        assert!(!is_app(&suffix), "app.js.bak is not app.js");
        let relative_elsewhere = Node::start(&node, elsewhere.path(), &["evil.js".as_ref()]);
        assert!(!is_app(&relative_elsewhere));
    }

    /// What restarts a running app (D57): the version, the install folder or
    /// how it is started; nothing it only shows, nor how it is stopped.
    #[test]
    fn what_a_manifest_change_changes_in_what_runs() {
        let base = tempfile::tempdir().unwrap();
        let folders = Folders::under(base.path());
        let apps = folders.apps.display().to_string();
        let manifest = |edit: &dyn Fn(&mut serde_json::Value)| -> Manifest {
            let mut value = serde_json::json!({
                "contract": 3,
                "id": "hotkeys",
                "name": "Hotkeys",
                "version": "2.0.0",
                "installDir": format!("{apps}/hotkeys/2.0.0"),
                "status": { "type": "file" },
                "run": {
                    "interpreter": "powershell",
                    "script": "hotkeys.ps1",
                    "args": ["-Managed"],
                    "stop": { "type": "exec", "args": ["-Stop"], "graceSeconds": 5 }
                }
            });
            edit(&mut value);
            serde_json::from_value(value).unwrap()
        };
        let old = manifest(&|_| {});
        let changed = |edit: &dyn Fn(&mut serde_json::Value)| {
            what_runs_changed(&old, &manifest(edit), &folders)
        };
        assert_eq!(changed(&|_| {}), None);
        for shown in [
            &(|m: &mut serde_json::Value| m["name"] = "N8 Hotkeys".into())
                as &dyn Fn(&mut serde_json::Value),
            &|m| m["description"] = "Keys".into(),
            &|m| m["menu"] = serde_json::json!([{ "label": "Site", "type": "open-url", "url": "https://example.com" }]),
            &|m| m["autoStartDefault"] = true.into(),
            &|m| m["run"]["stop"] = serde_json::json!({ "type": "terminate", "graceSeconds": 20 }),
            // The same folder through its placeholder.
            &|m| m["installDir"] = "%TRAYBAY_APPS%/hotkeys/2.0.0".into(),
        ] {
            assert_eq!(changed(shown), None);
        }
        assert_eq!(
            changed(&|m| m["version"] = "2.1.0".into()).as_deref(),
            Some("new version 2.1.0 (was 2.0.0)")
        );
        assert_eq!(
            changed(&|m| m["installDir"] = format!("{apps}/hotkeys/2.0.1").into()).as_deref(),
            Some("new install folder")
        );
        for runs in [
            &(|m: &mut serde_json::Value| m["run"]["script"] = "start.ps1".into())
                as &dyn Fn(&mut serde_json::Value),
            &|m| m["run"]["interpreter"] = "pwsh".into(),
            &|m| m["run"]["args"] = serde_json::json!([]),
            &|m| m["run"]["cwd"] = "bin".into(),
            &|m| m["run"]["hidden"] = false.into(),
        ] {
            assert_eq!(changed(runs).as_deref(), Some("new way to start it"));
        }
    }

    #[test]
    fn the_script_an_interpreter_runs() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let ps = args(&[
            "powershell.exe",
            "-NoLogo",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            r"C:\Apps\x\x.ps1",
            "-Stop",
        ]);
        assert_eq!(
            resolve::script_argument(Interpreter::Powershell, &ps),
            Some(r"C:\Apps\x\x.ps1")
        );
        let ps = args(&["pwsh", "/f", "x.ps1"]);
        assert_eq!(
            resolve::script_argument(Interpreter::Pwsh, &ps),
            Some("x.ps1")
        );
        let ps = args(&["powershell", "-Command", "x.ps1"]);
        assert_eq!(resolve::script_argument(Interpreter::Powershell, &ps), None);
        let ps = args(&["powershell", "-NoProfile", "x.ps1"]);
        assert_eq!(resolve::script_argument(Interpreter::Powershell, &ps), None);

        let node = |list: &[&str]| {
            resolve::script_argument(Interpreter::Node, &args(list)).map(str::to_string)
        };
        assert_eq!(node(&["node", "server.js"]).as_deref(), Some("server.js"));
        assert_eq!(
            node(&[
                "node",
                "--max-old-space-size=512",
                "-r",
                "dotenv/config",
                "server.js",
                "--port",
                "1"
            ])
            .as_deref(),
            Some("server.js")
        );
        assert_eq!(node(&["node", "--", "-odd.js"]).as_deref(), Some("-odd.js"));
        assert_eq!(node(&["node", "-e", "x"]), None);
        assert_eq!(node(&["node"]), None);
    }

    /// The verbatim and UNC forms of the same file compare equal once both
    /// are canonical (the old text comparison turned `\\?\UNC\srv` into
    /// `UNC/srv`, which never matched).
    #[cfg(windows)]
    #[test]
    fn verbatim_paths_compare_as_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.js"), "").unwrap();
        let verbatim = std::fs::canonicalize(dir.path().join("app.js")).unwrap();
        let plain =
            std::path::PathBuf::from(verbatim.to_str().unwrap().trim_start_matches(r"\\?\"));
        assert_ne!(plain.display().to_string(), verbatim.display().to_string());
        assert_eq!(
            std::fs::canonicalize(&plain).unwrap(),
            std::fs::canonicalize(&verbatim).unwrap()
        );
    }
}
