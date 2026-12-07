//! N8 Tray: the tray icon, its menu and the window, around `traybay-core`'s
//! host. Rust owns every decision; the window only shows the host's snapshot
//! and sends the few commands its capability allows.
#![windows_subsystem = "windows"]

mod badge;
mod commands;
mod hub;
mod logs;
mod open;
mod recent;
mod report;
mod state;
mod tray;
mod updater;

use std::time::{Duration, Instant};

use tauri::{Emitter, Manager, RunEvent};
use tracing::{error, info, warn};
use traybay_core::folders::Folders;
use traybay_core::host::{self, Event, Options};
use traybay_platform::autostart;

use crate::state::AppState;

/// Command-line options.
#[derive(Debug, Default)]
struct Args {
    /// Ask the running N8 Tray to exit (apps keep running).
    exit: bool,
    /// Started at sign-in.
    autostart: bool,
    /// Close the running N8 Tray's window.
    hide: bool,
    /// Open the window once started (WebDriver tests start N8 Tray this way).
    show: bool,
    /// Wait for this process to exit first (Restart N8 Tray).
    restart_after: Option<u32>,
    /// Test builds only: install the update the feed offers, as a click on
    /// Install would, once started (the macOS and Linux update tests).
    #[cfg(feature = "e2e")]
    install_update: bool,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--exit" | "-Exit" => args.exit = true,
            "--autostart" => args.autostart = true,
            "--hide" => args.hide = true,
            "--show" => args.show = true,
            #[cfg(feature = "e2e")]
            "--install-update" => args.install_update = true,
            "--restart-after" => args.restart_after = it.next().and_then(|p| p.parse().ok()),
            _ => {}
        }
    }
    args
}

/// On Wayland a window cannot be put at a screen position, so it would open
/// wherever the compositor likes instead of by the panel. Under XWayland it can,
/// so GDK is told to try X11 first and Wayland after it: a session with no
/// X server still starts, on Wayland, where the compositor places the window.
/// This is GDK's own call before GTK starts, not the `GDK_BACKEND` variable,
/// which every child (the hosted apps, the browser that opens a link, the copy
/// that restarts) would inherit. A user's own `GDK_BACKEND` still wins.
#[cfg(target_os = "linux")]
fn prefer_x11_on_wayland() {
    if std::env::var_os("GDK_BACKEND").is_none() {
        gdk::set_allowed_backends("x11,wayland");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    prefer_x11_on_wayland();
    let args = parse_args();
    let Some(folders) = Folders::from_env() else {
        eprintln!("N8 Tray: no home folder; set HOME or USERPROFILE");
        std::process::exit(2);
    };
    let _log_guard = logs::init(&folders.logs);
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

    // `--exit` with no N8 Tray running has nothing to do. With one running,
    // the single-instance plugin hands it the arguments and this copy ends.
    if (args.exit || args.hide) && host_is_free(&folders) {
        return;
    }

    let folders_for_setup = folders.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // Starting N8 Tray again opens its window; `--hide` closes it and
            // `--exit` ends the running copy.
            if argv.iter().any(|a| a == "--exit" || a == "-Exit") {
                info!("Asked to exit by another copy of N8 Tray");
                state::shutdown(app);
                app.exit(0);
            } else if argv.iter().any(|a| a == "--hide") {
                hub::hide(app);
            } else {
                hub::show(app, None, None);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        // Used from Rust only (updater.rs); the window has no updater permission.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::module_action,
            commands::open_item,
            commands::hide_window,
            commands::app_icon,
            commands::set_setting,
            commands::set_window_height,
            commands::set_memory_warning,
            commands::host_command,
            commands::open_host,
            commands::open_update,
            commands::install_update,
            commands::history,
            commands::recent_warnings,
            commands::status_text,
            commands::fit_window,
            commands::initial_view,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            // A tray app: no Dock icon and no app menu on macOS.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            app.manage(AppState::default());
            tray::create(&handle)?;

            let mut options = Options::new(folders_for_setup.clone());
            options.check_updates = true;
            // A trial run in its own folders never touches the real sign-in entry.
            if !folders_for_setup.isolated {
                options.autostart_command = std::env::current_exe()
                    .ok()
                    .map(|exe| autostart::command_for(&exe, &["--autostart"]));
            }
            let events = handle.clone();
            let started = host::start(options, move |event| match event {
                Event::Snapshot(snapshot) => {
                    *events.state::<AppState>().latest.lock().unwrap() = Some(snapshot.clone());
                    let _ = events.emit_to("hub", "snapshot", &*snapshot);
                    tray::update(&events, &snapshot);
                    hub::snapshot_changed(&events, snapshot.settings.window_height_px);
                }
                Event::Notify { title, body } => {
                    use tauri_plugin_notification::NotificationExt;
                    info!("Notification: {title}: {body}");
                    if let Err(e) = events
                        .notification()
                        .builder()
                        .title(&title)
                        .body(&body)
                        .show()
                    {
                        warn!("The notification could not be shown: {e}");
                    }
                }
            });
            match started {
                Ok(host) => {
                    *handle.state::<AppState>().host.lock().unwrap() = Some(host);
                    // Start-up touches far more memory than an idle tray keeps.
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_secs(30));
                        traybay_platform::memory::trim_own_working_set();
                    });
                    if args.show {
                        hub::show(&handle, None, None);
                    }
                    #[cfg(feature = "e2e")]
                    if args.install_update {
                        // The copy that restarts after the update gets the
                        // same arguments and finds nothing newer: a no-op.
                        updater::install_if_newer(&handle);
                    }
                    info!(
                        "N8 Tray {} started{}",
                        traybay_core::VERSION,
                        if args.autostart { " at sign-in" } else { "" }
                    );
                }
                Err(e) => {
                    error!("N8 Tray cannot start: {e}");
                    handle.exit(1);
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(e) => {
            error!("N8 Tray could not start its window system: {e}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::ExitRequested { code, api, .. } = event {
            // Closing the last window is not exiting: the tray stays.
            if code.is_none() {
                api.prevent_exit();
            } else {
                state::shutdown(app);
            }
        }
    });
}

/// Whether no N8 Tray holds the host lock.
fn host_is_free(folders: &Folders) -> bool {
    match &folders.run {
        Some(run) => matches!(traybay_core::lease::HostLock::acquire(run), Ok(Some(_))),
        None => true,
    }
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
    warn!("The previous N8 Tray (pid {pid}) did not exit within {limit:?}");
}

#[cfg(test)]
mod tests {
    /// The backend choice must never reach a child process: no re-exec and no
    /// `GDK_BACKEND` set from here (reading the user's own is fine).
    #[test]
    fn main_does_not_re_exec_or_set_the_backend_variable() {
        let source = include_str!("main.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        let var = ["GDK", "_BACKEND"].concat();
        for banned in [
            format!(".env(\"{var}\""),
            format!("set_var(\"{var}\""),
            [".ex", "ec()"].concat(),
            ["CommandExt", ""].concat(),
        ] {
            assert!(!code.contains(&banned), "main.rs has {banned}");
        }
        assert!(code.contains("set_allowed_backends(\"x11,wayland\")"));
    }
}
