//! The contract 2 bridge against contract 2's own examples and fixtures
//! (`spec/v2/`): read through [`translate`], each is exactly as valid, with
//! the same rule codes, as contract 2 said.

use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::{Value, json};
use traybay_contract::validate::{Kind, validate_as};

use super::*;
use crate::discovery::{Contract, ProblemKind};

fn spec_v2() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/v2")
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
}

fn read(path: &Path) -> Value {
    traybay_contract::parse_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn contract_2_examples_read_as_contract_3() {
    let examples = json_files(&spec_v2().join("examples"));
    assert_eq!(examples.len(), 4, "{examples:?}");
    for path in examples {
        let value = read(&path);
        assert_eq!(value["contract"], 2, "{}", path.display());
        let translated = translate(value);
        let text = translated.to_string();
        assert!(!text.contains("N8TRAY"), "{text}");
        assert!(!text.contains("/n8/v2/"), "{text}");
        let report = validate_as(
            Kind::Manifest,
            &translated,
            path.file_name().unwrap().to_str(),
        );
        assert!(report.is_valid(), "{}: {:?}", path.display(), report.issues);
    }
}

#[test]
fn contract_2_fixtures_keep_their_verdicts() {
    let dir = spec_v2().join("fixtures/manifest");
    let mut checked = 0;
    for path in json_files(&dir.join("valid")) {
        let report = validate_as(Kind::Manifest, &translate(read(&path)), None);
        assert!(report.is_valid(), "{}: {:?}", path.display(), report.issues);
        checked += 1;
    }
    for path in json_files(&dir.join("invalid")) {
        let value = read(&path);
        if value.get("contract") != Some(&json!(2)) {
            // Not contract 2: the bridge refuses it before translating.
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let code = name.split('.').next().unwrap();
        let file_name = (code == "id-file-name").then_some(name.as_str());
        let report = validate_as(Kind::Manifest, &translate(value), file_name);
        assert!(
            report.issues.iter().any(|i| i.code == code),
            "{name}: wanted {code}, got {:?}",
            report.issues
        );
        checked += 1;
    }
    assert!(checked > 30, "{checked}");
}

#[test]
fn translates_only_the_names() {
    let value = json!({
        "$schema": "https://raw.githubusercontent.com/n8watkins/n8tray/main/spec/schema/manifest.schema.json",
        "contract": 2, "id": "x", "name": "X", "version": "1.0.0",
        "installDir": "%N8TRAY_APPS%/x/1.0.0",
        "status": { "type": "http", "url": "http://127.0.0.1:7477/n8/v2/status" },
        "run": { "program": "x.exe", "args": ["--tools", "%N8TRAY_TOOLS%/t"] },
        "description": "Talks to /n8/v2/ itself"
    });
    assert_eq!(
        translate(value),
        json!({
            "contract": 3, "id": "x", "name": "X", "version": "1.0.0",
            "installDir": "%TRAYBAY_APPS%/x/1.0.0",
            "status": { "type": "http", "url": "http://127.0.0.1:7477/traybay/v3/status" },
            "run": { "program": "x.exe", "args": ["--tools", "%TRAYBAY_TOOLS%/t"] },
            "description": "Talks to /n8/v2/ itself"
        })
    );
}

fn manifest(id: &str, contract: u32) -> String {
    let url = if contract == 2 {
        "http://127.0.0.1:7001/n8/v2/status"
    } else {
        "http://127.0.0.1:7001/traybay/v3/status"
    };
    format!(
        r#"{{ "contract": {contract}, "id": "{id}", "name": "App {id}", "version": "1.0.0",
             "installDir": "/opt/{id}", "status": {{ "type": "http", "url": "{url}" }} }}"#
    )
}

