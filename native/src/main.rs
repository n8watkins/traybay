//! Traybay for Windows, the native shell: the same host as the Tauri app,
//! the same tray icon and menu, and a Slint window with no WebView
//! (docs/DECISIONS.md, D33). Since the switch (D47) it is what users get, as
//! `traybay.exe` in the install folder 0.6.x used: it runs in the user's real
//! folders, owns the sign-in entry and installs its own updates. A home of
//! its own (`TRAYBAY_HOME`) is still there for tests.
//!
//! The crate denies unsafe code and each of its own modules forbids it;
//! only Slint's generated code (`ui`) may allow it.
#![windows_subsystem = "windows"]
// The shell runs on Windows only for now; elsewhere it is compiled and
// tested, not run.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

// The tests render the widget gallery and the views on the headless
// platform, and build.rs compiles the gallery only with debug assertions.
#[cfg(all(test, not(debug_assertions)))]
compile_error!(
    "traybay-native's tests need debug assertions (the gallery is compiled only then): run `cargo test` without --release, or set `debug-assertions = true` for the profile"
);

mod args;
mod badge;
mod commands;
mod life;
mod logs;
mod notify;
mod open;
mod real_home;
mod recent;
mod report;
mod shell;
mod tray;
mod update;
mod view;
mod window;

/// Slint's generated code for `ui/main.slint`, in a module of its own.
mod ui {
    slint::include_modules!();
}

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tracing::{error, info, warn};
use traybay_core::PRODUCT_NAME;
use traybay_core::folders::Folders;
use traybay_platform::single::{self, Instance, Request};

/// The renderer when `TRAYBAY_RENDERER` names none (D33).
const DEFAULT_RENDERER: &str = "software";
/// The exit code after a panic on the UI thread.
const EXIT_PANIC: i32 = 101;
/// The exit code of a copy that is not the installed one, in the real home.
const EXIT_NOT_INSTALLED: i32 = 3;
/// How long a copy from before the rename that still runs gets to exit.
const OLD_COPY_EXIT_WAIT: Duration = Duration::from_secs(15);

#[cfg(not(windows))]
fn main() {
    gallery();
    eprintln!("{PRODUCT_NAME} runs on Windows only (docs/DECISIONS.md, D46).");
    std::process::exit(2);
}

/// `--gallery` and `--gallery-png <folder>` (debug builds only): the widget
/// gallery instead of Traybay, which then exits (`view::gallery`). It needs
/// no home and touches nothing of Traybay's.
fn gallery() {
    #[cfg(debug_assertions)]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let Some(code) = view::gallery::from_args(&args) {
            std::process::exit(code);
        }
    }
}

