//! The contract 2 bridge end to end (`traybay_core::legacy`): one host hosts
//! a contract 3 fake module from Traybay's folders and a contract 2 one
//! (`traybay-fake-module-v2`) from an old N8 Tray folder, with real
//! processes, HTTP and status files, in temporary folders.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use traybay_core::folders::Folders;
use traybay_core::host::{self, Command as HostCommand, Event, HostHandle, Options};
use traybay_core::legacy::{OLD_CONTRACT_NOTE, OldFolders};
use traybay_core::model::{AppView, HostSnapshot};

const DEADLINE: Duration = Duration::from_secs(60);

/// Builds a package's binary once and returns its path.
fn binary(package: &str, bin: &str) -> PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "build",
            "--locked",
            "-p",
            package,
            "--bin",
            bin,
            "--message-format=json",
        ])
        .stderr(Stdio::inherit())
        .output()
        .expect("cargo runs");
    assert!(output.status.success(), "{bin} builds");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
        .find(|p| p.file_stem().is_some_and(|s| s == bin))
        .expect("cargo names the executable")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A manifest that starts `exe` serving HTTP status on `port` for `contract`.
fn manifest(exe: &Path, id: &str, contract: u32, port: u16) -> Value {
    let path = if contract == 2 { "n8/v2" } else { "traybay/v3" };
    json!({
        "contract": contract,
        "id": id,
        "name": format!("Fake {id}"),
        "version": "1.0.0",
        "installDir": exe.parent().unwrap().display().to_string(),
        "status": { "type": "http", "url": format!("http://127.0.0.1:{port}/{path}/status"), "intervalSeconds": 1, "timeoutMs": 1000 },
        "run": {
            "program": exe.file_name().unwrap().to_string_lossy(),
            "args": ["--status", "http", "--port", port.to_string(), "--interval-seconds", "1", "--id", id, "--exit-after-seconds", "300"],
            "stop": { "type": "http", "graceSeconds": 5 }
        },
        "autoStartDefault": true
    })
}

fn wait(
    latest: &Mutex<Option<Arc<HostSnapshot>>>,
    what: &str,
    check: impl Fn(&HostSnapshot) -> bool,
) -> Arc<HostSnapshot> {
    let end = Instant::now() + DEADLINE;
    while Instant::now() < end {
        let snapshot = latest.lock().unwrap().clone();
        if let Some(s) = snapshot
            && check(&s)
        {
            return s;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!(
        "timed out waiting for {what}; last snapshot: {}",
        serde_json::to_string_pretty(&latest.lock().unwrap().as_deref()).unwrap()
    );
}

fn app<'a>(s: &'a HostSnapshot, id: &str) -> Option<&'a AppView> {
    s.apps.iter().find(|a| a.id == id)
}

fn lease(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

#[test]
fn hosts_contract_2_apps_from_the_old_folder_next_to_contract_3_apps() {
    let v3 = binary("traybay-conformance", "traybay-fake-module");
    let v2 = binary("traybay-fake-module-v2", "traybay-fake-module-v2");
    let dir = tempfile::tempdir().unwrap();
    let mut folders = Folders::under(&dir.path().join("Traybay"));
    let old = OldFolders::under(&dir.path().join("N8Tray"));
    folders.bridge = Some(old.clone());
    std::fs::create_dir_all(&folders.modules).unwrap();
    std::fs::create_dir_all(&old.modules).unwrap();

    let (p2, p3, p_both) = (free_port(), free_port(), free_port());
    let write = |dir: &Path, id: &str, m: Value| {
        std::fs::write(dir.join(format!("{id}.json")), m.to_string()).unwrap()
    };
    write(&old.modules, "oldapp", manifest(&v2, "oldapp", 2, p2));
    write(&folders.modules, "newapp", manifest(&v3, "newapp", 3, p3));
    // One id in both folders: the contract 3 manifest wins.
    write(&old.modules, "both", manifest(&v2, "both", 2, free_port()));
    write(&folders.modules, "both", manifest(&v3, "both", 3, p_both));

    let latest: Arc<Mutex<Option<Arc<HostSnapshot>>>> = Arc::default();
    let mut options = Options::new(folders.clone());
    options.tick = Duration::from_millis(200);
    options.sample_open = Duration::from_millis(500);
    options.sample_closed = Duration::from_millis(500);
    let sink = Arc::clone(&latest);
    let handle: HostHandle = host::start(options, move |event| {
        if let Event::Snapshot(s) = event {
            *sink.lock().unwrap() = Some(s);
        }
    })
    .expect("the host starts");

    let s = wait(&latest, "all three apps ready", |s| {
        ["oldapp", "newapp", "both"]
            .iter()
            .all(|id| app(s, id).is_some_and(|a| a.state == "ready"))
    });
    let oldapp = app(&s, "oldapp").unwrap();
    assert_eq!(
        oldapp.notes.first().map(String::as_str),
        Some(OLD_CONTRACT_NOTE)
    );
    assert!(oldapp.processes.iter().any(|p| p.verdict == "verified"));
    assert!(app(&s, "newapp").unwrap().notes.is_empty());
    assert!(
        app(&s, "both").unwrap().notes.is_empty(),
        "the contract 3 one"
    );

    // Two leases: each lists only its contract's apps.
    let end = Instant::now() + DEADLINE;
    loop {
        let new = lease(&folders.run.clone().unwrap().join("host.json"));
        let old_lease = lease(&old.run.join("host.json"));
        let ok = new["contract"] == 3
            && new["host"] == "traybay"
            && new["hosting"] == json!(["both", "newapp"])
            && old_lease["contract"] == 2
            && old_lease["host"] == "n8tray"
            && old_lease["hosting"] == json!(["oldapp"]);
        if ok {
            break;
        }
        assert!(
            Instant::now() < end,
            "the leases never settled: {new} / {old_lease}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    // Both host locks are held.
    for run in [folders.run.clone().unwrap(), old.run.clone()] {
        assert!(
            traybay_core::lease::HostLock::acquire(&run)
                .unwrap()
                .is_none(),
            "{} is held",
            run.display()
        );
    }

    // The contract 2 app's control plane is the old one: stop through
    // POST /n8/v2/actions/stop.
    handle.send(HostCommand::Action {
        app: "oldapp".into(),
        action: "stop".into(),
        component: None,
    });
    wait(&latest, "the contract 2 app to stop", |s| {
        app(s, "oldapp").is_some_and(|a| !a.running && a.pending.is_none())
    });

    // End the rest.
    let s = latest.lock().unwrap().clone().unwrap();
    let pids: Vec<u32> = s
        .apps
        .iter()
        .flat_map(|a| a.processes.iter())
        .map(|p| p.pid)
        .collect();
    handle.shutdown();
    for pid in pids {
        let _ = traybay_platform::signal::force_stop(pid);
    }
}
