//! The contract 2 bridge (docs/NATIVE-SWITCH.md, "The contract 2 bridge";
//! R1 only, ended by R2): so that no app breaks between the rename and its
//! own contract 3 release, Traybay also hosts contract 2 apps exactly as
//! N8 Tray did.
//!
//! - It reads manifests from the old modules folder (`%LOCALAPPDATA%\N8Tray\modules`)
//!   as well as Traybay's; when one id has both, the contract 3 manifest wins
//!   and the old one is ignored, with a log line ([`merge`]).
//! - For a contract 2 app it reads the token and status file from the old
//!   runtime folder, sends control requests to `/n8/v2/...` ([`PROTOCOL`]),
//!   and keeps writing the old lease `N8Tray\run\host.json` (`"contract": 2`,
//!   `"host": "n8tray"`) listing only contract 2 apps, next to the new lease
//!   listing contract 3 apps ([`Bridge`]).
//! - It opens Job Objects by their old names (`Local\N8Tray.App.<id>`) for
//!   apps that kept running across the update ([`open_container`]); an app
//!   started again gets a job under the new name.
//! - It holds the old `host.lock` as well as the new one, so an old copy
//!   started later finds "another N8 Tray is running" and exits.
//! - An app's panel says "Uses the old contract: update this app" while it
//!   is on contract 2 ([`OLD_CONTRACT_NOTE`]).
//!
//! A contract 2 manifest is contract 3 with the names changed (D48), so it
//! is read by changing the names back ([`translate`]) and checking the result
//! against contract 3's schema and rules: the bridge needs no copy of the
//! contract 2 crate.
//!
//! Everything of the bridge is in this module, with one call site per
//! concern in the host, so ending it is deleting this folder and those calls.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::Value;
use traybay_platform::container::Container;

use crate::discovery::{self, Contract, Discovered, Discovery, Problem, ProblemKind};
use crate::lease::{HostLock, LeaseWriter};
use crate::status_io::Protocol;

/// Contract 2's control plane and status documents.
pub const PROTOCOL: Protocol = Protocol {
    contract: 2,
    prefix: "/n8/v2",
};

/// The name contract 2's lease gives its host.
pub const HOST: &str = "n8tray";

/// The prefix of the Job Objects a contract 2 host made (`Local\N8Tray.App.<id>`).
pub const JOB_PREFIX: &str = "N8Tray";

/// The line an app's panel shows while it is on contract 2.
pub const OLD_CONTRACT_NOTE: &str = "Uses the old contract: update this app";

/// The folder N8 Tray kept its files in, under `%LOCALAPPDATA%`.
pub const OLD_FOLDER: &str = "N8Tray";

/// The PowerShell N8 Tray's single-instance mutex (D13). While it exists the
/// PowerShell tray hosts the old folder's apps, as an old copy holding the
/// old host lock would: no move and no bridge hosting until it is gone. A
/// safety net until R2 (no PowerShell tray is known to still start).
pub const POWERSHELL_TRAY_MUTEX: &str = "Local\\N8Tray_SingleInstance";

/// Whether the PowerShell N8 Tray runs in this session.
pub fn powershell_tray_running() -> bool {
    traybay_platform::single::mutex_exists(POWERSHELL_TRAY_MUTEX)
}

/// Points the bridge at an old N8 Tray home other than the user's, for tests
/// (with `TRAYBAY_HOME`): its `modules` and `run` folders.
pub const BRIDGE_HOME_ENV: &str = "TRAYBAY_BRIDGE_HOME";

/// The old folders the bridge reads: contract 2's modules and runtime folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldFolders {
    /// The old N8 Tray folder; the bridge does nothing while it is missing.
    pub base: PathBuf,
    pub modules: PathBuf,
    pub run: PathBuf,
}

impl OldFolders {
    /// The modules and runtime folders under one old N8 Tray folder.
    pub fn under(base: &Path) -> OldFolders {
        OldFolders {
            base: base.to_path_buf(),
            modules: base.join("modules"),
            run: base.join("run"),
        }
    }

    /// The user's old folder, `%LOCALAPPDATA%\N8Tray` (contract 2 had no
    /// install outside Windows that Traybay replaces, D46).
    pub fn for_user() -> Option<OldFolders> {
        if !cfg!(windows) {
            return None;
        }
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(|d| OldFolders::under(&PathBuf::from(d).join(OLD_FOLDER)))
    }