#[cfg(windows)]
fn main() {
    gallery();
    let args = args::parse(std::env::args().skip(1));
    // The user's folders, as the Tauri app reads them: `TRAYBAY_HOME` puts
    // everything under one folder (tests), and `TRAYBAY_RUN_DIR` and
    // `TRAYBAY_MODULES_DIR` override the two folders apps share (spec 2).
    let Some(folders) = Folders::from_env() else {
        eprintln!("{PRODUCT_NAME}: no home folder; set USERPROFILE or LOCALAPPDATA");
        std::process::exit(2);
    };
    // `--exit` and `--hide` only go to the running copy of this home, from
    // any exe (a script's `traybay --exit` included): nothing is written, so
    // they need neither the real-home check nor the log. With none running
    // there is nothing to do.
    if let Some(request) = forwarded(&args) {
        let wait = if request == Request::Exit {
            Duration::from_secs(15)
        } else {
            Duration::ZERO
        };
        single::send(&instance_name(&folders), request, wait);
        return;
    }
    // `--stop-app <id>` and `--start-app <id>` (installers, D63) ask the
    // running copy of this home and wait for its answer, from any exe and
    // without the log, as `--exit` does; with none running nothing changes.
    if let Some((op, app)) = app_request(&args) {
        let run = folders.run.clone().unwrap_or_default();
        let (code, message) = traybay_core::control::command(&run, op, Some(app));
        if code == 0 {
            println!("{message}");
        } else {
            eprintln!("{PRODUCT_NAME}: {message}");
        }
        std::process::exit(code);
    }
    // The real home is the installed exe's alone (`real_home`): a copy from
    // anywhere else would take over the user's apps, sign-in entry and
    // folders. Checked before anything is written, the log included.
    if !folders.isolated && !args.real_home {
        let exe = std::env::current_exe().unwrap_or_default();
        let recorded = traybay_platform::install::installed_location(PRODUCT_NAME);
        let local = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from);
        if !real_home::exe_may_use_real_home(&exe, recorded.as_deref(), local.as_deref()) {
            let text = real_home::refusal(&exe);
            eprintln!("{PRODUCT_NAME}: {text}");
            traybay_platform::window::warn_box(PRODUCT_NAME, &text);
            std::process::exit(EXIT_NOT_INSTALLED);
        }
    }
    let log_guard = logs::init(&folders.logs);
    // A panic on any thread goes to the log with where it happened (the app
    // has no console); the host thread then shows it and starts again.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        error!(
            "Panic on thread {}: {info}",
            thread.name().unwrap_or("unnamed")
        );
        default_hook(info);
    }));

    if let Some(pid) = args.restart_after {
        wait_for_exit(pid, Duration::from_secs(15));
    }

    let name = instance_name(&folders);

    if let Err(e) = select_backend() {
        error!("{PRODUCT_NAME} could not start its window system: {e}");
        std::process::exit(1);
    }
    // Taken once the backend is selected, so a request from a later copy
    // can be posted to the event loop from the start.
    let Some(instance) = Instance::acquire(&name, |request| {
        shell::defer(move |s| s.on_request(request));
    }) else {
        // Starting Traybay again opens its window.
        single::send(&name, Request::Show, Duration::ZERO);
        return;
    };
    if !instance.checked() {
        warn!("Could not tell whether another copy runs; starting as the first one");
    }

    // Counted only by the copy that holds the single-instance name: a launch
    // that forwards to the running copy never counts. A start counts as
    // failed until its event loop has run for update::HEALTHY_AFTER.
    keep_log(log_guard);
    let guard = update::begin_start(&folders);
    let counted = guard.is_some();
    let failed_before = guard.as_ref().map_or(0, |g| g.failed_before());
    *lock(&START) = guard;
    // A sign-out, restart or shut down, or an installer closing Traybay
    // through the Restart Manager, ends this process on purpose, however soon
    // after the start, safe mode's check included: it stops as Exit does
    // (Windows sends WM_ENDSESSION first).
    if !traybay_platform::session::watch_end(on_session_end) {
        warn!("The end of the Windows session cannot be watched");
    }
    // Safe mode, before anything else that could fail: after two failed
    // starts, a newer signed version is installed even with checks off.
    let rescue = if counted {
        update::run_safe_mode(&folders, failed_before)
    } else {
        None
    };
    if let Some(installer) = rescue {
        // No host has started, so nothing holds host.lock or the lease.
        match update::start_safe_mode_setup(&folders, installer) {
            Ok(()) => {
                info!("{PRODUCT_NAME} exits for the update's setup (safe mode)");
                exit_now(0);
            }
            Err(e) => warn!("Safe mode: the setup did not start ({e}); starting normally"),
        }
    }
    if update::test_fail_start(failed_before) {
        exit_now(EXIT_PANIC);
    }
    update::cleanup_in_background();

    // The move from the install of before the rename (docs/NATIVE-SWITCH.md,
    // section 5; removed in R3): a copy of it still running is asked to exit
    // through its single-instance names, Traybay's files move from the old
    // data folder (journaled; every start goes on with an unfinished one),
    // the old folder then goes to the Recycle Bin when only the old
    // install's own files are left in it, and the old sign-in value goes when it starts
    // our old exe. Before the host starts, so the host reads the moved
    // settings.
    let migrated = traybay_core::migrate::first_start(
        &folders,
        OLD_COPY_EXIT_WAIT,
        &mut update::migration_crash_hook(),
    );

    shell::install(folders.clone());
    // From here `main` runs the event loop (or exits on an error first), so
    // a stop posted to it is carried out.
    LOOP_WILL_RUN.store(true, Ordering::SeqCst);
    match shell::start_host(&folders, &migrated) {
        Ok(host) => shell::with(|s| s.set_host(host)),
        Err(e) => {
            error!("{PRODUCT_NAME} cannot start: {e}");
            exit_now(1);
        }
    }
    // What the install of before the rename left that Traybay never uses:
    // the Tauri window's WebView data and the old install folder.
    traybay_core::migrate::leftovers::remove_in_background(&folders);
    // The tray icon needs the event loop; it is created on its first turn.
    shell::defer(|s| s.create_tray());
    if args.show {
        shell::defer(|s| s.show(None));
    }
    // Test builds only: CI installs the update as a click would.
    if cfg!(feature = "test-updates") && args.install_update {
        shell::defer(|s| s.install_update());
    }
    // Healthy once the event loop has run this long: the count goes back to
    // zero. Until then a crash, a panic or an error exit leaves it raised.
    let healthy = slint::Timer::default();
    healthy.start(slint::TimerMode::SingleShot, update::HEALTHY_AFTER, || {
        if let Some(g) = lock(&START).take() {
            match g.healthy() {
                Ok(()) => info!("Started cleanly; the start counter is reset"),
                Err(e) => warn!("The start counter could not be reset: {e}"),
            }
        }
    });
    info!(
        "{PRODUCT_NAME} {} started (native shell, {} renderer, {} {}){}",
        traybay_core::VERSION,
        renderer(),
        if folders.isolated {
            "home of its own"
        } else {
            "home"
        },
        folders.base().display(),
        if args.autostart { " at sign-in" } else { "" }
    );

    // A panic on this thread (a bug in the shell) unwinds out of the event
    // loop to here, where nothing of the shell is borrowed any more: the
    // host is stopped and the tray icon removed as on a normal exit.
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        slint::run_event_loop_until_quit,
    ));
    let mut code = match ran {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            error!("The event loop ended with an error: {e}");
            1
        }
        Err(_) => {
            error!("The UI thread panicked; stopping the host and removing the tray icon");
            EXIT_PANIC
        }
    };
    EXITING.store(true, Ordering::SeqCst);
    // Take things apart here, while the other threads are alive: the host is
    // stopped and joined, the tray icon leaves the notification area, then
    // the single-instance name is released. Then leave without running the
    // thread-locals' destructors, which would do this during teardown.
    let closed = std::panic::catch_unwind(|| {
        shell::take().map(|shell| {
            let code = shell.exit_code();
            shell.close();
            code
        })
    });
    match closed {
        Ok(Some(shell_code)) if code == 0 => code = shell_code,
        Ok(_) => {}
        Err(_) => {
            error!("Closing the shell panicked too");
            code = EXIT_PANIC;
        }
    }
    drop(healthy);
    drop(instance);
    info!("{PRODUCT_NAME} exited ({code})");
    exit_now(code);
}

