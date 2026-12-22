//! Discovery: every `*.json` in the modules folder becomes an app (spec 3,
//! plan 4.1). A manifest that cannot be used is reported, never dropped
//! silently: the hub shows it as a problem row.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::Value;
use traybay_contract::manifest::{Manifest, StatusSource};
use traybay_contract::validate::{Kind, validate_as};

/// A manifest the host can use.
#[derive(Debug, Clone, PartialEq)]
pub struct Discovered {
    pub manifest: Manifest,
    pub file: PathBuf,
    /// Things worth knowing that do not stop the app, such as fields this
    /// host does not know (spec section 10: ignored at run time).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// Not a valid manifest.
    Invalid,
    /// A contract major newer than this host's.
    NewerContract,
    /// An earlier contract's manifest in Traybay's modules folder.
    OlderContract,
    /// A `builtin` manifest in the modules folder, which only the host ships.
    Builtin,
    /// Another manifest with the same id won.
    Duplicate,
}

/// A manifest the host cannot use, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub file: PathBuf,
    pub id: Option<String>,
    pub kind: ProblemKind,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Discovery {
    pub apps: BTreeMap<String, Discovered>,
    pub problems: Vec<Problem>,
}

/// Reads every `*.json` in `dir`, keeping the newer of two manifests for one
/// id. A missing folder has no apps.
pub fn discover(dir: &Path) -> Discovery {
    let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();

    let mut discovery = Discovery::default();
    for file in files {
        match read_manifest(&file) {
            Err(problem) => discovery.problems.push(problem),
            Ok(found) => {
                let id = found.manifest.id.clone();
                match discovery.apps.remove(&id) {
                    None => {
                        discovery.apps.insert(id, found);
                    }
                    Some(existing) => {
                        let (winner, loser) = if newer(&found.manifest, &existing.manifest) {
                            (found, existing)
                        } else {
                            (existing, found)
                        };
                        discovery.problems.push(Problem {
                            file: loser.file.clone(),
                            id: Some(id.clone()),
                            kind: ProblemKind::Duplicate,
                            message: format!(
                                "Another manifest for {id} wins: {} (version {})",
                                winner.file.display(),
                                winner.manifest.version
                            ),
                        });
                        discovery.apps.insert(id, winner);
                    }
                }
            }
        }
    }
    discovery
}

/// Whether `a` is a newer version than `b` (SemVer; unparsable versions lose).
fn newer(a: &Manifest, b: &Manifest) -> bool {
    match (
        semver::Version::parse(&a.version),
        semver::Version::parse(&b.version),
    ) {
        (Ok(a), Ok(b)) => a > b,
        (Ok(_), Err(_)) => true,
        _ => false,
    }
}

/// Whether a schema issue is only an unknown field, which a host ignores at
/// run time (spec section 10).
fn is_unknown_field(issue: &traybay_contract::Issue) -> bool {
    issue.code == "schema"
        && issue
            .message
            .contains("Additional properties are not allowed")
}

fn problem(file: &Path, kind: ProblemKind, id: Option<String>, message: String) -> Problem {
    Problem {
        file: file.to_path_buf(),
        id,
        kind,
        message,
    }
}

/// The manifest's JSON, or why it cannot be read.
fn read_value(file: &Path) -> Result<Value, Problem> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        problem(
            file,
            ProblemKind::Invalid,
            None,
            format!("Manifest unreadable: {e}"),
        )
    })?;
    traybay_contract::parse_json(&text).map_err(|e| {
        problem(
            file,
            ProblemKind::Invalid,
            None,
            format!("Manifest invalid: not JSON ({e})"),
        )
    })
}

/// The `id` of a manifest's JSON, when it has one.
fn id_of(value: &Value) -> Option<String> {
    value.get("id").and_then(Value::as_str).map(str::to_string)
}

/// A manifest in Traybay's modules folder: contract 3.
pub fn read_manifest(file: &Path) -> Result<Discovered, Problem> {
    let value = read_value(file)?;
    let id = id_of(&value);
    let contract = value.get("contract").and_then(Value::as_u64);
    if value.get("schemaVersion").is_some() {
        return Err(problem(
            file,
            ProblemKind::OlderContract,
            id,
            "A contract 1 modular.json, which Traybay does not read; the app needs a contract 3 manifest".into(),
        ));
    }
    if let Some(major) = contract.filter(|c| *c < u64::from(traybay_contract::CONTRACT)) {
        return Err(problem(
            file,
            ProblemKind::OlderContract,
            id,
            format!(
                "A contract {major} manifest in Traybay's modules folder; the app needs a contract 3 manifest here"
            ),
        ));
    }
    from_value(file, value)
}

/// A manifest from its JSON, checked against contract 3's schema and rules.
fn from_value(file: &Path, value: Value) -> Result<Discovered, Problem> {
    let id = id_of(&value);
    if let Some(major) = value
        .get("contract")
        .and_then(Value::as_u64)
        .filter(|c| *c > u64::from(traybay_contract::CONTRACT))
    {
        return Err(problem(
            file,
            ProblemKind::NewerContract,
            id,
            format!("Needs a newer {} (contract {major})", crate::PRODUCT_NAME),
        ));
    }
    let file_name = file.file_name().and_then(|n| n.to_str());
    let report = validate_as(Kind::Manifest, &value, file_name);
    let (ignored, issues): (Vec<_>, Vec<_>) = report.issues.into_iter().partition(is_unknown_field);
    if let Some(first) = issues.first() {
        return Err(problem(
            file,
            ProblemKind::Invalid,
            id,
            format!("Manifest invalid: {first}"),
        ));
    }
    let manifest: Manifest = serde_json::from_value(value).map_err(|e| {
        problem(
            file,
            ProblemKind::Invalid,
            id.clone(),
            format!("Manifest invalid: {e}"),
        )
    })?;
    if matches!(manifest.status, StatusSource::Builtin) {
        return Err(problem(
            file,
            ProblemKind::Builtin,
            id,
            format!(
                "A builtin manifest in the modules folder: only {} ships those",
                crate::PRODUCT_NAME
            ),
        ));
    }
    let notes = ignored
        .iter()
        .map(|i| format!("ignored: {}", i.message))
        .collect();
    Ok(Discovered {
        manifest,
        file: file.to_path_buf(),
        notes,
    })
}