#[test]
fn reads_the_old_folder_and_the_new_one_wins() {
    let dir = tempfile::tempdir().unwrap();
    let old = OldFolders::under(&dir.path().join("N8Tray"));
    let new_modules = dir.path().join("Traybay/modules");
    std::fs::create_dir_all(&old.modules).unwrap();
    std::fs::create_dir_all(&new_modules).unwrap();
    std::fs::write(old.modules.join("voicedock.json"), manifest("voicedock", 2)).unwrap();
    std::fs::write(old.modules.join("hotkeys.json"), manifest("hotkeys", 2)).unwrap();
    std::fs::write(old.modules.join("moved.json"), manifest("moved", 3)).unwrap();
    std::fs::write(new_modules.join("hotkeys.json"), manifest("hotkeys", 3)).unwrap();

    let bridged = discover(&old, true);
    assert_eq!(
        bridged.apps.keys().collect::<Vec<_>>(),
        ["hotkeys", "voicedock"]
    );
    let voicedock = &bridged.apps["voicedock"];
    assert_eq!(voicedock.contract, Contract::Bridged);
    assert_eq!(voicedock.notes, [OLD_CONTRACT_NOTE]);
    assert_eq!(
        voicedock.manifest.status.origin(),
        Some("http://127.0.0.1:7001")
    );
    assert_eq!(bridged.problems.len(), 1);
    assert_eq!(bridged.problems[0].kind, ProblemKind::Invalid);
    assert!(bridged.problems[0].message.contains("belongs in Traybay's"));

    let mut found = crate::discovery::discover(&new_modules);
    let ignored = merge(&mut found, bridged);
    assert_eq!(
        ignored,
        [("hotkeys".to_string(), old.modules.join("hotkeys.json"))]
    );
    assert_eq!(found.apps["hotkeys"].contract, Contract::Current);
    assert_eq!(found.apps["voicedock"].contract, Contract::Bridged);
}

#[test]
fn the_protocols() {
    assert_eq!(Contract::Bridged.protocol(), PROTOCOL);
    assert_eq!(
        PROTOCOL.status_url("http://127.0.0.1:7001"),
        "http://127.0.0.1:7001/n8/v2/status"
    );
    assert_eq!(
        Contract::Current
            .protocol()
            .status_url("http://127.0.0.1:7001"),
        "http://127.0.0.1:7001/traybay/v3/status"
    );
}

#[test]
fn a_contract_2_status_counts_only_for_a_bridged_app() {
    let dir = tempfile::tempdir().unwrap();
    let t = crate::util::timestamp(Utc::now());
    std::fs::write(
        dir.path().join("a.status.json"),
        format!(
            r#"{{ "contract": 2, "id": "a", "version": "1.0.0", "updatedAt": "{t}",
                 "pid": 42, "pidStartedAt": "{t}", "state": "ready", "summary": "Ready",
                 "resources": {{ "sampledAt": "{t}", "intervalSeconds": 5, "processes": [] }} }}"#
        ),
    )
    .unwrap();
    let read = |protocol| {
        crate::status_io::read_status_file(dir.path(), "a", protocol, Utc::now(), |_, _| true)
    };
    assert!(matches!(
        read(PROTOCOL),
        crate::status_io::Observation::Live(_)
    ));
    assert!(matches!(
        read(crate::status_io::CURRENT),
        crate::status_io::Observation::Invalid(_)
    ));
}

#[test]
fn the_bridge_holds_the_old_lock_and_writes_the_old_lease() {
    let dir = tempfile::tempdir().unwrap();
    let old = OldFolders::under(&dir.path().join("N8Tray"));
    let mut bridge = Bridge::new(old.clone(), 4242, Utc::now());
    // No old folder: nothing to bridge, and nothing created.
    assert!(!bridge.try_lock().unwrap());
    assert!(!old.base.exists());
    assert!(!bridge.tick(Utc::now(), &["x".into()]).unwrap());

    std::fs::create_dir_all(&old.base).unwrap();
    assert!(bridge.try_lock().unwrap());
    assert!(
        crate::lease::HostLock::acquire(&old.run).unwrap().is_none(),
        "an old copy finds another host running"
    );
    assert!(bridge.tick(Utc::now(), &["voicedock".into()]).unwrap());
    let lease: Value =
        serde_json::from_str(&std::fs::read_to_string(old.run.join("host.json")).unwrap()).unwrap();
    assert_eq!(lease["contract"], 2);
    assert_eq!(lease["host"], "n8tray");
    assert_eq!(lease["hosting"], json!(["voicedock"]));
    assert_eq!(lease["pid"], 4242);
}