/// This start's counter until it is healthy (`update::HEALTHY_AFTER`) or
/// the process ends.
static START: Mutex<Option<n8_update::StartGuard>> = Mutex::new(None);
/// The log's writer, flushed by [`exit_now`].
static LOG: Mutex<Option<tracing_appender::non_blocking::WorkerGuard>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn keep_log(guard: Option<tracing_appender::non_blocking::WorkerGuard>) {
    *lock(&LOG) = guard;
}

/// The process ends on purpose before the start was healthy (Exit, Restart,
/// an update's setup, another copy's `--exit`, the end of the Windows
/// session): the start's count is taken back. An error or a panic leaves it
/// raised for safe mode.
fn ended_on_purpose() {
    if let Some(g) = lock(&START).take()
        && let Err(e) = g.abandon()
    {
        warn!("The start counter could not be reset: {e}");
    }
}

/// How long the end of the session waits for the UI thread to stop the host
/// and exit, and at most how much longer once `main` is taking the shell
/// apart. Windows waits about 5 s at a sign-out before it offers to end the
/// apps that hold it up, so both together stay under that; a stop takes a
/// few milliseconds.
const SESSION_END_LIMIT: Duration = Duration::from_secs(3);
const SESSION_END_GRACE: Duration = Duration::from_millis(1500);

/// Whether `main` will run the event loop, so a stop posted to it is carried
/// out: set once the shell is installed. Before that (safe mode's check, the
/// start of its setup) no host or tray icon exists yet.
static LOOP_WILL_RUN: AtomicBool = AtomicBool::new(false);
/// Whether `main` has begun to exit (the event loop ended, or [`exit_now`]).
static EXITING: AtomicBool = AtomicBool::new(false);

/// The end of the Windows session, or an installer closing Traybay (on the
/// session thread, while Windows waits).
///
/// Once the event loop runs (or is about to), the UI thread stops as on
/// Exit: the host stops (its lock released, apps keep running), the tray
/// icon goes, the log is written out and the process exits, which also ends
/// this thread. It must not return before that: at the end of a session
/// Windows may end the process as soon as it does. If the UI thread has not
/// exited within [`SESSION_END_LIMIT`] (it is stuck), this thread exits the
/// process, after [`SESSION_END_GRACE`] more if `main` is already taking
/// things apart.
///
/// Before the event loop (safe mode's check, up to 2 min) nothing would
/// carry out a posted stop and there is no host yet: the process exits from
/// here at once. Either way the start is taken back, as an end on purpose.
fn on_session_end(end: traybay_platform::session::End) {
    info!("{end}; {PRODUCT_NAME} stops as on Exit");
    if LOOP_WILL_RUN.load(Ordering::SeqCst) {
        shell::end_session();
        std::thread::sleep(SESSION_END_LIMIT);
        if EXITING.load(Ordering::SeqCst) {
            // `main` is closing the shell and exits by itself.
            std::thread::sleep(SESSION_END_GRACE);
        }
        warn!("{PRODUCT_NAME} did not stop within {SESSION_END_LIMIT:?}; exiting now");
    }
    exit_now(0);
}