/// Watches the modules folder and sends `()` on every change. Keep the
/// watcher alive as long as changes matter.
pub fn watch(dir: &Path, changed: Sender<()>) -> notify::Result<RecommendedWatcher> {
    std::fs::create_dir_all(dir).map_err(notify::Error::io)?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok() {
            let _ = changed.send(());
        }
    })?;
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// Watches one file (through its folder) and sends `()` when it changes.
/// Events for the folder's other files are not sent. Keep the watcher alive
/// as long as changes matter.
pub fn watch_file(file: &Path, changed: Sender<()>) -> notify::Result<RecommendedWatcher> {
    let dir = file
        .parent()
        .ok_or_else(|| notify::Error::generic("the file has no folder"))?;
    let name = file.file_name().map(|n| n.to_os_string());
    std::fs::create_dir_all(dir).map_err(notify::Error::io)?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && may_change(&event, name.as_deref())
        {
            let _ = changed.send(());
        }
    })?;
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// Whether `event` may be a change to the file called `name`. A "rescan"
/// event names no path: the system dropped changes, and the file may be in
/// them.
fn may_change(event: &notify::Event, name: Option<&OsStr>) -> bool {
    event.need_rescan() || event.paths.iter().any(|p| p.file_name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, version: &str) -> String {
        format!(
            r#"{{ "contract": 3, "id": "{id}", "name": "App {id}", "version": "{version}",
                 "installDir": "/opt/{id}", "status": {{ "type": "file" }} }}"#
        )
    }

    #[test]
    fn reads_valid_manifests_and_reports_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("alpha.json", &manifest("alpha", "1.0.0"));
        write("broken.json", "{ not json");
        write("wrong-name.json", &manifest("other", "1.0.0"));
        write(
            "newer.json",
            r#"{ "contract": 4, "id": "newer", "name": "N", "version": "1.0.0" }"#,
        );
        write(
            "old.json",
            r#"{ "schemaVersion": 2, "id": "old", "name": "Old" }"#,
        );
        write(
            "older.json",
            &manifest("older", "1.0.0").replace(r#""contract": 3"#, r#""contract": 2"#),
        );
        write(
            "system.json",
            r#"{ "contract": 3, "id": "system", "name": "System", "version": "1.0.0", "status": { "type": "builtin" } }"#,
        );
        write("notes.txt", "not a manifest");
        write(".hidden.json", "{}");

        let found = discover(dir.path());
        assert_eq!(found.apps.keys().collect::<Vec<_>>(), ["alpha"]);
        let kinds: Vec<_> = found.problems.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [
                ProblemKind::Invalid,
                ProblemKind::NewerContract,
                ProblemKind::OlderContract,
                ProblemKind::OlderContract,
                ProblemKind::Builtin,
                ProblemKind::Invalid,
            ]
        );
        assert!(found.problems[5].message.contains("id-file-name"));
        assert_eq!(
            found.problems[1].message,
            "Needs a newer Traybay (contract 4)"
        );
        assert!(found.problems[3].message.contains("contract 2"));
    }

    #[test]
    fn unknown_fields_are_ignored_with_a_note() {
        let dir = tempfile::tempdir().unwrap();
        let text = manifest("alpha", "1.0.0")
            .replace(r#""contract": 3,"#, r#""contract": 3, "laterField": true,"#);
        std::fs::write(dir.path().join("alpha.json"), text).unwrap();
        let found = discover(dir.path());
        assert!(found.problems.is_empty(), "{:?}", found.problems);
        assert_eq!(found.apps["alpha"].notes.len(), 1);
    }

    #[test]
    fn the_newer_of_two_manifests_wins() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("a")).unwrap();
        std::fs::write(dir.path().join("alpha.json"), manifest("alpha", "1.2.0")).unwrap();
        // The same id under a name that the file-name rule allows.
        std::fs::write(
            dir.path().join("manifest.json"),
            manifest("alpha", "1.10.0"),
        )
        .unwrap();
        let found = discover(dir.path());
        assert_eq!(found.apps["alpha"].manifest.version, "1.10.0");
        assert_eq!(found.problems.len(), 1);
        assert_eq!(found.problems[0].kind, ProblemKind::Duplicate);
    }

    #[test]
    fn a_missing_folder_has_no_apps() {
        let found = discover(Path::new("/does/not/exist/traybay"));
        assert!(found.apps.is_empty() && found.problems.is_empty());
    }

    #[test]
    fn a_rescan_event_without_a_path_may_be_a_change() {
        use notify::event::{Event, EventKind, Flag};
        let name = Some(OsStr::new("settings.json"));
        let rescan = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        assert!(may_change(&rescan, name));
        let ours = Event::new(EventKind::Any).add_path("modules/settings.json".into());
        assert!(may_change(&ours, name));
        let another = Event::new(EventKind::Any).add_path("modules/other.json".into());
        assert!(!may_change(&another, name));
        assert!(!may_change(&Event::new(EventKind::Other), name));
    }
}
