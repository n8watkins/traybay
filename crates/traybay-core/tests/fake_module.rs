//! The host end to end against the conformance kit's fake module: real
//! processes, real status files and HTTP, real Job Objects on Windows, in
//! temporary folders.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;
use traybay_core::folders::Folders;
use traybay_core::host::{self, Command as HostCommand, Event, HostHandle, Options};
use traybay_core::model::{AppView, HostSnapshot, LevelName};
use traybay_core::settings::UpdateMode;

/// CI runners can be slow; nothing here normally takes more than a few seconds.
const DEADLINE: Duration = Duration::from_secs(60);

/// Builds the fake module once and returns its path.
fn fake_module() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let output = Command::new(cargo)
            .args([
                "build",
                "--locked",
                "-p",
                "traybay-conformance",
                "--bin",
                "traybay-fake-module",
                "--message-format=json",
            ])
            .stderr(Stdio::inherit())
            .output()
            .expect("cargo runs");
        assert!(output.status.success(), "the fake module builds");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
            .find(|p| p.file_stem().is_some_and(|s| s == "traybay-fake-module"))
            .expect("cargo names the fake module's executable")
    })
}

/// Every line the hosts of this test binary log (at debug and above), with
/// when it came; a test reads the lines that name its own app id.
static LOG: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());