/// Ends the process now with `code` (0 is an end on purpose), after the log
/// is written out. Nothing else is taken apart: the caller has done what it
/// needs (the update's hand-off removes the tray icon first).
pub fn exit_now(code: i32) -> ! {
    EXITING.store(true, Ordering::SeqCst);
    if code == 0 {
        ended_on_purpose();
    }
    drop(lock(&LOG).take());
    std::process::exit(code);
}

/// `TRAYBAY_RENDERER`: `software` or `skia-software`, for measuring. A
/// renderer this build lacks falls back to the default.
fn renderer() -> String {
    match std::env::var("TRAYBAY_RENDERER") {
        Ok(name) if renderer_built(&name) => name,
        _ => DEFAULT_RENDERER.into(),
    }
}

/// Whether this build has the renderer (its Cargo feature).
#[allow(
    clippy::match_like_matches_macro,
    reason = "one line per renderer and its feature reads best"
)]
fn renderer_built(name: &str) -> bool {
    match name {
        "software" => cfg!(feature = "software"),
        "skia-software" => cfg!(feature = "skia-software"),
        _ => false,
    }
}

/// The winit backend with the chosen renderer. Every window is created off
/// screen, not activated, owned by a hidden window (so it never has a
/// taskbar button or an Alt-Tab entry, not even while it is created) and
/// without a frame; the shell then shows and places it through Win32.
fn select_backend() -> Result<(), slint::PlatformError> {
    #[cfg(windows)]
    let owner = traybay_platform::window::create_owner();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer())
        .with_winit_window_attributes_hook(move |attributes| {
            use slint::winit_030::winit::dpi::PhysicalPosition;
            let attributes = attributes
                .with_active(false)
                .with_resizable(false)
                .with_decorations(false)
                .with_position(PhysicalPosition::new(-32000, -32000));
            #[cfg(windows)]
            {
                use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
                let attributes = attributes.with_skip_taskbar(true);
                match owner {
                    Some(owner) => attributes.with_owner_window(owner),
                    None => attributes,
                }
            }
            #[cfg(not(windows))]
            attributes
        })
        .select()
}

/// The request this launch only passes on to the running copy, if any:
/// `--exit` (first, as before) or `--hide`. Such a launch writes nothing,
/// so it runs from any exe, the real-home check aside (`real_home`).
fn forwarded(args: &args::Args) -> Option<Request> {
    if args.exit {
        Some(Request::Exit)
    } else if args.hide {
        Some(Request::Hide)
    } else {
        None
    }
}

/// `--stop-app <id>` or `--start-app <id>`, stop first.
fn app_request(args: &args::Args) -> Option<(traybay_core::control::Op, &str)> {
    use traybay_core::control::Op;
    match (&args.stop_app, &args.start_app) {
        (Some(app), _) => Some((Op::StopApp, app)),
        (None, Some(app)) => Some((Op::StartApp, app)),
        (None, None) => None,
    }
}

/// The single-instance name: one per Traybay home, so two test homes never
/// meet. The names of before the rename are checked at start
/// (`traybay_core::migrate::ask_old_copies_to_exit`).
pub fn instance_name(folders: &Folders) -> String {
    let key = folders
        .run
        .as_deref()
        .unwrap_or_else(|| folders.base())
        .to_string_lossy()
        .to_lowercase();
    format!("Traybay-{:016x}", traybay_core::util::fnv1a(key.as_bytes()))
}