    /// The bridge's folders for these folders: the user's when Traybay's
    /// folders are the user's own; in a home of its own (tests) only
    /// `TRAYBAY_BRIDGE_HOME`, which the real home never reads.
    pub fn from_env(isolated: bool) -> Option<OldFolders> {
        if !isolated {
            return OldFolders::for_user();
        }
        std::env::var_os(BRIDGE_HOME_ENV)
            .filter(|v| !v.is_empty())
            .map(|home| OldFolders::under(Path::new(&home)))
    }

    /// Whether there is anything to bridge: the old folder exists.
    pub fn exists(&self) -> bool {
        self.base.is_dir()
    }
}

/// Changes a contract 2 manifest's names to contract 3's (D48): `contract`,
/// the placeholders, and the status URL's path. `$schema` goes, since it
/// names contract 2's schema. Everything else is the same in both.
pub fn translate(mut value: Value) -> Value {
    fn strings(value: &mut Value) {
        match value {
            Value::String(text) => {
                if text.contains("%N8TRAY_") {
                    *text = text
                        .replace("%N8TRAY_APPS%", "%TRAYBAY_APPS%")
                        .replace("%N8TRAY_TOOLS%", "%TRAYBAY_TOOLS%");
                }
            }
            Value::Array(items) => items.iter_mut().for_each(strings),
            Value::Object(map) => map.values_mut().for_each(strings),
            _ => {}
        }
    }
    strings(&mut value);
    if let Some(map) = value.as_object_mut() {
        map.remove("$schema");
        map.insert("contract".into(), Value::from(traybay_contract::CONTRACT));
        if let Some(Value::String(url)) = map.get_mut("status").and_then(|s| s.get_mut("url"))
            && let Some(new) = url
                .strip_suffix("/n8/v2/status")
                .map(|origin| format!("{origin}/traybay/v3/status"))
        {
            *url = new;
        }
    }
    value
}

/// A manifest in the old modules folder: contract 2, hosted through the
/// bridge. Its panel says it uses the old contract.
pub fn read_manifest(file: &Path) -> Result<Discovered, Problem> {
    let value = discovery::read_value(file)?;
    let contract = value.get("contract").and_then(Value::as_u64);
    if contract != Some(u64::from(PROTOCOL.contract)) {
        return Err(Problem {
            file: file.to_path_buf(),
            id: discovery::id_of(&value),
            kind: ProblemKind::Invalid,
            message: match contract {
                Some(3) => {
                    "A contract 3 manifest in the old modules folder: it belongs in Traybay's"
                        .into()
                }
                Some(major) => format!(
                    "A contract {major} manifest in the old modules folder, which Traybay does not read"
                ),
                None => "Not a contract 2 manifest (no contract)".into(),
            },
        });
    }
    let mut found = discovery::from_value(file, translate(value), Contract::Bridged)?;
    found.notes.insert(0, OLD_CONTRACT_NOTE.into());
    Ok(found)
}

/// Reads the old modules folder. Until the move of the data folder is done
/// (`moved` false), `%N8TRAY_APPS%` and `%N8TRAY_TOOLS%` in an `installDir`
/// name the old folder for each app still there ([`in_old`]), and Traybay's
/// for one the move already took; from then on Traybay's for every app.
pub fn discover(old: &OldFolders, moved: bool) -> Discovery {
    let mut found = discovery::discover_with(&old.modules, read_manifest);
    if !moved {
        for app in found.apps.values_mut() {
            if let Some(dir) = app
                .manifest
                .install_dir
                .as_deref()
                .and_then(|d| in_old(old, d))
            {
                app.manifest.install_dir = Some(dir);
            }
        }
    }
    found
}

/// `installDir` (after [`translate`]) in the old `apps` or `tools`, as an
/// absolute path, while it is still there; None for any other place, and
/// for a folder the move has already renamed into Traybay's (where the
/// placeholder then resolves). Uses the contract's own reading of
/// placeholders.
///
/// Step 4 renames `apps`, then `tools`, or one entry at a time when the
/// target already exists, and it can stop between any two renames (a crash,
/// a folder still in use). Each rename is atomic, so whether the folder is
/// still in the old place is the one record that never disagrees with where
/// the app is: it is read here per app rather than kept in the journal.
pub fn in_old(old: &OldFolders, install_dir: &str) -> Option<String> {
    let (placeholder, rest) = traybay_contract::paths::split_placeholder(install_dir).ok()?;
    let folder = match placeholder? {
        "%TRAYBAY_APPS%" => "apps",
        "%TRAYBAY_TOOLS%" => "tools",
        _ => return None,
    };
    let mut path = old.base.join(folder);
    for part in rest.split(['/', '\\']).filter(|p| !p.is_empty()) {
        path.push(part);
    }
    path.exists().then(|| path.display().to_string())
}