/// Sends the host's log to [`LOG`], once per test binary.
fn capture_log() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        struct Capture;
        impl std::io::Write for Capture {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                let text = String::from_utf8_lossy(buf);
                let mut log = LOG.lock().unwrap_or_else(|p| p.into_inner());
                for line in text.lines().filter(|l| !l.trim().is_empty()) {
                    log.push((Instant::now(), line.trim_end().to_string()));
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let subscriber = tracing_subscriber::fmt()
            .with_writer(|| Capture)
            .with_ansi(false)
            .with_target(false)
            .without_time()
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

/// The log lines that contain `text`, with when each came.
fn log_lines(text: &str) -> Vec<(Instant, String)> {
    LOG.lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .filter(|(_, line)| line.contains(text))
        .cloned()
        .collect()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Tray {
    _dir: TempDir,
    folders: Folders,
    host: Option<HostHandle>,
    latest: Arc<Mutex<Option<Arc<HostSnapshot>>>>,
    notices: Arc<Mutex<Vec<String>>>,
    /// D14's restart delays unless a test shortens them.
    restart_delays: Option<[Duration; 3]>,
    /// A sign-in entry of the test's own, when the test follows it.
    sign_in: Option<SignIn>,
}

/// A start-at-sign-in entry in a place of the test's own: a folder elsewhere,
/// a registry key under HKCU on Windows; never the user's real entry.
struct SignIn {
    location: traybay_platform::autostart::Location,
    command: String,
    _dir: Option<TempDir>,
}

impl SignIn {
    fn new(name: &str) -> SignIn {
        use traybay_platform::autostart::Location;
        let command = traybay_platform::autostart::command_for(
            Path::new("/apps/Traybay/traybay.exe"),
            &["--autostart"],
        );
        #[cfg(windows)]
        let (location, dir) = (
            Location::RegistryKey(format!(
                "Software\\TraybayTests\\Run{}{name}",
                std::process::id()
            )),
            None,
        );
        #[cfg(not(windows))]
        let (location, dir) = {
            let _ = name;
            let dir = tempfile::tempdir().unwrap();
            (Location::Folder(dir.path().to_path_buf()), Some(dir))
        };
        SignIn {
            location,
            command,
            _dir: dir,
        }
    }

    fn state(&self) -> traybay_platform::autostart::Autostart {
        traybay_platform::autostart::state(&self.location, &self.command).unwrap()
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        let _ = traybay_platform::autostart::disable(&self.location, &self.command);
        #[cfg(windows)]
        if let traybay_platform::autostart::Location::RegistryKey(path) = &self.location {
            let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            let _ = hkcu.delete_subkey_all(path);
            // The shared parent; fails harmlessly while another test uses it.
            let _ = hkcu.delete_subkey("Software\\TraybayTests");
        }
    }
}

impl Tray {
    fn start() -> Tray {
        Tray::with(None, None)
    }

    /// A tray whose host restarts a crashed app after `restart_delays`.
    fn start_with_restart_delays(restart_delays: Option<[Duration; 3]>) -> Tray {
        Tray::build(None, None, restart_delays)
    }

    /// A tray whose settings file holds `settings` (when given) before the
    /// host starts, following the sign-in entry `sign_in` (when given).
    fn with(settings: Option<&str>, sign_in: Option<SignIn>) -> Tray {
        Tray::build(settings, sign_in, None)
    }

    fn build(
        settings: Option<&str>,
        sign_in: Option<SignIn>,
        restart_delays: Option<[Duration; 3]>,
    ) -> Tray {
        capture_log();
        let dir = tempfile::tempdir().unwrap();
        let folders = Folders::under(dir.path());
        std::fs::create_dir_all(&folders.modules).unwrap();
        if let Some(settings) = settings {
            std::fs::write(&folders.settings_file, settings).unwrap();
        }
        let mut tray = Tray {
            _dir: dir,
            folders,
            host: None,
            latest: Arc::new(Mutex::new(None)),
            notices: Arc::new(Mutex::new(Vec::new())),
            restart_delays,
            sign_in,
        };
        tray.start_host();
        tray
    }

    fn start_host(&mut self) {
        let mut options = Options::new(self.folders.clone());
        if let Some(sign_in) = &self.sign_in {
            options.autostart_command = Some(sign_in.command.clone());
            options.autostart_location = sign_in.location.clone();
        }
        options.tick = Duration::from_millis(200);
        options.sample_open = Duration::from_millis(500);
        options.sample_closed = Duration::from_millis(500);
        if let Some(delays) = self.restart_delays {
            options.restart_delays = delays;
        }
        let latest = Arc::clone(&self.latest);
        let notices = Arc::clone(&self.notices);
        let host = host::start(options, move |event| match event {
            Event::Snapshot(s) => *latest.lock().unwrap() = Some(s),
            Event::Notify { title, body } => {
                notices.lock().unwrap().push(format!("{title}: {body}"))
            }
        })
        .expect("the host starts");
        self.host = Some(host);
    }

    fn stop_host(&mut self) {
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
    }

    fn run_dir(&self) -> PathBuf {
        self.folders.run.clone().unwrap()
    }

    fn send(&self, command: HostCommand) {
        self.host.as_ref().unwrap().send(command);
    }

    fn action(&self, app: &str, action: &str, component: Option<&str>) {
        self.send(HostCommand::Action {
            app: app.into(),
            action: action.into(),
            component: component.map(str::to_string),
        });
    }

    fn write_manifest(&self, id: &str, manifest: serde_json::Value) {
        std::fs::write(
            self.folders.modules.join(format!("{id}.json")),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
    }

    /// Waits until the snapshot satisfies `check`, and returns it.
    fn wait(&self, what: &str, check: impl Fn(&HostSnapshot) -> bool) -> Arc<HostSnapshot> {
        let end = Instant::now() + DEADLINE;
        while Instant::now() < end {
            // The lock is released before `check` runs: an assertion that
            // fails inside it must not poison the snapshot for the host's
            // thread and for `Drop`, which turned one failed check into an
            // abort of the whole test binary (STATUS_STACK_BUFFER_OVERRUN on
            // Windows) that named no test.
            let latest = self.latest.lock().unwrap().clone();
            if let Some(s) = latest
                && check(&s)
            {
                return s;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let last = self.latest.lock().unwrap().clone();
        panic!(
            "timed out waiting for {what}; last snapshot: {}",
            serde_json::to_string_pretty(&last.as_deref()).unwrap()
        );
    }

    fn wait_app(&self, id: &str, what: &str, check: impl Fn(&AppView) -> bool) -> AppView {
        let snapshot = self.wait(what, |s| s.apps.iter().any(|a| a.id == id && check(a)));
        snapshot.apps.iter().find(|a| a.id == id).unwrap().clone()
    }

    /// Waits until `count` notifications contain `text`.
    fn wait_notices(&self, what: &str, text: &str, count: usize) {
        let end = Instant::now() + DEADLINE;
        loop {
            let notices = self.notices.lock().unwrap().clone();
            if notices.iter().filter(|n| n.contains(text)).count() >= count {
                return;
            }
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}: {notices:?}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn lease(&self) -> Option<traybay_contract::lease::Lease> {
        let text = std::fs::read_to_string(self.run_dir().join("host.json")).ok()?;
        traybay_contract::lease::parse(&text)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // End every process the host attributed to an app, so no fake outlives a test.
        // A poisoned lock is read anyway: a panic here, while a failed test
        // unwinds, would abort every test in the binary.
        let pids: Vec<u32> = self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|s| {
                s.apps
                    .iter()
                    .flat_map(|a| a.processes.iter())
                    .filter(|p| p.verdict == "verified" || p.verdict == "unreported")
                    .map(|p| p.pid)
                    .collect()
            })
            .unwrap_or_default();
        self.stop_host();
        for pid in pids {
            let _ = traybay_platform::signal::force_stop(pid);
        }
    }
}

/// A manifest whose `run` starts the fake module.
fn fake_manifest(
    id: &str,
    status: serde_json::Value,
    args: &[&str],
    extra: serde_json::Value,
) -> serde_json::Value {
    let exe = fake_module();
    let mut args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    args.extend([
        "--id".into(),
        id.into(),
        "--exit-after-seconds".into(),
        "300".into(),
    ]);
    let mut manifest = json!({
        "contract": 3,
        "id": id,
        "name": format!("Fake {id}"),
        "version": "1.0.0",
        "installDir": exe.parent().unwrap().display().to_string(),
        "status": status,
        "run": { "program": exe.file_name().unwrap().to_string_lossy(), "args": args },
    });
    if let (Some(m), Some(e)) = (manifest.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            if k == "run" {
                for (rk, rv) in v.as_object().unwrap() {
                    m["run"][rk] = rv.clone();
                }
            } else {
                m.insert(k.clone(), v.clone());
            }
        }
    }
    manifest
}

/// A fake module started by the test, not the host, with its output lines.
struct External {
    child: Child,
    lines: Receiver<String>,
}

impl External {
    fn start(run_dir: &Path, args: &[&str]) -> External {
        let mut command = Command::new(fake_module());
        command.args(args);
        External::spawn(command, run_dir)
    }

    /// Like [`External::start`], ignoring the polite stop request (SIGTERM;
    /// on Windows a windowless fake ignores the close request anyway).
    fn start_stubborn(run_dir: &Path, args: &[&str]) -> External {
        #[cfg(unix)]
        let command = {
            // An ignored signal stays ignored across exec.
            let mut command = Command::new("sh");
            command
                .arg("-c")
                .arg("trap '' TERM; exec \"$0\" \"$@\"")
                .arg(fake_module())
                .args(args);
            command
        };
        #[cfg(windows)]
        let command = {
            let mut command = Command::new(fake_module());
            command.args(args);
            command
        };
        External::spawn(command, run_dir)
    }

    fn spawn(mut command: Command, run_dir: &Path) -> External {
        let mut child = command
            .args(["--exit-after-seconds", "300"])
            .env("TRAYBAY_RUN_DIR", run_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        External { child, lines }
    }

    fn expect_line(&self, wanted: &str, within: Duration) {
        let end = Instant::now() + within;
        let mut seen = Vec::new();
        while Instant::now() < end {
            if let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                if line == wanted {
                    return;
                }
                seen.push(line);
            }
        }
        panic!("the fake module never printed {wanted:?}; it printed {seen:?}");
    }
}

impl Drop for External {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn starts_an_http_app_runs_its_declared_actions_and_stops_it() {
    let tray = Tray::start();
    let port = free_port().to_string();
    tray.write_manifest(
        "fakehttp",
        fake_manifest(
            "fakehttp",
            json!({ "type": "http", "url": format!("http://127.0.0.1:{port}/traybay/v3/status"), "intervalSeconds": 1, "timeoutMs": 1000 }),
            &["--status", "http", "--port", &port, "--interval-seconds", "1"],
            json!({
                "run": { "stop": { "type": "http", "graceSeconds": 5 } },
                "actions": [
                    { "id": "refuse", "label": "Refuse", "type": "http" },
                    { "id": "fail", "label": "Fail", "type": "http" },
                    { "id": "engine.install", "label": "Set up {component}", "type": "http", "component": true, "progress": true }
                ],
                "autoStartDefault": true
            }),
        ),
    );

    // Started with the host (autoStartDefault), then ready with a verified tree.
    let app = tray.wait_app("fakehttp", "the HTTP app to be ready", |a| {
        a.state == "ready"
    });
    assert_eq!(app.level, LevelName::Ok);
    assert!(app.should_run && app.running);
    assert!(app.memory_mb.is_some_and(|m| m > 0.0));
    assert!(app.processes.iter().any(|p| p.verdict == "verified"));
    assert_eq!(app.components.len(), 1);
    let lease = tray.lease().expect("the lease is written");
    assert!(lease.hosting.contains(&"fakehttp".to_string()));
    assert_eq!(lease.pid, std::process::id());

    // Declared actions answer with their outcome; anything else is refused.
    tray.action("fakehttp", "refuse", None);
    tray.wait_app("fakehttp", "a refused outcome", |a| {
        a.last_outcome
            .as_ref()
            .is_some_and(|o| o.action == "refuse" && o.outcome == "refused")
    });
    tray.action("fakehttp", "fail", None);
    tray.wait_app("fakehttp", "a failed outcome", |a| {
        a.last_outcome
            .as_ref()
            .is_some_and(|o| o.action == "fail" && o.outcome == "failed")
    });
    tray.action("fakehttp", "engine.install", Some("engine"));
    tray.wait_app("fakehttp", "the job to start", |a| {
        a.last_outcome
            .as_ref()
            .is_some_and(|o| o.action == "engine.install" && o.outcome == "ok")
    });
    tray.action("fakehttp", "engine.install", Some("nope"));
    tray.wait_app("fakehttp", "an unknown component refused", |a| {
        a.last_outcome
            .as_ref()
            .is_some_and(|o| o.action == "engine.install" && o.outcome == "refused")
    });
    tray.action("fakehttp", "delete-everything", None);
    tray.wait_app("fakehttp", "an undeclared action refused", |a| {
        a.last_outcome
            .as_ref()
            .is_some_and(|o| o.action == "delete-everything" && o.outcome == "refused")
    });

    // Stop through POST /traybay/v3/actions/stop; not restarted, not a problem.
    tray.action("fakehttp", "stop", None);
    let app = tray.wait_app("fakehttp", "the app to stop", |a| {
        !a.running && a.pending.is_none()
    });
    assert_eq!(app.state, "stopped");
    assert_eq!(app.level, LevelName::Off);
    assert!(!app.should_run);
    std::thread::sleep(Duration::from_secs(6));
    let app = tray.wait_app("fakehttp", "the app to stay stopped", |_| true);
    assert!(!app.running, "a stop is not a crash");

    // Start again by hand.
    tray.action("fakehttp", "start", None);
    tray.wait_app("fakehttp", "the app to be ready again", |a| {
        a.state == "ready"
    });
}

#[test]
fn counts_hidden_children_and_restarts_after_a_crash() {
    let tray = Tray::start();
    tray.write_manifest(
        "fakefile",
        fake_manifest(
            "fakefile",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--children",
                "2",
                "--hide-children",
                "--interval-seconds",
                "1",
            ],
            json!({}),
        ),
    );
    let app = tray.wait_app("fakefile", "the app to be found", |_| true);
    assert_eq!(app.state, "stopped");
    assert!(!app.should_run, "autoStartDefault is false");

    tray.action("fakefile", "start", None);
    // The workers are counted although the app hides them. (On Windows each
    // also gets a conhost.exe, which is the app's too and counted as well.)
    let app = tray.wait_app("fakefile", "two unreported workers", |a| {
        a.state == "ready"
            && a.processes
                .iter()
                .filter(|p| p.verdict == "unreported" && p.name.starts_with("traybay-fake-mo"))
                .count()
                == 2
    });
    let root = app
        .processes
        .iter()
        .find(|p| p.verdict == "verified")
        .expect("the main process is verified")
        .pid;

    // A crash: the host restarts it after the first backoff (5 s).
    traybay_platform::signal::force_stop(root).unwrap();
    let app = tray.wait_app("fakefile", "the restart to be planned", |a| {
        a.summary.starts_with("Exited; restarting")
    });
    assert_eq!(app.level, LevelName::Attention);
    tray.wait_app("fakefile", "the app to run again", |a| {
        a.state == "ready"
            && a.processes
                .iter()
                .any(|p| p.verdict == "verified" && p.pid != root)
    });
}

/// N8 Hotkeys on 2026-12-13: its installer stopped it with its own `--stop`,
/// and Traybay restarted the old program 5 s later, racing the copy of the
/// new one. An app that says it is exiting on purpose (a last status with
/// `exiting: true`, spec 5.5) is stopped, not crashed: it is not restarted,
/// whatever its status transport, and Start runs it again.
#[test]
fn an_app_that_stops_itself_on_purpose_is_not_restarted() {
    let tray = Tray::start();
    let port = free_port().to_string();
    tray.write_manifest(
        "quitfile",
        fake_manifest(
            "quitfile",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--interval-seconds",
                "1",
                "--quit-after-seconds",
                "3",
            ],
            json!({ "autoStartDefault": true }),
        ),
    );
    tray.write_manifest(
        "quithttp",
        fake_manifest(
            "quithttp",
            json!({ "type": "http", "url": format!("http://127.0.0.1:{port}/traybay/v3/status"), "intervalSeconds": 1, "timeoutMs": 1000 }),
            &[
                "--status",
                "http",
                "--port",
                &port,
                "--interval-seconds",
                "1",
                "--quit-after-seconds",
                "3",
            ],
            json!({ "autoStartDefault": true }),
        ),
    );
    for id in ["quitfile", "quithttp"] {
        tray.wait_app(id, "the app to be ready", |a| a.state == "ready");
    }
    for id in ["quitfile", "quithttp"] {
        let app = tray.wait_app(id, "the app to stop itself", |a| !a.running);
        assert!(
            !app.summary.starts_with("Exited; restarting"),
            "{id}: a stop on purpose is not a crash: {}",
            app.summary
        );
    }
    // A crash would be restarted after 5 s (D14): wait past that.
    std::thread::sleep(Duration::from_secs(8));
    for id in ["quitfile", "quithttp"] {
        let app = tray.wait_app(id, "the app's row", |_| true);
        assert!(!app.running, "{id} was started again");
        assert_eq!(app.state, "stopped", "{id}");
        assert_eq!(app.level, LevelName::Off, "{id}");
        assert!(!app.should_run, "{id}");
        assert_eq!(app.summary, "Installed but not running", "{id}");
    }
    // Start runs it again.
    tray.action("quitfile", "start", None);
    tray.wait_app("quitfile", "the app to run again", |a| a.state == "ready");
}

/// An exit the app did not announce stays a crash, even with exit code 0,
/// and is restarted with D14's delays: 5 s, then 30 s.
#[test]
fn an_exit_without_the_signal_is_a_crash_even_with_code_0() {
    let tray = Tray::start();
    tray.write_manifest(
        "quietexit",
        fake_manifest(
            "quietexit",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--interval-seconds",
                "1",
                "--crash-after-seconds",
                "3",
                "--exit-code",
                "0",
            ],
            json!({ "autoStartDefault": true }),
        ),
    );
    let first = ready_root(&tray, "quietexit", "the app to be ready", |_| true);
    let app = tray.wait_app("quietexit", "the first restart to be planned", |a| {
        a.summary.starts_with("Exited; restarting")
    });
    let planned_at = Instant::now();
    assert_eq!(app.level, LevelName::Attention);
    assert!(app.should_run, "a crash keeps the app wanted");
    let delay = restart_delay(&app.summary);
    assert!((4..=5).contains(&delay), "{}", app.summary);
    let second = ready_root(&tray, "quietexit", "the app to run again", |p| p != first);
    assert!(
        planned_at.elapsed() >= Duration::from_secs(4),
        "restarted after {:?}",
        planned_at.elapsed()
    );
    let app = tray.wait_app("quietexit", "the second restart to be planned", |a| {
        a.summary.starts_with("Exited; restarting") && !a.processes.iter().any(|p| p.pid == second)
    });
    let delay = restart_delay(&app.summary);
    assert!((28..=30).contains(&delay), "{}", app.summary);
}

/// An installer asks the running Traybay to stop an app (`traybay
/// --stop-app <id>`): the answer comes once the process has ended, the app
/// stays stopped, and `--start-app` runs it again (D68).
#[test]
fn another_program_stops_an_app_and_it_stays_stopped_until_started() {
    use traybay_core::control::{self, Op, exit};
    let tray = tray_with_a_running_app("askedstop");
    let run = tray.run_dir();
    let root = ready_root(&tray, "askedstop", "the app to be ready", |_| true);

    let (code, message) = control::command(&run, Op::StopApp, Some("askedstop"));
    assert_eq!(code, exit::DONE, "{message}");
    assert!(!alive(root), "answered before the process ended: {message}");
    let app = tray.wait_app("askedstop", "the row to show it stopped", |a| !a.running);
    assert!(!app.should_run);
    // Not restarted, as a crash would be after 5 s.
    std::thread::sleep(Duration::from_secs(7));
    let app = tray.wait_app("askedstop", "the row", |_| true);
    assert!(!app.running && app.state == "stopped", "{}", app.summary);

    let (code, message) = control::command(&run, Op::StopApp, Some("askedstop"));
    assert_eq!(code, exit::DONE, "already stopped: {message}");
    let (code, message) = control::command(&run, Op::StopApp, Some("nosuchapp"));
    assert_eq!(code, exit::UNKNOWN_APP, "{message}");

    let (code, message) = control::command(&run, Op::StartApp, Some("askedstop"));
    assert_eq!(code, exit::DONE, "{message}");
    ready_root(&tray, "askedstop", "the app to run again", |p| p != root);
    let (code, message) = control::command(&run, Op::StartApp, Some("askedstop"));
    assert_eq!(code, exit::DONE, "already running: {message}");
    assert!(message.contains("already"), "{message}");
    // Nothing is left in the requests folder.
    let left: Vec<_> = std::fs::read_dir(run.join(control::DIR))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A crash loop end to end (D14 with shortened delays): an app that keeps
/// crashing is restarted after each delay in turn, the fourth exit in 10
/// minutes stops the restarts, and the row and the log say why it exited
/// (its exit code) and where its error output is; Start clears it.
#[test]
fn a_crash_loop_is_restarted_then_given_up_and_says_why() {
    let delays = [
        Duration::from_secs(2),
        Duration::from_secs(3),
        Duration::from_secs(4),
    ];
    let tray = Tray::start_with_restart_delays(Some(delays));
    tray.write_manifest(
        "crashloop",
        fake_manifest(
            "crashloop",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--interval-seconds",
                "1",
                "--crash-after-seconds",
                "1",
                "--exit-code",
                "3",
            ],
            json!({ "autoStartDefault": true, "open": { "logs": "logs/" } }),
        ),
    );
    let app = tray.wait_app("crashloop", "Traybay to give up on the app", |a| {
        a.summary.starts_with("Stopped: it exited 4 times")
    });
    assert_eq!(app.state, "failed");
    assert_eq!(app.level, LevelName::Problem);
    let detail = app.detail.clone().unwrap_or_default();
    assert!(detail.contains("exit code 3"), "{detail}");
    let captured = tray.folders.logs.join("apps").join("crashloop.log");
    assert!(
        detail.contains(&captured.display().to_string()),
        "the row names the captured error output: {detail}"
    );

    // The log: each exit with its code and the planned delay, in order.
    let exits = log_lines("crashloop: exited");
    let starts = log_lines("crashloop: started");
    assert_eq!(exits.len(), 4, "{exits:?}");
    for (i, (at, line)) in exits.iter().take(3).enumerate() {
        assert!(line.contains("exit code 3"), "{line}");
        let wanted = delays[i].as_secs();
        assert!(
            line.ends_with(&format!("restarting in {wanted} s")),
            "{line}"
        );
        // The next start comes after the delay. The line above carries the
        // host's exact plan; here the wait is only checked to be real: the
        // host plans from the tick's start, which on a busy machine comes up
        // to about a second before the line is logged (it reads the whole
        // process table first), hence the slack. A restart without the wait
        // comes on the next tick, 200 ms later.
        let next = starts
            .iter()
            .find(|(s, _)| s > at)
            .unwrap_or_else(|| panic!("no start after {line}"));
        assert!(
            next.0 - *at >= delays[i] - Duration::from_secs(1),
            "restarted after {:?}, not {:?}",
            next.0 - *at,
            delays[i]
        );
    }
    let gave_up = &exits[3].1;
    assert!(gave_up.contains("WARN"), "{gave_up}");
    assert!(gave_up.contains("not restarted again"), "{gave_up}");
    assert!(gave_up.contains("exit code 3"), "{gave_up}");
    assert!(
        gave_up.contains(&captured.display().to_string()),
        "{gave_up}"
    );
    assert!(gave_up.contains("Its own log: "), "{gave_up}");
    assert!(detail.contains("Its own log: "), "{detail}");
    assert!(detail.starts_with("Not restarted again: "), "{detail}");

    // The captured error output holds the app's last words from each run.
    let text = std::fs::read_to_string(&captured).unwrap();
    assert_eq!(
        text.matches("crashing on purpose with exit code 3").count(),
        4,
        "{text}"
    );

    // Not started a fifth time.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(log_lines("crashloop: started").len(), 4);
    let app = tray.wait_app("crashloop", "the row", |_| true);
    assert!(!app.running);

    // Start clears it, and it runs again.
    tray.action("crashloop", "start", None);
    tray.wait_app("crashloop", "the app to run after Start", |a| {
        a.running && !a.summary.starts_with("Stopped")
    });
}

/// The seconds in "Exited; restarting in N s".
fn restart_delay(summary: &str) -> i64 {
    summary
        .trim_start_matches("Exited; restarting in ")
        .trim_end_matches(" s")
        .parse()
        .unwrap_or_else(|_| panic!("not a planned restart: {summary}"))
}

#[test]
fn rejects_a_process_the_app_does_not_own() {
    let tray = Tray::start();
    // A process that is not the fake's: a second, unrelated fake.
    let other = External::start(&tray.run_dir(), &["--id", "bystander", "--status", "file"]);
    let lie = other.child.id().to_string();
    tray.write_manifest(
        "liar",
        fake_manifest(
            "liar",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--lie-pid",
                &lie,
                "--interval-seconds",
                "1",
            ],
            json!({ "autoStartDefault": true }),
        ),
    );
    let app = tray.wait_app("liar", "the lie to be rejected", |a| {
        a.state == "ready" && a.processes.iter().any(|p| p.pid.to_string() == lie)
    });
    let claimed = app
        .processes
        .iter()
        .find(|p| p.pid.to_string() == lie)
        .unwrap();
    assert!(
        claimed.verdict == "rejected" || claimed.verdict == "unverified",
        "the claimed process is never counted: {claimed:?}"
    );
    // The bystander lives in the same folder as the fake, so step 4 (location)
    // may call it unverified; either way it is not counted.
    let counted: f64 = app
        .processes
        .iter()
        .filter(|p| p.verdict == "verified" || p.verdict == "unreported")
        .filter_map(|p| p.rss_mb)
        .sum();
    assert!((app.memory_mb.unwrap() - counted).abs() < 0.2);
}

#[test]
fn a_status_naming_a_program_from_elsewhere_is_not_adopted() {
    let tray = Tray::start();
    // The app is installed in a folder of its own, but a status document in
    // its name comes from a program somewhere else (here the fake module in
    // the build folder): it must not become the app's root process.
    let install = tempfile::tempdir().unwrap();
    let mut impostor = External::start(
        &tray.run_dir(),
        &[
            "--id",
            "placed",
            "--status",
            "file",
            "--interval-seconds",
            "1",
        ],
    );
    let pid = impostor.child.id();
    tray.write_manifest(
        "placed",
        json!({
            "contract": 3,
            "id": "placed",
            "name": "Placed",
            "version": "1.0.0",
            "installDir": install.path().display().to_string(),
            "status": { "type": "file", "intervalSeconds": 1 },
            "run": { "program": "placed", "stop": { "type": "terminate", "graceSeconds": 2 } },
        }),
    );
    let app = tray.wait_app("placed", "the status to be read", |a| {
        a.state == "ready" && a.processes.iter().any(|p| p.pid == pid)
    });
    let shown = app.processes.iter().find(|p| p.pid == pid).unwrap();
    assert_eq!(shown.verdict, "rejected", "{shown:?}");
    assert!(
        app.processes
            .iter()
            .all(|p| p.verdict != "verified" && p.verdict != "unreported"),
        "nothing of the impostor is counted: {:?}",
        app.processes
    );

    // A stop has nothing of the app's to act on, and the impostor lives on.
    tray.action("placed", "stop", None);
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        matches!(impostor.child.try_wait(), Ok(None)),
        "the impostor was not touched"
    );
}

#[test]
fn an_app_with_its_own_icon_hides_it_while_hosted() {
    let mut tray = Tray::start();
    let manifest = tray.folders.modules.join("iconapp.json");
    let app = External::start(
        &tray.run_dir(),
        &[
            "--id",
            "iconapp",
            "--status",
            "http",
            "--follow-lease",
            "--lease-poll-ms",
            "200",
            "--manifest-out",
            &manifest.display().to_string(),
        ],
    );
    // The app found running is adopted from its status and listed in the lease.
    app.expect_line("tray: hosted", DEADLINE);
    let view = tray.wait_app("iconapp", "the adopted app", |a| {
        a.state == "ready" && a.processes.iter().any(|p| p.verdict == "verified")
    });
    assert!(view.running && view.memory_mb.is_some());
    assert!(
        tray.lease()
            .unwrap()
            .hosting
            .contains(&"iconapp".to_string())
    );

    // "Use its own icon": no longer hosted, so the app shows its icon.
    tray.send(HostCommand::SetOwnIcon {
        app: "iconapp".into(),
        on: true,
    });
    app.expect_line("tray: own", DEADLINE);
    tray.send(HostCommand::SetOwnIcon {
        app: "iconapp".into(),
        on: false,
    });
    app.expect_line("tray: hosted", DEADLINE);

    // The host quits: the lease goes stale and the icon comes back.
    tray.stop_host();
    app.expect_line("tray: own", Duration::from_secs(30));
}

#[test]
fn forces_a_stop_only_after_the_grace_period() {
    let tray = Tray::start();
    tray.write_manifest(
        "stubborn",
        fake_manifest(
            "stubborn",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--children", "1", "--interval-seconds", "1"],
            json!({ "run": { "stop": { "type": "terminate", "graceSeconds": 2 } }, "autoStartDefault": true }),
        ),
    );
    let app = tray.wait_app("stubborn", "the app and its child", |a| {
        a.state == "ready"
            && a.processes
                .iter()
                .filter(|p| p.verdict == "verified")
                .count()
                == 2
    });
    let pids: Vec<u32> = app.processes.iter().map(|p| p.pid).collect();
    tray.action("stubborn", "stop", None);
    let app = tray.wait_app("stubborn", "the stop to finish", |a| {
        a.last_outcome.as_ref().is_some_and(|o| o.action == "stop")
    });
    assert_eq!(app.last_outcome.as_ref().unwrap().outcome, "ok");
    if cfg!(windows) {
        // A windowless app ignores the close request; the Job Object ends it all.
        assert_eq!(
            app.last_outcome.as_ref().unwrap().message.as_deref(),
            Some("Stopped by force after the grace period")
        );
    }
    // Every process of the app is gone, children included.
    let end = Instant::now() + DEADLINE;
    loop {
        let mut processes = traybay_platform::process::Processes::new();
        let snapshot = processes.snapshot().unwrap();
        let alive: Vec<u32> = pids
            .iter()
            .copied()
            .filter(|pid| snapshot.processes.iter().any(|p| p.pid == *pid))
            .collect();
        if alive.is_empty() {
            break;
        }
        assert!(Instant::now() < end, "still running: {alive:?}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// A tray hosting one running fake app. Each test needs its own `id`: tests
/// run in parallel, and on Windows the app's Job Object is named after its
/// id (`Local\Traybay.App.<id>`), so two tests with one id share a job.
fn tray_with_a_running_app(id: &str) -> Tray {
    let tray = Tray::start();
    tray.write_manifest(
        id,
        fake_manifest(
            id,
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--interval-seconds", "1"],
            json!({ "autoStartDefault": true }),
        ),
    );
    tray.wait_app(id, "the app to be ready", |a| a.state == "ready");
    tray
}

/// Unpinning hides an app from the main view and the headline, never from
/// what runs, the level or N8's memory; the choice is saved (D32).
#[test]
fn an_unpinned_app_keeps_running_behind_the_more_line() {
    let mut tray = tray_with_a_running_app("pinme");
    let pinned = tray.wait("the app measured", |s| {
        s.apps
            .iter()
            .any(|a| a.id == "pinme" && a.memory_mb.is_some_and(|m| m > 0.0))
    });
    let app = pinned.apps.iter().find(|a| a.id == "pinme").unwrap();
    assert!(app.pinned && app.in_main_view, "pinned by default");
    assert_eq!((pinned.running, pinned.total), (1, 1));
    assert_eq!((pinned.pinned_running, pinned.pinned_total), (1, 1));
    assert_eq!(pinned.pinned_text, "1 of 1 running");
    assert_eq!(pinned.more, None);
    assert!(
        !pinned.tooltip.contains("more running"),
        "{}",
        pinned.tooltip
    );

    tray.send(HostCommand::SetPinned {
        app: "pinme".into(),
        pinned: false,
    });
    let unpinned = tray.wait("the app unpinned and measured", |s| {
        s.apps.iter().any(|a| a.id == "pinme" && !a.pinned)
            && s.more.as_ref().is_some_and(|m| m.memory_mb > 0.0)
    });
    let app = unpinned.apps.iter().find(|a| a.id == "pinme").unwrap();
    assert!(!app.in_main_view);
    assert!(app.running && app.state == "ready", "still runs");
    // `running` and `total` are the hub's, exactly as before unpinning; the
    // pinned figures are the new window's headline.
    assert_eq!(
        (unpinned.running, unpinned.total),
        (pinned.running, pinned.total)
    );
    assert_eq!((unpinned.pinned_running, unpinned.pinned_total), (0, 0));
    assert_eq!(unpinned.pinned_text, "Nothing pinned");
    let more = unpinned.more.as_ref().unwrap();
    assert_eq!((more.count, more.running), (1, 1));
    assert_eq!(more.memory_mb, app.memory_mb.unwrap());
    assert_eq!(
        more.text,
        format!(
            "1 more · 1 running, {}",
            traybay_core::util::mb_text(more.memory_mb)
        )
    );
    // The tooltip counts what `more` counts and names nothing hidden.
    let tooltip_line = unpinned.tooltip.lines().nth(1).unwrap();
    assert_eq!(tooltip_line, "1 more running", "{}", unpinned.tooltip);
    // N8's memory still counts it: the same sum as with the app pinned.
    assert_eq!(unpinned.memory.n8_mb, n8_sum(&unpinned));
    assert_eq!(pinned.memory.n8_mb, n8_sum(&pinned));
    // No pin changed the level: only the app and system memory do.
    assert_eq!(app.level, LevelName::Ok);
    let saved = std::fs::read_to_string(&tray.folders.settings_file).unwrap();
    assert!(saved.contains("\"pinned\": false"), "{saved}");

    // An unpinned app in trouble is back in the main view and raises the level.
    tray.write_manifest(
        "broken",
        fake_manifest(
            "broken",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[],
            json!({ "run": { "program": "no-such-program" }, "autoStartDefault": true }),
        ),
    );
    tray.send(HostCommand::SetPinned {
        app: "broken".into(),
        pinned: false,
    });
    let trouble = tray.wait("the unpinned app in trouble", |s| {
        s.apps
            .iter()
            .any(|a| a.id == "broken" && !a.pinned && a.level == LevelName::Problem)
    });
    let broken = trouble.apps.iter().find(|a| a.id == "broken").unwrap();
    assert!(broken.in_main_view, "{broken:?}");
    assert_eq!(trouble.level, LevelName::Problem);
    assert_eq!(
        trouble.more.as_ref().map(|m| m.count),
        Some(1),
        "pinme only"
    );
    // Shown, but not counted as pinned.
    assert_eq!((trouble.pinned_running, trouble.pinned_total), (0, 0));
    assert_eq!((trouble.running, trouble.total), (1, 2));

    // A restart reads the choice back.
    tray.stop_host();
    *tray.latest.lock().unwrap() = None;
    tray.start_host();
    tray.wait_app("pinme", "still unpinned and running after a restart", |a| {
        !a.pinned && a.state == "ready"
    });

    tray.send(HostCommand::SetPinned {
        app: "pinme".into(),
        pinned: true,
    });
    let again = tray.wait("the app pinned again, broken in trouble", |s| {
        s.apps.iter().any(|a| a.id == "pinme" && a.pinned)
            && s.apps
                .iter()
                .any(|a| a.id == "broken" && a.level == LevelName::Problem)
    });
    assert_eq!((again.pinned_running, again.pinned_total), (1, 1));
    assert_eq!((again.running, again.total), (1, 2));
    assert_eq!(
        again.more, None,
        "broken is in the main view, pinme is pinned"
    );
}

/// N8's memory as the host adds it up: the tray and its window by private
/// memory, then every app in the hub, pinned or not.
fn n8_sum(s: &HostSnapshot) -> f64 {
    let apps: f64 = s
        .apps
        .iter()
        .filter(|a| a.hosted && a.level != LevelName::Hidden)
        .filter_map(|a| a.memory_mb)
        .sum();
    traybay_core::util::round1(
        s.tray.private_mb.unwrap_or(s.tray.rss_mb)
            + s.tray.window_private_mb.unwrap_or(s.tray.window_mb)
            + apps,
    )
}

/// Apps that are not in the hub are in no view and never behind the "more"
/// line; a turned-off app is in the hub, so unpinned it is counted there. An
/// unknown id is saved as a settings entry, as `SetOwnIcon` does.
#[test]
fn apps_outside_the_hub_are_in_no_view() {
    let elsewhere = if cfg!(windows) { "linux" } else { "windows" };
    let tray = tray_with_settings(json!({
        "schemaVersion": 1,
        "apps": {
            "ownicon": { "ownIcon": true, "pinned": false },
            "turnedoff": { "enabled": false, "pinned": false },
            "elsewhere": { "pinned": false }
        }
    }));
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    tray.write_manifest(
        "ownicon",
        fake_manifest("ownicon", status.clone(), &args, json!({})),
    );
    tray.write_manifest(
        "turnedoff",
        fake_manifest("turnedoff", status.clone(), &args, json!({})),
    );
    tray.write_manifest(
        "elsewhere",
        fake_manifest(
            "elsewhere",
            status,
            &args,
            json!({ "platforms": [elsewhere] }),
        ),
    );
    let s = tray.wait("the three apps", |s| s.apps.len() == 3);
    let get = |id: &str| s.apps.iter().find(|a| a.id == id).unwrap();
    assert!(!get("ownicon").hosted);
    assert_eq!(get("elsewhere").level, LevelName::Hidden);
    assert!(!get("turnedoff").enabled);
    for app in &s.apps {
        assert!(!app.pinned && !app.in_main_view, "{}", app.id);
    }
    let more = s.more.as_ref().expect("the turned-off app");
    assert_eq!((more.count, more.running), (1, 0));
    assert_eq!(more.text, "1 more");
    assert_eq!((s.running, s.total), (0, 1));
    assert_eq!(s.pinned_text, "Nothing pinned");

    // An id no manifest has: saved like `SetOwnIcon`, shown nowhere.
    tray.send(HostCommand::SetPinned {
        app: "ghost".into(),
        pinned: false,
    });
    tray.send(HostCommand::SetOwnIcon {
        app: "phantom".into(),
        on: true,
    });
    let end = Instant::now() + DEADLINE;
    let saved = loop {
        let text = std::fs::read_to_string(&tray.folders.settings_file).unwrap_or_default();
        if text.contains("\"phantom\"") {
            break text;
        }
        assert!(Instant::now() < end, "the settings are saved: {text}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["apps"]["ghost"]["pinned"], false);
    assert_eq!(saved["apps"]["phantom"]["ownIcon"], true);
    let s = tray.wait("a snapshot after the commands", |s| s.apps.len() == 3);
    assert!(!s.apps.iter().any(|a| a.id == "ghost" || a.id == "phantom"));
}

#[test]
fn a_failure_in_the_host_is_shown_and_the_host_starts_again() {
    let tray = tray_with_a_running_app("steady");
    tray.send(HostCommand::FailForTest);
    let snapshot = tray.wait("the failure to be shown", |s| {
        s.level == LevelName::Problem
            && s.reason
                .as_deref()
                .is_some_and(|r| r.contains("app monitor") && r.contains("restarted"))
    });
    assert_eq!(snapshot.headline, "Problem");
    assert!(snapshot.tooltip.contains("Problem"), "{}", snapshot.tooltip);
    // The supervisor shows the failure before it reads the settings file
    // and notifies, so the notice can come a moment after the snapshot.
    tray.wait_notices("a notification of the failure", "app monitor", 1);

    // The new host finds the running app again (its own snapshots list the
    // running apps in the tooltip) and acts on commands.
    tray.wait("the new host's snapshot", |s| {
        s.tooltip.contains("Running: Fake steady") && s.tooltip.contains("restarted")
    });
    tray.wait_app("steady", "the app to be found again", |a| {
        a.state == "ready" && a.processes.iter().any(|p| p.verdict == "verified")
    });
    tray.action("steady", "stop", None);
    let app = tray.wait_app("steady", "the stop's outcome", |a| {
        a.last_outcome.as_ref().is_some_and(|o| o.action == "stop")
    });
    let outcome = app.last_outcome.unwrap();
    assert_eq!(outcome.outcome, "ok", "{outcome:?}");
    tray.wait_app("steady", "the app to stop", |a| {
        a.state == "stopped" && !a.running
    });
    let snapshot = tray.wait("the snapshot after the stop", |_| true);
    assert_eq!(
        snapshot.level,
        LevelName::Problem,
        "the failure stays visible for a while"
    );

    // What the user chose stands across a restart: the app they stopped is
    // not started again by its start-with-Traybay setting.
    tray.send(HostCommand::FailForTest);
    tray.wait_notices("the second failure is shown", "app monitor", 2);
    // Long enough for an unwanted start to show (the fake reports in 1 s).
    std::thread::sleep(Duration::from_secs(4));
    let app = tray.wait_app("steady", "the app", |_| true);
    assert!(!app.running && !app.should_run, "{app:?}");
}

#[test]
fn a_host_that_keeps_failing_says_it_stopped() {
    let tray = tray_with_a_running_app("failing");
    for _ in 0..3 {
        // Each failure waits for the restarted host before the next.
        tray.send(HostCommand::FailForTest);
        std::thread::sleep(Duration::from_millis(1500));
    }
    let snapshot = tray.wait("the host to say it stopped", |s| {
        s.level == LevelName::Problem
            && s.reason
                .as_deref()
                .is_some_and(|r| r.contains("app monitor stopped"))
    });
    assert!(snapshot.tooltip.contains("stopped"), "{}", snapshot.tooltip);
}

#[test]
fn small_figures_read_right() {
    let tray = Tray::start();
    let snapshot = tray.wait("a sampled snapshot", |s| s.tray.rss_mb > 0.0);
    let json = serde_json::to_string(&*snapshot).unwrap();
    assert!(!json.contains("-0.0"), "no negative zeros: {json}");
    // The tray alone is tens of MB: said in MB, not as "0.0 GB".
    let n8 = snapshot.memory.n8_mb;
    assert!(n8 > 0.0 && n8 < 1000.0, "{n8}");
    let text = &snapshot.memory.text;
    let said: f64 = text
        .strip_suffix(" MB in all")
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("the memory figure in MB: {text}"));
    assert!((said - n8).abs() <= 1.0, "{text} for {n8} MB");
    // N8's own memory is the tooltip's note; the PC's memory is not (D34).
    assert!(
        snapshot.tooltip.ends_with(text.as_str()),
        "{}",
        snapshot.tooltip
    );
    assert!(
        !snapshot.tooltip.contains("GB free"),
        "{}",
        snapshot.tooltip
    );
}

#[test]
fn an_app_found_running_is_asked_to_stop_but_never_forced() {
    let tray = Tray::start();
    // Started outside the host (by hand, or by another tray), and it ignores
    // the polite request.
    let mut found = External::start_stubborn(
        &tray.run_dir(),
        &[
            "--id",
            "found",
            "--status",
            "file",
            "--interval-seconds",
            "1",
        ],
    );
    let pid = found.child.id();
    tray.write_manifest(
        "found",
        fake_manifest(
            "found",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--interval-seconds", "1"],
            json!({ "run": { "stop": { "type": "terminate", "graceSeconds": 2 } } }),
        ),
    );
    tray.wait_app("found", "the running app to be adopted", |a| {
        a.state == "ready"
            && a.processes
                .iter()
                .any(|p| p.pid == pid && p.verdict == "verified")
    });
    tray.action("found", "stop", None);
    let app = tray.wait_app("found", "the stop to give up", |a| {
        a.last_outcome.as_ref().is_some_and(|o| o.action == "stop")
    });
    let outcome = app.last_outcome.unwrap();
    assert_eq!(outcome.outcome, "failed", "{outcome:?}");
    assert!(
        outcome
            .message
            .as_deref()
            .is_some_and(|m| m.contains("force-stops only apps it started")),
        "{outcome:?}"
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        matches!(found.child.try_wait(), Ok(None)),
        "the app Traybay did not start is still running"
    );
}

#[test]
fn reports_manifests_it_cannot_use() {
    let tray = Tray::start();
    std::fs::write(tray.folders.modules.join("broken.json"), "{ nope").unwrap();
    let snapshot = tray.wait("the problem row", |s| !s.problems.is_empty());
    assert!(snapshot.problems[0].message.starts_with("Manifest invalid"));
    assert_eq!(snapshot.level, LevelName::Attention);
    // Fixed: the problem goes away (the folder is watched).
    std::fs::remove_file(tray.folders.modules.join("broken.json")).unwrap();
    tray.wait("no problem rows", |s| s.problems.is_empty());
}

#[test]
fn one_host_at_a_time() {
    let tray = Tray::start();
    let second = host::start(Options::new(tray.folders.clone()), |_| {});
    assert!(matches!(second, Err(host::StartError::AnotherHost)));
    // The host writes its own status file.
    let end = Instant::now() + DEADLINE;
    while !tray.folders.status_file.exists() {
        assert!(Instant::now() < end, "the status file appears");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Starts a tray whose settings are written first.
fn tray_with_settings(settings: serde_json::Value) -> Tray {
    Tray::with(Some(&settings.to_string()), None)
}

/// Waits until the settings file on disk satisfies `check`.
fn wait_settings_file(
    tray: &Tray,
    what: &str,
    check: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let end = Instant::now() + DEADLINE;
    loop {
        let text = std::fs::read_to_string(&tray.folders.settings_file).unwrap_or_default();
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
            && check(&value)
        {
            return value;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}: {text}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A 0.6.0 settings file with the low-memory notification on and settings
/// for the dropped WSL Memory built-in: the host runs with it as usual, no
/// error and no problem row, and writes it again as schema 2 without those
/// keys, once, at start (D73).
#[test]
fn a_0_6_settings_file_runs_and_is_migrated_at_start() {
    let tray = tray_with_settings(json!({
        "schemaVersion": 1,
        "notifications": true,
        "later": { "kept": true },
        "memory": { "attentionBelowGiB": 3, "problemBelowGiB": 1.5, "notify": true },
        "apps": { "wslmemory": { "enabled": true, "autoStart": true, "ownIcon": false, "pinned": true } },
        "wslMemory": { "distro": "Ubuntu-24.04", "greenAboveGiB": 4 }
    }));
    let snapshot = tray.wait("a snapshot", |s| s.tray.rss_mb > 0.0);
    assert_eq!(snapshot.settings.error, None);
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    assert!(snapshot.apps.iter().all(|a| a.id != "wslmemory"));
    let saved = wait_settings_file(&tray, "the migrated file", |v| v["schemaVersion"] == 2);
    assert!(saved["memory"].get("notify").is_none(), "{saved}");
    assert!(saved.get("wslMemory").is_none(), "{saved}");
    assert!(saved["apps"].get("wslmemory").is_none(), "{saved}");
    assert_eq!(saved["later"]["kept"], true);
    assert_eq!(saved["memory"]["attentionBelowGiB"], 3.0);
}

/// Settings of an app with no manifest are noted at the first start that
/// finds it gone and removed after 30 days; an app that has its manifest
/// keeps its entry (D73).
#[test]
fn settings_of_an_app_that_is_gone_are_forgotten_after_30_days() {
    let long_ago = (chrono::Utc::now() - chrono::Duration::days(31)).to_rfc3339();
    let recent = (chrono::Utc::now() - chrono::Duration::days(3)).to_rfc3339();
    let tray = tray_with_settings(json!({
        "schemaVersion": 2,
        "apps": {
            "forgotten": { "pinned": false, "missingSince": long_ago },
            "waiting": { "pinned": false, "missingSince": recent },
            "newlygone": { "pinned": false },
            "present": { "autoStart": false, "missingSince": recent }
        }
    }));
    tray.write_manifest(
        "present",
        fake_manifest(
            "present",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--interval-seconds", "1"],
            json!({}),
        ),
    );
    let saved = wait_settings_file(&tray, "the entries noted and forgotten", |v| {
        v["apps"].get("forgotten").is_none()
            && v["apps"]["newlygone"]["missingSince"].is_string()
            && v["apps"]["present"].get("missingSince").is_none()
    });
    let same_day = |text: &serde_json::Value| {
        chrono::DateTime::parse_from_rfc3339(text.as_str().unwrap()).unwrap()
    };
    assert_eq!(
        same_day(&saved["apps"]["waiting"]["missingSince"]),
        same_day(&json!(recent)),
        "{saved}"
    );
    assert_eq!(saved["apps"]["waiting"]["pinned"], false);
    assert_eq!(saved["apps"]["present"]["autoStart"], false);
}

/// A hand edit applies by itself, without Reload settings (D73): a changed
/// value, then a typo that is told with its line while the last good copy
/// runs, then the fix. Saving still works afterwards.
#[test]
fn a_hand_edit_of_the_settings_applies_without_a_click() {
    let tray = tray_with_settings(json!({ "schemaVersion": 2 }));
    tray.wait("a snapshot", |s| s.settings.notifications);
    let file = &tray.folders.settings_file;

    std::fs::write(file, r#"{ "schemaVersion": 2, "notifications": false }"#).unwrap();
    tray.wait("the edit read", |s| !s.settings.notifications);

    std::fs::write(file, "{\n  \"schemaVersion\": 2\n  \"compact\": true\n}").unwrap();
    let broken = tray.wait("the typo told", |s| {
        s.settings
            .error
            .as_deref()
            .is_some_and(|e| e.contains("line 3"))
    });
    assert!(!broken.settings.notifications, "the last good copy runs");

    std::fs::write(
        file,
        r#"{ "schemaVersion": 2, "notifications": false, "compact": true }"#,
    )
    .unwrap();
    tray.wait("the fix read", |s| {
        s.settings.error.is_none() && s.settings.compact
    });

    tray.send(HostCommand::SetUpdateMode(UpdateMode::Off));
    tray.wait("the change", |s| s.settings.update_mode == "off");
    let saved = wait_settings_file(&tray, "the save", |v| v["updates"]["check"] == false);
    assert_eq!(saved["compact"], true);
    assert_eq!(saved["notifications"], false);
}

/// Compact and the window height (D35) are global settings: normal and short
/// until chosen, saved with the other keys kept, and read back by a restart.
#[test]
fn compact_and_the_window_height_persist_across_a_restart() {
    use traybay_core::settings::WindowHeight;

    let mut tray = tray_with_settings(json!({
        "schemaVersion": 1,
        "notifications": false,
        "futureSection": { "distro": "Ubuntu-24.04" }
    }));
    let first = tray.wait("a snapshot", |s| s.tray.rss_mb > 0.0);
    assert!(!first.settings.compact);
    assert_eq!(first.settings.window_height, "short");
    assert_eq!(first.settings.window_height_px, 400);

    tray.send(HostCommand::SetCompact(true));
    tray.send(HostCommand::SetWindowHeight(WindowHeight::Tall));
    let changed = tray.wait("both changes", |s| {
        s.settings.compact && s.settings.window_height == "tall"
    });
    assert_eq!(changed.settings.window_height_px, 600);
    assert_eq!(changed.settings.error, None);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tray.folders.settings_file).unwrap())
            .unwrap();
    assert_eq!(saved["compact"], true);
    assert_eq!(saved["windowHeight"], "tall");
    assert_eq!(saved["notifications"], false);
    assert_eq!(saved["futureSection"]["distro"], "Ubuntu-24.04");

    tray.stop_host();
    *tray.latest.lock().unwrap() = None;
    tray.start_host();
    let back = tray.wait("the choices read back", |s| {
        s.settings.compact && s.settings.window_height == "tall"
    });
    assert_eq!(back.settings.window_height_px, 600);

    tray.send(HostCommand::SetWindowHeight(WindowHeight::Medium));
    tray.send(HostCommand::SetCompact(false));
    let medium = tray.wait("medium and normal", |s| {
        !s.settings.compact && s.settings.window_height == "medium"
    });
    assert_eq!(medium.settings.window_height_px, 500);
}

#[test]
fn pushes_memory_pressure_and_measures_cpu_and_history() {
    // Thresholds no computer meets: the first reading is a problem at once.
    // Notifications are on, and so is 0.6.0's low-memory opt-in, which this
    // version keeps in the file but no longer acts on (D34).
    let tray = tray_with_settings(json!({
        "notifications": true,
        "memory": { "attentionBelowGiB": 200000, "problemBelowGiB": 100000, "notify": true }
    }));
    let port = free_port().to_string();
    tray.write_manifest(
        "pressured",
        fake_manifest(
            "pressured",
            json!({ "type": "http", "url": format!("http://127.0.0.1:{port}/traybay/v3/status"), "intervalSeconds": 1, "timeoutMs": 1000 }),
            &["--status", "http", "--port", &port, "--interval-seconds", "1"],
            json!({ "lifecycle": { "features": ["pressure"] }, "autoStartDefault": true }),
        ),
    );
    tray.wait("the problem pressure level", |s| {
        s.pressure == LevelName::Problem
    });
    // The app hears it (its summary repeats the level it got).
    tray.wait_app("pressured", "the pushed level", |a| {
        a.summary.ends_with("pressure problem")
    });
    // The level and its push are DEBUG: the INFO log keeps one summary line
    // an hour, and the push is INFO only where an app refuses it.
    let changes = log_lines("Memory pressure for apps: ");
    assert!(!changes.is_empty());
    assert!(
        changes
            .iter()
            .all(|(_, l)| l.trim_start().starts_with("DEBUG ")),
        "{changes:?}"
    );
    let sent = log_lines("pressured: memory pressure Problem sent");
    assert!(!sent.is_empty());
    assert!(
        sent.iter()
            .all(|(_, l)| l.trim_start().starts_with("DEBUG ")),
        "{sent:?}"
    );
    // Pressure is for the apps: Traybay's own level stays the apps', with no
    // "Low memory" reason and no notification (D34).
    let snapshot = tray.wait("the app's level", |s| {
        s.apps
            .iter()
            .any(|a| a.id == "pressured" && a.level == LevelName::Ok)
    });
    assert_eq!(snapshot.level, LevelName::Ok, "{:?}", snapshot.reason);
    assert_eq!(snapshot.reason, None);
    assert!(!snapshot.tooltip.contains("memory"), "{}", snapshot.tooltip);
    assert_eq!(snapshot.pressure, LevelName::Problem);
    // CPU needs two samples; history fills in 10 s steps.
    let app = tray.wait_app("pressured", "CPU and history", |a| {
        a.cpu_percent.is_some()
            && a.history
                .as_ref()
                .is_some_and(|h| h.memory_mb.iter().any(|m| *m > 0.0))
    });
    assert_eq!(app.history.unwrap().memory_mb.len(), 90);
    let snapshot = tray.wait("the tray's own CPU", |s| s.tray.cpu_percent.is_some());
    assert!(snapshot.tray.history.is_some());
    // All through a memory problem with notifications and the old opt-in
    // on: no notification and no colour of Traybay's own.
    assert_eq!(snapshot.level, LevelName::Ok, "{:?}", snapshot.reason);
    let notices = tray.notices.lock().unwrap().clone();
    assert!(notices.is_empty(), "{notices:?}");
}

#[test]
fn alerts_when_an_app_goes_over_its_budget() {
    let tray = Tray::start();
    tray.write_manifest(
        "hungry",
        fake_manifest(
            "hungry",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &[
                "--status",
                "file",
                "--eat-mb",
                "64",
                "--interval-seconds",
                "1",
            ],
            json!({
                "resources": { "budget": { "warnMb": 16, "maxMb": 20, "sustainSeconds": 10 } },
                "autoStartDefault": true
            }),
        ),
    );
    // The manifest's budget alone is a suggestion: past its maximum for
    // longer than the 10 s hold and its warning's 10 s, nothing (D38).
    let app = tray.wait_app("hungry", "over the manifest's maximum", |a| {
        a.running && a.memory_mb.is_some_and(|m| m > 20.0)
    });
    assert_eq!(app.suggested_warning_mb, Some(16));
    assert_eq!(app.memory_warning_mb, None);
    let over_since = Instant::now();
    tray.wait_app("hungry", "15 s over the manifest's maximum", |a| {
        // The alert only: on a loaded PC a late status file can make the
        // level attention for a moment, which is not a memory alert.
        assert_eq!(a.alert, None, "no memory alert without a user setting");
        assert_ne!(a.level, LevelName::Problem);
        over_since.elapsed() > Duration::from_secs(15)
    });

    // The panel's Memory warning: attention, saved for the app, no notice.
    tray.send(HostCommand::SetMemoryWarning {
        app: "hungry".into(),
        mb: Some(16),
    });
    let app = tray.wait_app("hungry", "the user's warning", |a| {
        a.level == LevelName::Attention
    });
    assert_eq!(app.alert.as_deref(), Some("Over its 16 MB warning"));
    assert_eq!(app.memory_warning_mb, Some(16));
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tray.folders.settings_file).unwrap())
            .unwrap();
    assert_eq!(saved["apps"]["hungry"]["budget"], json!({ "warnMb": 16 }));
    assert!(tray.notices.lock().unwrap().is_empty());

    // Turned off: the alert goes with it, in the same snapshot, not at the
    // next sample.
    tray.send(HostCommand::SetMemoryWarning {
        app: "hungry".into(),
        mb: None,
    });
    let app = tray.wait_app("hungry", "the warning turned off", |a| {
        a.memory_warning_mb.is_none()
    });
    assert_eq!((app.alert, app.level), (None, LevelName::Ok));

    // A maximum set by hand in the settings file still makes a problem.
    std::fs::write(
        &tray.folders.settings_file,
        json!({ "schemaVersion": 1, "apps": { "hungry": { "budget": { "warnMb": 16, "maxMb": 20 } } } })
            .to_string(),
    )
    .unwrap();
    tray.send(HostCommand::ReloadSettings);
    let app = tray.wait_app("hungry", "the over-limit alert", |a| {
        a.alert.is_some() && a.level == LevelName::Problem
    });
    assert_eq!(app.alert.as_deref(), Some("Over its 20 MB limit"));
    assert_eq!(app.memory_warning_mb, Some(16));
    let notices = tray.notices.lock().unwrap().clone();
    assert_eq!(
        notices
            .iter()
            .filter(|n| n.contains("Over its 20 MB limit"))
            .count(),
        1,
        "once per episode: {notices:?}"
    );

    // The warning turned off keeps the hand-set maximum and its problem.
    tray.send(HostCommand::SetMemoryWarning {
        app: "hungry".into(),
        mb: None,
    });
    let app = tray.wait_app("hungry", "the warning off, the maximum kept", |a| {
        a.memory_warning_mb.is_none()
    });
    assert_eq!(app.level, LevelName::Problem);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tray.folders.settings_file).unwrap())
            .unwrap();
    assert_eq!(saved["apps"]["hungry"]["budget"], json!({ "maxMb": 20 }));
}

/// Waits for a file the started script writes and returns its text.
#[cfg(windows)]
fn wait_for_file(path: &Path) -> String {
    let end = Instant::now() + DEADLINE;
    while Instant::now() < end {
        if let Ok(text) = std::fs::read_to_string(path)
            && !text.trim().is_empty()
        {
            return text;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("the script never wrote {}", path.display());
}

/// Starts a script app the way the installed ones are (an `interpreter` and a
/// `script` in a folder of its own) and returns what the script wrote: the
/// folder it found itself in and its working folder.
#[cfg(windows)]
fn run_script_app(id: &str, interpreter: &str, file: &str, script: &str) -> String {
    let tray = Tray::start();
    let install = tempfile::tempdir().unwrap();
    std::fs::write(install.path().join(file), script).unwrap();
    tray.write_manifest(
        id,
        json!({
            "contract": 3,
            "id": id,
            "name": format!("Script {id}"),
            "version": "1.0.0",
            "installDir": install.path().display().to_string(),
            "status": { "type": "file", "intervalSeconds": 5 },
            "run": { "interpreter": interpreter, "script": file, "args": [] },
        }),
    );
    tray.wait_app(id, "the app to be found", |_| true);
    tray.action(id, "start", None);
    let text = wait_for_file(&install.path().join("started.txt"));
    // The script exits at once; give the host a moment to notice before the
    // install folder goes away.
    std::thread::sleep(Duration::from_millis(500));
    text
}

#[cfg(windows)]
#[test]
fn starts_a_powershell_script_that_finds_files_next_to_itself() {
    let text = run_script_app(
        "psscript",
        "powershell",
        "start.ps1",
        "$ErrorActionPreference = 'Stop'\r\n\
         $out = Join-Path $PSScriptRoot 'started.txt'\r\n\
         Set-Content -LiteralPath $out -Value \"root=$PSScriptRoot cwd=$((Get-Location).ProviderPath)\"\r\n",
    );
    assert!(
        !text.contains(r"\\?\"),
        "paths without the \\\\?\\ prefix: {text}"
    );
}

#[cfg(windows)]
#[test]
fn starts_a_node_script_that_finds_files_next_to_itself() {
    if traybay_core::resolve::which("node").is_none() {
        eprintln!("node is not installed; skipped");
        return;
    }
    let text = run_script_app(
        "nodescript",
        "node",
        "start.js",
        "const path = require('path');\n\
         require('fs').writeFileSync(path.join(__dirname, 'started.txt'), `root=${__dirname} cwd=${process.cwd()}`);\n",
    );
    assert!(
        !text.contains(r"\\?\"),
        "paths without the \\\\?\\ prefix: {text}"
    );
}

/// The verified main process of an app, once it is ready.
fn ready_root(tray: &Tray, id: &str, what: &str, check: impl Fn(u32) -> bool) -> u32 {
    let app = tray.wait_app(id, what, |a| {
        a.state == "ready"
            && a.processes
                .iter()
                .any(|p| p.verdict == "verified" && check(p.pid))
    });
    app.processes
        .iter()
        .find(|p| p.verdict == "verified" && check(p.pid))
        .unwrap()
        .pid
}

/// Whether a process is still in the process table.
fn alive(pid: u32) -> bool {
    let mut processes = traybay_platform::process::Processes::new();
    processes
        .snapshot()
        .unwrap()
        .processes
        .iter()
        .any(|p| p.pid == pid)
}

/// A copy of the fake module in a folder of its own, as an installer puts a
/// new version in a new folder.
fn installed_copy() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        fake_module(),
        dir.path().join(fake_module().file_name().unwrap()),
    )
    .unwrap();
    dir
}

/// N8 Hotkeys on 2026-12-07: Traybay started the app, then its installer put
/// a new version in a new folder and rewrote the manifest. The old process is
/// stopped the manifest's way and the new one started from the new folder.
#[test]
fn a_running_app_restarts_from_its_new_install_when_its_manifest_changes() {
    let tray = Tray::start();
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    let extra = json!({
        "run": { "stop": { "type": "terminate", "graceSeconds": 2 } },
        "autoStartDefault": true
    });
    tray.write_manifest(
        "reinstalled",
        fake_manifest("reinstalled", status.clone(), &args, extra.clone()),
    );
    let old = ready_root(&tray, "reinstalled", "the first version", |_| true);

    let install = installed_copy();
    let mut manifest = fake_manifest("reinstalled", status, &args, extra);
    manifest["version"] = json!("2.1.0");
    manifest["installDir"] = json!(install.path().display().to_string());
    tray.write_manifest("reinstalled", manifest);

    let new = ready_root(&tray, "reinstalled", "the new version running", |pid| {
        pid != old
    });
    let exe = traybay_platform::process::exe_path(new).expect("the new process's program");
    let dir = std::fs::canonicalize(install.path()).unwrap();
    assert!(
        std::fs::canonicalize(&exe).unwrap().starts_with(&dir),
        "{} runs from the new folder {}",
        exe.display(),
        dir.display()
    );
    let end = Instant::now() + DEADLINE;
    while alive(old) {
        assert!(Instant::now() < end, "the old process {old} still runs");
        std::thread::sleep(Duration::from_millis(200));
    }
    let app = tray.wait_app("reinstalled", "the new version shown", |a| {
        a.version == "2.1.0"
    });
    assert!(app.should_run && app.running, "{app:?}");
}

/// A change that does not affect what runs (name, description, menu), or a
/// manifest written again with the same content, restarts nothing.
#[test]
fn a_manifest_change_that_does_not_affect_what_runs_restarts_nothing() {
    let tray = Tray::start();
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    let extra = json!({ "autoStartDefault": true });
    let manifest = fake_manifest("cosmetic", status, &args, extra);
    tray.write_manifest("cosmetic", manifest.clone());
    let pid = ready_root(&tray, "cosmetic", "the app", |_| true);

    // The same content again, as installers do.
    tray.write_manifest("cosmetic", manifest.clone());
    let mut renamed = manifest;
    renamed["name"] = json!("Renamed");
    renamed["description"] = json!("A new line");
    renamed["menu"] =
        json!([{ "label": "Site", "type": "open-url", "url": "https://example.com" }]);
    tray.write_manifest("cosmetic", renamed);
    tray.wait_app("cosmetic", "the new name", |a| a.name == "Renamed");
    std::thread::sleep(Duration::from_secs(4));
    let app = tray.wait_app("cosmetic", "the app", |_| true);
    assert!(app.running && app.state == "ready", "{app:?}");
    assert!(
        app.processes
            .iter()
            .any(|p| p.pid == pid && p.verdict == "verified"),
        "the same process runs: {:?}",
        app.processes
    );
    assert!(alive(pid));
}

/// VoiceDock on 2026-12-07: the app was stopped, its installer rewrote the
/// manifest with `autoStartDefault: true`, and Traybay never started it.
#[test]
fn a_stopped_app_starts_with_traybay_when_its_manifest_changes() {
    let tray = Tray::start();
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    tray.write_manifest(
        "updated",
        fake_manifest("updated", status.clone(), &args, json!({})),
    );
    let app = tray.wait_app("updated", "the app found", |_| true);
    assert!(!app.running && !app.should_run, "autoStartDefault is false");

    let mut manifest = fake_manifest(
        "updated",
        status,
        &args,
        json!({ "autoStartDefault": true }),
    );
    manifest["version"] = json!("1.4.0");
    tray.write_manifest("updated", manifest.clone());
    let first = ready_root(&tray, "updated", "the app started", |_| true);

    // Stopped by hand: a manifest written again, or changed in what is shown
    // only, does not start it; a new version does.
    tray.action("updated", "stop", None);
    tray.wait_app("updated", "the app stopped", |a| {
        !a.running && a.pending.is_none()
    });
    tray.write_manifest("updated", manifest.clone());
    manifest["name"] = json!("Updated");
    tray.write_manifest("updated", manifest.clone());
    tray.wait_app("updated", "the new name", |a| a.name == "Updated");
    std::thread::sleep(Duration::from_secs(4));
    let app = tray.wait_app("updated", "the app", |_| true);
    assert!(!app.running && !app.should_run, "{app:?}");

    manifest["version"] = json!("1.5.0");
    tray.write_manifest("updated", manifest);
    ready_root(&tray, "updated", "the new version started", |pid| {
        pid != first
    });
}

/// The user's own "start with Traybay: off" stands when the manifest changes.
#[test]
fn a_manifest_change_respects_auto_start_turned_off() {
    let tray = Tray::start();
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    let mut manifest = fake_manifest(
        "optedout",
        status,
        &args,
        json!({ "autoStartDefault": true }),
    );
    tray.write_manifest("optedout", manifest.clone());
    ready_root(&tray, "optedout", "the app started", |_| true);
    tray.send(HostCommand::SetAutoStart {
        app: "optedout".into(),
        on: false,
    });
    tray.action("optedout", "stop", None);
    tray.wait_app("optedout", "the app stopped", |a| {
        !a.running && a.pending.is_none() && !a.auto_start
    });

    manifest["version"] = json!("2.0.0");
    tray.write_manifest("optedout", manifest);
    tray.wait_app("optedout", "the new version found", |a| {
        a.version == "2.0.0"
    });
    std::thread::sleep(Duration::from_secs(4));
    let app = tray.wait_app("optedout", "the app", |_| true);
    assert!(!app.running && !app.should_run, "{app:?}");
}

/// An app Traybay found running (it did not start it) is never stopped
/// because its manifest changed; Details says what to do.
#[test]
fn an_app_traybay_did_not_start_is_not_stopped_when_its_manifest_changes() {
    let tray = Tray::start();
    let mut found = External::start(
        &tray.run_dir(),
        &[
            "--id",
            "foundold",
            "--status",
            "file",
            "--interval-seconds",
            "1",
        ],
    );
    let pid = found.child.id();
    // Running before its manifest arrives: otherwise "start with Traybay"
    // starts a copy of its own first.
    let written = tray.run_dir().join("foundold.status.json");
    let end = Instant::now() + DEADLINE;
    while !written.exists() {
        assert!(Instant::now() < end, "the found app writes its status");
        std::thread::sleep(Duration::from_millis(100));
    }
    let status = json!({ "type": "file", "intervalSeconds": 1 });
    let args = ["--status", "file", "--interval-seconds", "1"];
    let mut manifest = fake_manifest(
        "foundold",
        status,
        &args,
        json!({ "autoStartDefault": true }),
    );
    tray.write_manifest("foundold", manifest.clone());
    ready_root(&tray, "foundold", "the running app adopted", |p| p == pid);

    let install = installed_copy();
    manifest["version"] = json!("2.0.0");
    manifest["installDir"] = json!(install.path().display().to_string());
    tray.write_manifest("foundold", manifest);
    let app = tray.wait_app("foundold", "a note in Details", |a| {
        a.version == "2.0.0" && a.notes.iter().any(|n| n.contains("before its update"))
    });
    let note = app
        .notes
        .iter()
        .find(|n| n.contains("before its update"))
        .unwrap();
    assert!(note.contains("Quit it"), "{note}");
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        matches!(found.child.try_wait(), Ok(None)),
        "the app Traybay did not start is still running"
    );
    let app = tray.wait_app("foundold", "the app", |_| true);
    assert!(app.running, "{app:?}");
}

#[test]
fn an_app_with_a_demand_rule_sleeps_until_its_process_runs() {
    let tray = Tray::start();
    // A program named "demandprobe" plays the browser.
    let probe_dir = tempfile::tempdir().unwrap();
    let probe = probe_dir
        .path()
        .join(format!("demandprobe{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(fake_module(), &probe).unwrap();
    tray.write_manifest(
        "sleepy",
        fake_manifest(
            "sleepy",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--interval-seconds", "1"],
            json!({
                "lifecycle": { "demand": { "processes": ["demandprobe"], "stopAfterMinutes": 1 } },
                "autoStartDefault": true
            }),
        ),
    );
    let app = tray.wait_app("sleepy", "the app to sleep", |a| a.state == "idle");
    assert_eq!(app.level, LevelName::Ok, "sleeping is healthy");
    assert!(!app.running);

    let mut child = Command::new(&probe)
        .args([
            "--id",
            "probe",
            "--status",
            "file",
            "--exit-after-seconds",
            "120",
        ])
        .env("TRAYBAY_RUN_DIR", tray.run_dir())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let app = tray.wait_app("sleepy", "the app to wake up", |a| a.state == "ready");
    assert!(app.running);
    let _ = child.kill();
    let _ = child.wait();
}

// ---- a settings file that cannot be read (D66) -----------------------------

/// What the user chose: start at sign-in on, and an app whose manifest says
/// "start with Traybay" turned off for it.
const CHOSEN: &str = r#"{
  "schemaVersion": 1,
  "startup": { "launchAtSignIn": true },
  "apps": { "turnedoff": { "autoStart": false } }
}
"#;

/// The same file after a hand edit with a typo: the comma at the end of
/// line 3 is gone.
const TYPO: &str = r#"{
  "schemaVersion": 1,
  "startup": { "launchAtSignIn": true }
  "apps": { "turnedoff": { "autoStart": false } }
}
"#;

/// An app whose manifest asks to start with Traybay.
fn write_turned_off_app(tray: &Tray) {
    tray.write_manifest(
        "turnedoff",
        fake_manifest(
            "turnedoff",
            json!({ "type": "file", "intervalSeconds": 1 }),
            &["--status", "file", "--interval-seconds", "1"],
            json!({ "autoStartDefault": true }),
        ),
    );
}

/// The four things a settings file that cannot be read must not break,
/// checked together so a failure names every one that broke: (a) the sign-in
/// entry is as it was, (b) the app turned off in the last good settings has
/// not started, (c) nothing was written over the file, not even after clicks
/// in the window, and (d) the user is told, with the file and `says`.
fn broken_file_failures(tray: &Tray, text: &str, says: &str) -> Vec<String> {
    use traybay_platform::autostart::Autostart;

    tray.wait("the app found", |s| {
        s.apps.iter().any(|a| a.id == "turnedoff")
    });
    // Ten ticks: time enough for a start that should not happen.
    std::thread::sleep(Duration::from_secs(2));
    tray.send(HostCommand::SetNotifications(false));
    tray.send(HostCommand::SetAutoStart {
        app: "turnedoff".into(),
        on: true,
    });
    tray.send(HostCommand::SetLaunchAtSignIn(false));
    std::thread::sleep(Duration::from_secs(1));
    let s = tray.latest.lock().unwrap().clone().unwrap();
    let mut failures = Vec::new();

    let entry = tray.sign_in.as_ref().unwrap().state();
    if entry != Autostart::Ours {
        failures.push(format!("(a) the sign-in entry was changed: {entry:?}"));
    }
    let app = s.apps.iter().find(|a| a.id == "turnedoff").unwrap();
    if app.running || app.should_run {
        failures.push(format!(
            "(b) the app was started: running {}, should run {}, state {}",
            app.running, app.should_run, app.state
        ));
    }
    let now = std::fs::read_to_string(&tray.folders.settings_file).unwrap_or_default();
    if now != text {
        failures.push(format!("(c) the file was written over: {now}"));
    }
    let file = tray.folders.settings_file.display().to_string();
    let told = s.level >= LevelName::Attention
        && s.reason.as_deref().is_some_and(|r| r.contains(says))
        && s.problems
            .iter()
            .any(|p| p.file == file && p.message.contains(says))
        && s.settings
            .error
            .as_deref()
            .is_some_and(|e| e.contains(says));
    if !told {
        failures.push(format!(
            "(d) the user is not told (wanted {says:?} for {file}): level {:?}, reason {:?}, problems {:?}, settings error {:?}",
            s.level, s.reason, s.problems, s.settings.error
        ));
    }
    failures
}

/// A typo in a file that read before: Traybay runs on the last good copy, so
/// start at sign-in stays on and the app turned off stays off, the file is
/// left as it is, and the user sees the error with its line. Fixed by hand
/// and reloaded, the file applies again without a restart.
#[test]
fn a_typo_in_the_settings_changes_nothing_and_runs_on_the_last_good_copy() {
    use traybay_platform::autostart::Autostart;

    let mut tray = Tray::with(Some(CHOSEN), Some(SignIn::new("lastgood")));
    write_turned_off_app(&tray);
    tray.wait_app("turnedoff", "the app found, not started", |a| !a.should_run);
    assert_eq!(tray.sign_in.as_ref().unwrap().state(), Autostart::Ours);

    tray.stop_host();
    std::fs::write(&tray.folders.settings_file, TYPO).unwrap();
    *tray.latest.lock().unwrap() = None;
    tray.start_host();
    let failures = broken_file_failures(&tray, TYPO, "line 4");
    assert!(failures.is_empty(), "{failures:#?}");
    let s = tray.latest.lock().unwrap().clone().unwrap();
    assert!(
        s.settings.launch_at_sign_in,
        "the last good choice is shown"
    );
    assert!(
        s.settings
            .error
            .as_deref()
            .is_some_and(|e| e.contains("last good copy")),
        "{:?}",
        s.settings.error
    );

    // Fixed by hand, then "Reload settings": no restart needed.
    let fixed = CHOSEN.replace(
        "\"schemaVersion\": 1,",
        "\"schemaVersion\": 1, \"notifications\": false,",
    );
    std::fs::write(&tray.folders.settings_file, &fixed).unwrap();
    tray.send(HostCommand::ReloadSettings);
    let s = tray.wait("the fixed file read", |s| {
        s.settings.error.is_none() && s.problems.is_empty() && !s.settings.notifications
    });
    assert!(s.settings.launch_at_sign_in);
    assert_eq!(tray.sign_in.as_ref().unwrap().state(), Autostart::Ours);
    // Saving works again, on top of the fixed file.
    tray.send(HostCommand::SetUpdateMode(UpdateMode::Off));
    tray.wait("the change", |s| s.settings.update_mode == "off");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tray.folders.settings_file).unwrap())
            .unwrap();
    assert_eq!(saved["notifications"], false);
    assert_eq!(saved["updates"]["check"], false);
    assert_eq!(saved["apps"]["turnedoff"]["autoStart"], false);
}

/// A settings file that cannot be read and no last good copy (the first
/// start after an update, or the copy deleted): Traybay changes no sign-in
/// entry and starts no app on its own until the file reads. Fixed and
/// reloaded, the file's choices apply at once.
#[test]
fn a_broken_settings_file_with_no_last_good_copy_starts_nothing_and_keeps_the_sign_in_entry() {
    use traybay_platform::autostart::{self, Autostart};

    let sign_in = SignIn::new("nolastgood");
    autostart::enable(&sign_in.location, &sign_in.command).unwrap();
    let tray = Tray::with(Some(TYPO), Some(sign_in));
    write_turned_off_app(&tray);
    let failures = broken_file_failures(&tray, TYPO, "line 4");
    assert!(failures.is_empty(), "{failures:#?}");

    // Fixed by hand, then "Reload settings": the file's choices apply, so
    // the entry goes and the app starts with Traybay, as its manifest asks.
    std::fs::write(
        &tray.folders.settings_file,
        r#"{ "schemaVersion": 1, "startup": { "launchAtSignIn": false } }"#,
    )
    .unwrap();
    tray.send(HostCommand::ReloadSettings);
    tray.wait("the fixed file read", |s| {
        s.settings.error.is_none() && s.problems.is_empty()
    });
    tray.wait_app("turnedoff", "the app started with Traybay", |a| {
        a.should_run && a.running
    });
    assert_eq!(tray.sign_in.as_ref().unwrap().state(), Autostart::Off);
}

/// A file a later Traybay wrote (a newer `schemaVersion`), after going back
/// a version: the same as a broken file, with its own message.
#[test]
fn a_newer_settings_file_changes_nothing() {
    use traybay_platform::autostart;

    let newer = CHOSEN.replace("\"schemaVersion\": 1", "\"schemaVersion\": 3");
    let sign_in = SignIn::new("newer");
    autostart::enable(&sign_in.location, &sign_in.command).unwrap();
    let tray = Tray::with(Some(&newer), Some(sign_in));
    write_turned_off_app(&tray);
    let failures = broken_file_failures(&tray, &newer, "newer");
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A hand edit made while Traybay runs is not undone by the next click in
/// the window: the file is read again before a save when it changed.
#[test]
fn a_hand_edit_survives_the_next_click() {
    let tray = tray_with_settings(json!({ "schemaVersion": 1 }));
    tray.wait("a snapshot", |s| s.settings.notifications);
    std::fs::write(
        &tray.folders.settings_file,
        r#"{ "schemaVersion": 1, "notifications": false, "history": { "keepDays": 3 } }"#,
    )
    .unwrap();
    tray.send(HostCommand::SetUpdateMode(UpdateMode::Off));
    let s = tray.wait("the change", |s| s.settings.update_mode == "off");
    assert!(!s.settings.notifications, "the hand edit is in use");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tray.folders.settings_file).unwrap())
            .unwrap();
    assert_eq!(saved["notifications"], false, "{saved}");
    assert_eq!(saved["history"]["keepDays"], 3, "{saved}");
    assert_eq!(saved["updates"]["check"], false, "{saved}");
}