/// Waits for a process to exit (the copy that is restarting).
fn wait_for_exit(pid: u32, limit: Duration) {
    let end = Instant::now() + limit;
    let mut processes = traybay_platform::process::Processes::new();
    while Instant::now() < end {
        let running = processes
            .snapshot()
            .map(|s| s.processes.iter().any(|p| p.pid == pid))
            .unwrap_or(false);
        if !running {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    warn!("The previous {PRODUCT_NAME} (pid {pid}) did not exit within {limit:?}");
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use traybay_core::model::HostSnapshot;

    use super::*;

    /// A snapshot from `native/fixtures/<name>.json`, its icons made
    /// absolute (`view::gallery::fixture`).
    pub fn fixture(name: &str) -> HostSnapshot {
        crate::view::gallery::fixture(name).unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn fixture_names() -> Vec<String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .strip_suffix(".json")
                    .map(String::from)
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn every_fixture_reads() {
        let names = fixture_names();
        assert!(names.len() >= 8, "{names:?}");
        for name in names {
            fixture(&name);
        }
    }

    /// Every app icon a fixture names is one of the spec's examples, found
    /// and drawn as the window draws it, with no view rewriting the path.
    #[test]
    fn every_fixtures_icons_load() {
        let mut icons = crate::view::icons::Icons::default();
        let mut seen = 0;
        for name in fixture_names() {
            for app in fixture(&name).apps {
                let Some(icon) = app.icon.as_deref() else {
                    continue;
                };
                assert!(Path::new(icon).is_absolute(), "{name}: {icon}");
                let image = icons.get(Some(icon));
                assert!(image.size().width > 0, "{name}: {icon} did not load");
                seen += 1;
            }
        }
        assert!(seen > 10, "{seen}");
    }

    /// `traybay --exit` and `--hide` are passed on before the real-home check,
    /// from any exe; every other launch goes on to it.
    #[test]
    fn only_exit_and_hide_are_passed_on() {
        let parse = |line: &str| args::parse(line.split_whitespace().map(String::from));
        assert_eq!(forwarded(&parse("--exit")), Some(Request::Exit));
        assert_eq!(forwarded(&parse("-Exit")), Some(Request::Exit));
        assert_eq!(forwarded(&parse("--hide")), Some(Request::Hide));
        assert_eq!(forwarded(&parse("--hide --exit")), Some(Request::Exit));
        for line in [
            "",
            "--show",
            "--autostart",
            "--real-home",
            "--install-update",
        ] {
            assert_eq!(forwarded(&parse(line)), None, "{line}");
        }
    }

    #[test]
    fn stop_app_and_start_app_are_requests() {
        use traybay_core::control::Op;
        let parse = |line: &str| args::parse(line.split_whitespace().map(String::from));
        let stop = parse("--stop-app n8hotkeys");
        assert_eq!(app_request(&stop), Some((Op::StopApp, "n8hotkeys")));
        let start = parse("--start-app n8hotkeys");
        assert_eq!(app_request(&start), Some((Op::StartApp, "n8hotkeys")));
        assert_eq!(app_request(&parse("--show")), None);
    }

    #[test]
    fn each_home_has_its_own_instance_name() {
        let a = instance_name(&Folders::under(Path::new("/tmp/n8-a")));
        let b = instance_name(&Folders::under(Path::new("/tmp/n8-b")));
        assert_ne!(a, b);
        assert_eq!(a, instance_name(&Folders::under(Path::new("/tmp/n8-a"))));
        // Windows paths are not case sensitive.
        assert_eq!(
            instance_name(&Folders::under(Path::new("/TMP/N8-A"))),
            instance_name(&Folders::under(Path::new("/tmp/n8-a")))
        );
        // The kernel objects are `Local\<name>-instance` and the like: a
        // name of its own, without the separator a kernel name may not hold.
        assert_eq!(a.len(), "Traybay-".len() + 16, "{a}");
        assert!(!a.contains('\\') && !a.contains('/'));
    }

    /// The native shell of before the rename named its instance the same
    /// way, with its own prefix, so the move finds an old copy of the same
    /// home by name, and the two names never meet. (The Tauri app's names,
    /// `<TAURI_IDENTIFIER>-sim` and the like, have another form.)
    #[test]
    fn the_names_never_meet_the_old_ones() {
        use traybay_core::migrate::{OLD_INSTANCE_PREFIX, TAURI_IDENTIFIER, old_instance_name};
        for home in ["/tmp/a", "C:\\Users\\x\\AppData\\Local\\Traybay"] {
            let folders = Folders::under(Path::new(home));
            let ours = instance_name(&folders);
            let old = old_instance_name(folders.run.as_deref().unwrap());
            assert_eq!(
                old.strip_prefix(OLD_INSTANCE_PREFIX),
                ours.strip_prefix("Traybay-"),
                "the same hash of the same folder"
            );
            assert_ne!(ours, old);
            assert!(!ours.starts_with(TAURI_IDENTIFIER));
        }
    }

    #[test]
    fn the_default_renderer_is_compiled_in() {
        assert!(renderer_built(DEFAULT_RENDERER), "{DEFAULT_RENDERER}");
        assert!(!renderer_built("femtovg"));
        assert_eq!(
            renderer_built("skia-software"),
            cfg!(feature = "skia-software")
        );
    }
}