/// The apps of both folders: when an id is in both, the contract 3 manifest
/// wins and the old one is ignored. Returns the ids whose old manifest was
/// ignored, for the log.
pub fn merge(current: &mut Discovery, bridged: Discovery) -> Vec<(String, PathBuf)> {
    let mut ignored = Vec::new();
    for (id, found) in bridged.apps {
        match current.apps.entry(id) {
            std::collections::btree_map::Entry::Occupied(entry) => {
                ignored.push((entry.key().clone(), found.file));
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(found);
            }
        }
    }
    current.problems.extend(bridged.problems);
    ignored
}

/// What the bridge holds while it runs: the old host lock, and the old lease.
pub struct Bridge {
    pub old: OldFolders,
    lease: LeaseWriter,
    lock: Option<HostLock>,
    /// Whether the PowerShell tray runs ([`powershell_tray_running`]; tests
    /// pass their own).
    powershell_tray: fn() -> bool,
    /// Whether the move of the data folder is done: until then the apps the
    /// old host installed are in the old folders ([`discover`]).
    pub moved: bool,
}

impl Bridge {
    pub fn new(old: OldFolders, pid: u32, started_at: DateTime<Utc>) -> Bridge {
        Bridge {
            lease: LeaseWriter::with_names(
                &old.run,
                pid,
                started_at,
                PROTOCOL.contract,
                HOST,
                crate::VERSION,
            ),
            old,
            lock: None,
            powershell_tray: powershell_tray_running,
            moved: true,
        }
    }

    /// The bridge, already holding the old host lock the move held (so no
    /// old copy can take it in between).
    pub fn with_lock(mut self, lock: Option<HostLock>) -> Bridge {
        self.lock = lock;
        self
    }

    /// The bridge with its own PowerShell tray check (tests).
    pub fn with_powershell_check(mut self, check: fn() -> bool) -> Bridge {
        self.powershell_tray = check;
        self
    }

    /// Takes the old host lock if it is free. Only while it is held does the
    /// bridge read the old folder and host its apps: an old copy that holds
    /// it hosts them itself, and so does the PowerShell tray while it runs
    /// (the lock is then let go). Returns whether it is held. Never creates
    /// the old folder.
    pub fn try_lock(&mut self) -> std::io::Result<bool> {
        if (self.powershell_tray)() {
            self.lock = None;
            return Ok(false);
        }
        if self.lock.is_some() {
            return Ok(true);
        }
        if !self.old.exists() {
            return Ok(false);
        }
        self.lock = HostLock::acquire(&self.old.run)?;
        Ok(self.lock.is_some())
    }

    pub fn active(&self) -> bool {
        self.lock.is_some()
    }

    /// Writes the old lease, listing only contract 2 apps (when due).
    pub fn tick(&mut self, now: DateTime<Utc>, hosting: &[String]) -> std::io::Result<bool> {
        if !self.active() {
            return Ok(false);
        }
        self.lease.tick(now, hosting)
    }

    pub fn lease_path(&self) -> &Path {
        self.lease.path()
    }

    /// What the log says while an old copy holds the old lock.
    pub fn held_message(&self) -> String {
        if (self.powershell_tray)() {
            return format!(
                "The PowerShell N8 Tray runs ({POWERSHELL_TRAY_MUTEX}); its apps in {} are not hosted here until it exits",
                self.old.modules.display()
            );
        }
        format!(
            "An earlier N8 Tray holds {}; its contract 2 apps are not hosted here until it exits",
            self.old.run.join("host.lock").display()
        )
    }
}

/// The variables an app on contract 2 gets when Traybay's folders are not
/// the user's own (tests): contract 2's names for the old folders.
pub fn spawn_env(old: &OldFolders) -> Vec<(String, String)> {
    vec![
        ("N8TRAY_RUN_DIR".into(), old.run.display().to_string()),
        (
            "N8TRAY_MODULES_DIR".into(),
            old.modules.display().to_string(),
        ),
    ]
}

/// The Job Object a contract 2 host made for an app that kept running
/// across the update, by its old name.
pub fn open_container(app_id: &str) -> Option<Container> {
    Container::open_in(JOB_PREFIX, app_id)
}

#[cfg(test)]
mod tests;