/// Until the move is done, the apps the old host installed are where it put
/// them; after it, in Traybay's folders.
#[test]
fn installed_apps_are_in_the_old_folder_until_the_move_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let old = OldFolders::under(&dir.path().join("N8Tray"));
    std::fs::create_dir_all(&old.modules).unwrap();
    let mut m: Value = serde_json::from_str(&manifest("kit", 2)).unwrap();
    m["installDir"] = json!("%N8TRAY_APPS%/kit/1.0.0");
    std::fs::write(old.modules.join("kit.json"), m.to_string()).unwrap();
    let kit = old.base.join("apps").join("kit").join("1.0.0");
    std::fs::create_dir_all(&kit).unwrap();
    std::fs::create_dir_all(old.base.join("tools").join("t")).unwrap();
    let before = discover(&old, false);
    let dir_of = |d: &Discovery| d.apps["kit"].manifest.install_dir.clone().unwrap();
    assert_eq!(PathBuf::from(dir_of(&before)), kit);
    assert_eq!(dir_of(&discover(&old, true)), "%TRAYBAY_APPS%/kit/1.0.0");
    assert_eq!(
        in_old(&old, "%TRAYBAY_TOOLS%\\t"),
        Some(old.base.join("tools").join("t").display().to_string())
    );
    assert_eq!(in_old(&old, "C:/Apps/kit"), None);
    assert_eq!(in_old(&old, "%LOCALAPPDATA%/kit"), None);
    // Once the move has taken it (the journal not yet done), the
    // placeholder is Traybay's for it, while what is left stays old.
    std::fs::remove_dir_all(old.base.join("apps")).unwrap();
    assert_eq!(dir_of(&discover(&old, false)), "%TRAYBAY_APPS%/kit/1.0.0");
    assert_eq!(in_old(&old, "%TRAYBAY_APPS%/kit/1.0.0"), None);
    assert!(in_old(&old, "%TRAYBAY_TOOLS%/t").is_some());
}

static POWERSHELL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While the PowerShell tray runs, the bridge holds nothing and hosts
/// nothing, as with an old copy holding the lock; when it is gone, the
/// bridge takes the lock.
#[test]
fn the_powershell_tray_counts_as_an_old_host() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let old = OldFolders::under(&dir.path().join("N8Tray"));
    std::fs::create_dir_all(&old.base).unwrap();
    let mut bridge = Bridge::new(old.clone(), 4242, Utc::now())
        .with_powershell_check(|| POWERSHELL.load(Ordering::SeqCst));
    POWERSHELL.store(true, Ordering::SeqCst);
    assert!(!bridge.try_lock().unwrap());
    assert!(bridge.held_message().contains(POWERSHELL_TRAY_MUTEX));
    assert!(!bridge.tick(Utc::now(), &["x".into()]).unwrap());
    POWERSHELL.store(false, Ordering::SeqCst);
    assert!(bridge.try_lock().unwrap());
    // It starts again while the bridge hosts: the lock is let go.
    POWERSHELL.store(true, Ordering::SeqCst);
    assert!(!bridge.try_lock().unwrap());
    assert!(!bridge.active());
    assert!(crate::lease::HostLock::acquire(&old.run).unwrap().is_some());
}

#[test]
fn the_bridge_s_folders() {
    let old = OldFolders::under(Path::new("C:/Users/x/AppData/Local/N8Tray"));
    assert_eq!(
        old.run,
        Path::new("C:/Users/x/AppData/Local/N8Tray").join("run")
    );
    assert_eq!(
        spawn_env(&old)
            .into_iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
        ["N8TRAY_RUN_DIR", "N8TRAY_MODULES_DIR"]
    );
}
