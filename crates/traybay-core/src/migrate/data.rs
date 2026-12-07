//! The data folder migration (docs/NATIVE-SWITCH.md, "The data folder, on
//! Windows"): Traybay's own files move from `%LOCALAPPDATA%\N8Tray` to
//! `%LOCALAPPDATA%\Traybay` once, journaled in `Traybay\migration.json`, so
//! that a crash at any point is finished by the next start.
//!
//! 1. **Check.** Another host holding `N8Tray\run\host.lock` (an old copy
//!    still running) means no migration this time ([`Outcome::Waiting`]);
//!    the caller has asked it to exit first, and the next start tries again.
//!    The lock is then held to the end, and handed to the contract 2 bridge.
//! 2. **Journal.** `{ "from": "<old folder>", "step": "copy", "started": ... }`.
//! 3. **Copy** Traybay's own files (`settings.json`, `status.json`,
//!    `history`, `logs`) into the new folder and flush them; the originals
//!    stay untouched until R2. Settings keep every key; the host's own
//!    history rows and log files take Traybay's name.
//! 4. **Move** the host-installed apps (`apps`, `tools`), if any. This step
//!    is the host's ([`Outcome::MovePending`], `crate::host`): it stops the
//!    apps running from them the way each manifest says (and only what it
//!    started, D12), writes them to the journal ([`record_running`]),
//!    renames each folder into the new folder off its own thread
//!    ([`move_folders`]; same volume, so a rename), and starts them again
//!    from there. Until the journal says done, the bridge resolves
//!    `%N8TRAY_APPS%` and `%N8TRAY_TOOLS%` per app: to the old folder while
//!    the app's folder is still there, else to Traybay's
//!    (`crate::legacy::in_old`), so an app whose folder was renamed before
//!    the step stopped (the other folder still in use, a crash) starts from
//!    its new place. Each rename is atomic, which makes the folders
//!    themselves that record; the journal holds only the step and the apps
//!    to start again. A process the host will not stop (one it does not
//!    recognize, D12) still running from the old folders after the wait
//!    leaves the step to the next start, with nothing stopped.
//!    With nothing to move the step is done here at once.
//! 5. **Done.** `"step": "done"` ([`finish_move`]); from here only the new
//!    folder is Traybay's. The apps the move stopped stay in the journal
//!    until a host has them ([`handed_over`]).
//!
//! Before "done" the old folder is the one in charge: a copy that stopped
//! halfway starts again from the originals and overwrites what it wrote; a
//! move that stopped halfway renames what is left, and the apps the journal
//! lists are started from wherever their folder now is. There is never a
//! moment where both folders are in charge.
//!
//! `modules` and `run` stay where they are: the apps still on contract 2
//! compute them themselves, and the contract 2 bridge reads them there.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::folders::Folders;
use crate::lease::HostLock;
use crate::legacy::OldFolders;
use crate::util::write_atomic;

/// The journal's file name in Traybay's folder.
pub const JOURNAL: &str = "migration.json";

/// How long a rename is tried again while something (an app's exe that was
/// just ended, a virus scanner reading it) still holds a file in the folder.
const RENAME_RETRY: Duration = Duration::from_secs(10);

/// Where the migration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Copy,
    Move,
    Done,
}

/// `migration.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    pub from: PathBuf,
    pub step: Step,
    pub started: DateTime<Utc>,
    /// The apps that ran from the old `apps` or `tools` when step 4 began,
    /// to be started again from the new place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub running: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<DateTime<Utc>>,
}

/// How a start's migration ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// There is no old folder: nothing to migrate.
    Nothing,
    /// An earlier start finished it.
    AlreadyDone,
    /// Finished now. `restart`: the apps to start again from the new place.
    Migrated { restart: Vec<String> },
    /// Copied; the host moves the apps' folders (step 4).
    MovePending,
    /// An old host holds the old lock: Traybay starts without migrating and
    /// tries again at the next start.
    Waiting,
    /// A test stopped it after a step, as a crash would.
    Interrupted(Step),
    /// It failed; the journal says where, and the next start goes on.
    Failed(String),
}

/// The journal in `folders`, if any.
pub fn journal(folders: &Folders) -> Option<Journal> {
    let text = std::fs::read_to_string(folders.base().join(JOURNAL)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Whether the move from `old` is finished: until then the old folders are
/// in charge (the bridge resolves the old placeholders to them).
pub fn is_done(folders: &Folders) -> bool {
    journal(folders).is_some_and(|j| j.step == Step::Done)
}

/// The host has the apps the move stopped (`Migrated`'s `restart`): the
/// journal forgets them, so later starts do not start them again. Until this
/// is written, every start hands them over again.
pub fn handed_over(folders: &Folders) -> io::Result<()> {
    match journal(folders) {
        Some(mut j) if j.step == Step::Done && !j.running.is_empty() => {
            j.running.clear();
            write_journal(folders, &j)
        }
        _ => Ok(()),
    }
}

/// Step 4, before the host stops anything: the apps that run from the old
/// folders, so a crash before they are started again does not lose them.
/// A list written by an earlier try stays, and the apps running now join it:
/// an app started by hand after that try is started again too.
pub fn record_running(folders: &Folders, running: &[String]) -> io::Result<Vec<String>> {
    let Some(mut j) = journal(folders).filter(|j| j.step == Step::Move) else {
        return Ok(running.to_vec());
    };
    let before = j.running.len();
    for id in running {
        if !j.running.contains(id) {
            j.running.push(id.clone());
        }
    }
    if j.running.len() != before {
        write_journal(folders, &j)?;
    }
    Ok(j.running)
}

/// Step 4's renames: `apps` and `tools` into the new folder, each tried
/// again for a while when Windows says a file in it is still in use. Slow at
/// worst: the host runs it off its own thread.
pub fn move_folders(old: &OldFolders, folders: &Folders) -> io::Result<()> {
    for (name, target) in [("apps", &folders.apps), ("tools", &folders.tools)] {
        move_folder(&old.base.join(name), target)?;
    }
    Ok(())
}

/// Step 5: the journal says done. Returns the apps to start again.
pub fn finish_move(folders: &Folders) -> io::Result<Vec<String>> {
    let Some(mut j) = journal(folders) else {
        return Ok(Vec::new());
    };
    if j.step != Step::Done {
        j.step = Step::Done;
        j.finished = Some(Utc::now());
        write_journal(folders, &j)?;
        info!(
            "Traybay's files are in {}; the old folder {} stays until the next release",
            folders.base().display(),
            j.from.display()
        );
    }
    Ok(j.running)
}

fn write_journal(folders: &Folders, journal: &Journal) -> io::Result<()> {
    let mut text = serde_json::to_string_pretty(journal).map_err(io::Error::other)?;
    text.push('\n');
    write_atomic(&folders.base().join(JOURNAL), text.as_bytes())
}

/// Runs the migration from `old` into `folders`, or goes on with one that
/// stopped. `after` is called after each step is written to the journal;
/// returning false stops there, as a crash would (tests).
pub fn run(old: &OldFolders, folders: &Folders, after: &mut dyn FnMut(Step) -> bool) -> Outcome {
    run_holding(old, folders, after).0
}

/// [`run`], and the old host lock when it was taken: the move holds it to
/// the end and hands it to the bridge, so no old copy takes it in between.
pub fn run_holding(
    old: &OldFolders,
    folders: &Folders,
    after: &mut dyn FnMut(Step) -> bool,
) -> (Outcome, Option<HostLock>) {
    let mut lock = None;
    match run_inner(old, folders, after, &mut lock) {
        Ok(outcome) => (outcome, lock),
        Err(e) => {
            warn!(
                "The move from {} stopped: {e}; it goes on at the next start",
                old.base.display()
            );
            (Outcome::Failed(e.to_string()), lock)
        }
    }
}

fn run_inner(
    old: &OldFolders,
    folders: &Folders,
    after: &mut dyn FnMut(Step) -> bool,
    lock: &mut Option<HostLock>,
) -> io::Result<Outcome> {
    let mut journal = match journal(folders) {
        Some(j) if j.step == Step::Done && j.running.is_empty() => return Ok(Outcome::AlreadyDone),
        // Done, but the apps it stopped were never handed to a host (the
        // process ended in between): they are started now. The old lock is
        // taken here as on every other path, so no old copy takes it before
        // the bridge does; one already holding it changes nothing, since
        // these apps are in Traybay's folders now.
        Some(j) if j.step == Step::Done => {
            if j.from.is_dir() {
                match HostLock::acquire(&OldFolders::under(&j.from).run) {
                    Ok(held) => *lock = held,
                    Err(e) => warn!("The old host lock could not be taken: {e}"),
                }
            }
            info!(
                "The move is done; starting the apps it stopped again: {}",
                j.running.join(", ")
            );
            return Ok(Outcome::Migrated { restart: j.running });
        }
        Some(j) => j,
        None if !old.exists() => return Ok(Outcome::Nothing),
        None => Journal {
            from: old.base.clone(),
            step: Step::Copy,
            started: Utc::now(),
            running: Vec::new(),
            finished: None,
        },
    };
    if !journal.from.is_dir() {
        // The old folder went away before the move finished: there is
        // nothing left to copy, so the new folder is in charge.
        warn!(
            "{} is gone; the move from it ends here",
            journal.from.display()
        );
        journal.step = Step::Done;
        journal.finished = Some(Utc::now());
        write_journal(folders, &journal)?;
        return Ok(Outcome::Migrated {
            restart: std::mem::take(&mut journal.running),
        });
    }
    let old = OldFolders::under(&journal.from);

    // 1. Check: held for the whole migration, so no old copy starts in it.
    let Some(held) = HostLock::acquire(&old.run)? else {
        info!(
            "An earlier N8 Tray still runs ({} is held); Traybay starts without moving its files and tries again at the next start",
            old.run.join("host.lock").display()
        );
        return Ok(Outcome::Waiting);
    };
    *lock = Some(held);

    // 2. Journal.
    if journal.step == Step::Copy {
        info!(
            "Moving Traybay's files from {} to {}",
            old.base.display(),
            folders.base().display()
        );
        write_journal(folders, &journal)?;

        // 3. Copy.
        copy_own_files(&old, folders)?;
        journal.step = Step::Move;
        write_journal(folders, &journal)?;
        if !after(Step::Copy) {
            return Ok(Outcome::Interrupted(Step::Copy));
        }
    }

    // 4. Move the host-installed apps: the host's, when there are any.
    if ["apps", "tools"]
        .iter()
        .any(|name| old.base.join(name).is_dir())
    {
        return Ok(Outcome::MovePending);
    }
    let restart = finish_move(folders)?;
    if !after(Step::Move) {
        return Ok(Outcome::Interrupted(Step::Move));
    }

    // 5. Done.
    if !after(Step::Done) {
        return Ok(Outcome::Interrupted(Step::Done));
    }
    Ok(Outcome::Migrated { restart })
}

/// Step 3: copies `settings.json`, `status.json`, `history` and `logs`,
/// overwriting what an earlier try wrote, then flushes each file.
fn copy_own_files(old: &OldFolders, folders: &Folders) -> io::Result<()> {
    for (from, to) in [
        (
            old.base.join("settings.json"),
            folders.settings_file.clone(),
        ),
        (old.base.join("status.json"), folders.status_file.clone()),
    ] {
        if from.is_file() {
            copy_file(&from, &to, |bytes| bytes)?;
        }
    }
    copy_dir(
        &old.base.join("history"),
        &folders.history,
        |name| Some(name.to_string()),
        rename_host_rows,
    )?;
    copy_logs(&old.base.join("logs"), &folders.logs)
}

/// The day logs `n8tray.<day>.log` become `traybay.<day>.log`, so the log's
/// own clean-up keeps the last 7 days of both. Each old day goes under a
/// line that says where it came from: at the end of today's file when this
/// start already writes it, else as a file of its own. A copy that runs
/// again finds the line and leaves the day as it is.
fn copy_logs(from: &Path, to: &Path) -> io::Result<()> {
    use std::io::Write;
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let target = to.join(match name.strip_prefix("n8tray") {
            Some(rest) => format!("traybay{rest}"),
            None => name.clone(),
        });
        let marker = format!("--- N8 Tray's log, moved from {name} ---\n");
        let mut text = marker.clone().into_bytes();
        text.extend_from_slice(&std::fs::read(entry.path())?);
        if !target.exists() {
            write_atomic(&target, &text)?;
            continue;
        }
        let now = std::fs::read(&target)?;
        if now.windows(marker.len()).any(|w| w == marker.as_bytes()) {
            continue;
        }
        // One write: the running log appends to this file too, and a line of
        // its own must not land between the marker and the old lines.
        let mut file = std::fs::OpenOptions::new().append(true).open(&target)?;
        file.write_all(&text)?;
        file.sync_all()?;
    }
    Ok(())
}

/// The host's own history rows (`<minute>,n8tray,...`) take its new id.
fn rename_host_rows(bytes: Vec<u8>) -> Vec<u8> {
    let Ok(text) = String::from_utf8(bytes.clone()) else {
        return bytes;
    };
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut fields = line.splitn(3, ',');
        match (fields.next(), fields.next(), fields.next()) {
            (Some(minute), Some("n8tray"), Some(rest)) => {
                out.push_str(minute);
                out.push_str(",traybay,");
                out.push_str(rest);
            }
            _ => out.push_str(line),
        }
    }
    out.into_bytes()
}

fn copy_file(from: &Path, to: &Path, transform: impl Fn(Vec<u8>) -> Vec<u8>) -> io::Result<()> {
    let bytes = std::fs::read(from)?;
    write_atomic(to, &transform(bytes))
}

/// Copies the files directly in `from` (the host keeps no subfolders in
/// `history`), named by `name`.
fn copy_dir(
    from: &Path,
    to: &Path,
    name: impl Fn(&str) -> Option<String>,
    transform: impl Fn(Vec<u8>) -> Vec<u8> + Copy,
) -> io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let Some(target) = name(&file_name) else {
            continue;
        };
        copy_file(&entry.path(), &to.join(target), transform)?;
    }
    Ok(())
}

/// `std::fs::rename`, tried again for [`RENAME_RETRY`] when Windows refuses
/// it for a file in use (access denied, sharing violation).
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let end = Instant::now() + RENAME_RETRY;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if in_use(&e) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Access denied (5) or a sharing violation (32): what Windows says while a
/// file in the folder is still open or mapped.
fn in_use(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

/// Renames `from` to `to` (same volume). A `to` that exists gets each entry
/// of `from` that it does not have yet; what is left of `from` then goes.
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if !to.exists() {
        rename(from, to)?;
        info!("Moved {} to {}", from.display(), to.display());
        return Ok(());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if target.exists() {
            warn!(
                "{} is already in {}; the old copy stays in {}",
                entry.file_name().to_string_lossy(),
                to.display(),
                from.display()
            );
            continue;
        }
        rename(&entry.path(), &target)?;
    }
    if std::fs::read_dir(from)?.next().is_none() {
        std::fs::remove_dir(from)?;
    }
    info!(
        "Moved the contents of {} to {}",
        from.display(),
        to.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    struct Homes {
        _dir: tempfile::TempDir,
        old: OldFolders,
        folders: Folders,
    }

    fn homes() -> Homes {
        let dir = tempfile::tempdir().unwrap();
        let old = OldFolders::under(&dir.path().join("N8Tray"));
        let folders = Folders::under(&dir.path().join("Traybay"));
        std::fs::create_dir_all(old.base.join("history")).unwrap();
        std::fs::create_dir_all(old.base.join("logs")).unwrap();
        std::fs::create_dir_all(&old.modules).unwrap();
        std::fs::create_dir_all(&old.run).unwrap();
        std::fs::write(
            old.base.join("settings.json"),
            r#"{ "schemaVersion": 1, "notifications": true, "laterKey": { "kept": 1 } }"#,
        )
        .unwrap();
        std::fs::write(old.base.join("status.json"), "{}").unwrap();
        std::fs::write(
            old.base.join("history/2026-12-01.csv"),
            "minute,app,memoryMb,privateMb,cpuPercent,gpuMemMb,processes\n\
             2026-12-01T10:00:00Z,n8tray,5.0,3.0,0.10,0.0,1\n\
             2026-12-01T10:00:00Z,voicedock,90.0,80.0,1.00,0.0,2\n",
        )
        .unwrap();
        std::fs::write(old.base.join("logs/n8tray.2026-12-01.log"), "line\n").unwrap();
        std::fs::write(old.modules.join("voicedock.json"), "{}").unwrap();
        Homes {
            _dir: dir,
            old,
            folders,
        }
    }

    /// An app the old host installed, in the old `apps`.
    fn with_installed_app(h: &Homes) {
        std::fs::create_dir_all(h.old.base.join("apps/fake/1.0.0")).unwrap();
        std::fs::write(h.old.base.join("apps/fake/1.0.0/fake.exe"), "exe").unwrap();
    }

    /// What the host does in step 4 when nothing runs from the folders.
    fn host_moves(h: &Homes) -> Vec<String> {
        record_running(&h.folders, &[]).unwrap();
        move_folders(&h.old, &h.folders).unwrap();
        finish_move(&h.folders).unwrap()
    }

    fn check_copied(h: &Homes) {
        let settings: Value =
            serde_json::from_str(&std::fs::read_to_string(&h.folders.settings_file).unwrap())
                .unwrap();
        assert_eq!(settings["notifications"], true);
        assert_eq!(settings["laterKey"]["kept"], 1, "every key is kept");
        let history = std::fs::read_to_string(h.folders.history.join("2026-12-01.csv")).unwrap();
        assert!(history.contains(",traybay,5.0"), "{history}");
        assert!(history.contains(",voicedock,90.0"), "{history}");
        assert!(!history.contains("n8tray"), "{history}");
        assert!(h.folders.logs.join("traybay.2026-12-01.log").is_file());
        // The originals stay; modules and run are the contract 2 apps'.
        assert!(h.old.base.join("settings.json").is_file());
        assert!(h.old.base.join("history/2026-12-01.csv").is_file());
        assert!(h.old.modules.join("voicedock.json").is_file());
        assert!(!h.folders.modules.join("voicedock.json").exists());
    }

    fn check_done(h: &Homes) {
        check_copied(h);
        assert_eq!(journal(&h.folders).unwrap().step, Step::Done);
        assert!(is_done(&h.folders));
    }

    #[test]
    fn moves_once_and_keeps_the_originals() {
        let h = homes();
        let outcome = run(&h.old, &h.folders, &mut |_| true);
        assert_eq!(outcome, Outcome::Migrated { restart: vec![] });
        check_done(&h);
        // A later start finds it done and copies nothing again.
        std::fs::write(h.old.base.join("settings.json"), "{}").unwrap();
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::AlreadyDone);
        assert!(
            std::fs::read_to_string(&h.folders.settings_file)
                .unwrap()
                .contains("laterKey")
        );
    }

    /// Host-installed apps leave step 4 to the host; the old folders stay in
    /// charge until it is done.
    #[test]
    fn installed_apps_are_the_host_s_to_move() {
        let h = homes();
        with_installed_app(&h);
        let (outcome, lock) = run_holding(&h.old, &h.folders, &mut |_| true);
        assert_eq!(outcome, Outcome::MovePending);
        assert!(lock.is_some(), "the old lock is handed on, not dropped");
        assert!(
            HostLock::acquire(&h.old.run).unwrap().is_none(),
            "no old copy can take it in between"
        );
        drop(lock);
        check_copied(&h);
        assert!(!is_done(&h.folders));
        assert_eq!(
            record_running(&h.folders, &["fake".into()]).unwrap(),
            ["fake"]
        );
        // An earlier list stays (a crash, then a start that found it stopped).
        assert_eq!(record_running(&h.folders, &[]).unwrap(), ["fake"]);
        // An app started since that try joins the list, once.
        assert_eq!(
            record_running(&h.folders, &["fake".into(), "later".into()]).unwrap(),
            ["fake", "later"]
        );
        move_folders(&h.old, &h.folders).unwrap();
        assert_eq!(finish_move(&h.folders).unwrap(), ["fake", "later"]);
        check_done(&h);
        assert!(h.folders.apps.join("fake/1.0.0/fake.exe").is_file());
        assert!(!h.old.base.join("apps").exists());
        // Until the host has them, every start hands them over again.
        let restart = Outcome::Migrated {
            restart: vec!["fake".into(), "later".into()],
        };
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), restart);
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), restart);
        handed_over(&h.folders).unwrap();
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::AlreadyDone);
    }

    /// A crash after each step, then a clean start: the same result.
    #[test]
    fn a_crash_after_any_step_is_finished_by_the_next_start() {
        for crash in [Step::Copy, Step::Move, Step::Done] {
            let h = homes();
            let outcome = run(&h.old, &h.folders, &mut |step| step != crash);
            assert_eq!(outcome, Outcome::Interrupted(crash), "{crash:?}");
            let again = run(&h.old, &h.folders, &mut |_| true);
            if crash == Step::Copy {
                assert_eq!(again, Outcome::Migrated { restart: vec![] }, "{crash:?}");
            } else {
                // The journal said done before the crash.
                assert_eq!(again, Outcome::AlreadyDone, "{crash:?}");
            }
            check_done(&h);
        }
    }

    /// A crash after the copy with apps to move: the next start leaves the
    /// move to its host again.
    #[test]
    fn a_crash_after_the_copy_leaves_the_move_to_the_next_host() {
        let h = homes();
        with_installed_app(&h);
        assert_eq!(
            run(&h.old, &h.folders, &mut |step| step != Step::Copy),
            Outcome::Interrupted(Step::Copy)
        );
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        assert!(host_moves(&h).is_empty());
        check_done(&h);
    }

    /// A crash halfway through the copy: the journal says copy, the next
    /// start copies again from the originals over what was written.
    #[test]
    fn a_half_written_copy_is_written_again() {
        let h = homes();
        write_journal(
            &h.folders,
            &Journal {
                from: h.old.base.clone(),
                step: Step::Copy,
                started: Utc::now(),
                running: vec![],
                finished: None,
            },
        )
        .unwrap();
        std::fs::create_dir_all(&h.folders.history).unwrap();
        std::fs::write(&h.folders.settings_file, "{ half").unwrap();
        assert_eq!(
            run(&h.old, &h.folders, &mut |_| true),
            Outcome::Migrated { restart: vec![] }
        );
        check_done(&h);
    }

    /// A crash inside step 4, with one folder renamed and the other not.
    #[test]
    fn a_half_done_move_renames_what_is_left() {
        let h = homes();
        with_installed_app(&h);
        std::fs::create_dir_all(h.old.base.join("tools/kit")).unwrap();
        std::fs::write(h.old.base.join("tools/kit/k.exe"), "k").unwrap();
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        record_running(&h.folders, &["fake".into()]).unwrap();
        move_folder(&h.old.base.join("apps"), &h.folders.apps).unwrap();
        // The process ended here. Until the next start finishes, each app
        // resolves to wherever its folder is now.
        assert_eq!(in_old(&h, "%TRAYBAY_APPS%/fake/1.0.0"), None);
        assert_eq!(
            in_old(&h, "%TRAYBAY_TOOLS%/kit"),
            Some(h.old.base.join("tools").join("kit"))
        );
        // The next start's host goes on.
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        assert_eq!(host_moves(&h), ["fake"]);
        check_done(&h);
        assert!(h.folders.tools.join("kit/k.exe").is_file());
        assert!(h.folders.apps.join("fake/1.0.0/fake.exe").is_file());
    }

    /// `crate::legacy::in_old` as a path.
    fn in_old(h: &Homes, install_dir: &str) -> Option<PathBuf> {
        crate::legacy::in_old(&h.old, install_dir).map(PathBuf::from)
    }

    /// `apps` renamed, `tools` refused (here: something in Traybay's place
    /// that is not a folder; on Windows, a program still running from it):
    /// the journal stays at move, and until the next try succeeds the apps
    /// from `apps` resolve to Traybay's folder, where they now are, and the
    /// tools to the old one. Nothing is stranded however often it fails.
    #[test]
    fn apps_moved_and_tools_refused_resolve_per_folder() {
        let h = homes();
        with_installed_app(&h);
        std::fs::create_dir_all(h.old.base.join("tools/kit")).unwrap();
        std::fs::write(h.old.base.join("tools/kit/k.exe"), "k").unwrap();
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        record_running(&h.folders, &["fake".into()]).unwrap();
        std::fs::write(&h.folders.tools, "in the way").unwrap();
        for _ in 0..2 {
            assert!(move_folders(&h.old, &h.folders).is_err());
            assert_eq!(journal(&h.folders).unwrap().step, Step::Move);
            assert!(h.folders.apps.join("fake/1.0.0/fake.exe").is_file());
            assert!(!h.old.base.join("apps").exists());
            assert_eq!(in_old(&h, "%TRAYBAY_APPS%/fake/1.0.0"), None);
            assert_eq!(
                in_old(&h, "%TRAYBAY_TOOLS%/kit"),
                Some(h.old.base.join("tools").join("kit"))
            );
            // A start in between leaves the step to its host again.
            assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        }
        std::fs::remove_file(&h.folders.tools).unwrap();
        assert_eq!(host_moves(&h), ["fake"]);
        check_done(&h);
        assert!(h.folders.tools.join("kit/k.exe").is_file());
        assert!(!h.old.base.join("tools").exists());
    }

    /// An entry already in Traybay's `apps` (an earlier try, or an app of
    /// the same name): the other entries move one at a time, the one already
    /// there stays in the old folder and is the old one's until the move is
    /// done; then Traybay's copy is the app's.
    #[test]
    fn an_entry_already_in_the_target_stays_old_until_done() {
        let h = homes();
        with_installed_app(&h);
        std::fs::create_dir_all(h.old.base.join("apps/other")).unwrap();
        std::fs::create_dir_all(h.folders.apps.join("fake/1.0.0")).unwrap();
        std::fs::write(h.folders.apps.join("fake/1.0.0/fake.exe"), "new").unwrap();
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        // Before the move: both in the old folder.
        assert!(in_old(&h, "%TRAYBAY_APPS%/other").is_some());
        move_folders(&h.old, &h.folders).unwrap();
        assert!(h.folders.apps.join("other").is_dir());
        assert_eq!(in_old(&h, "%TRAYBAY_APPS%/other"), None);
        assert_eq!(
            in_old(&h, "%TRAYBAY_APPS%/fake/1.0.0"),
            Some(h.old.base.join("apps").join("fake").join("1.0.0"))
        );
        assert!(finish_move(&h.folders).unwrap().is_empty());
        check_done(&h);
        // Done: the bridge no longer reads the old folders (`moved`).
        assert!(is_done(&h.folders));
        assert_eq!(
            std::fs::read_to_string(h.folders.apps.join("fake/1.0.0/fake.exe")).unwrap(),
            "new"
        );
    }

    /// The journal is done but still lists apps to start: that start takes
    /// the old lock too, so no old copy can take it before the bridge.
    #[test]
    fn a_done_journal_with_apps_to_start_holds_the_old_lock() {
        let h = homes();
        with_installed_app(&h);
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        record_running(&h.folders, &["fake".into()]).unwrap();
        move_folders(&h.old, &h.folders).unwrap();
        finish_move(&h.folders).unwrap();
        let (outcome, lock) = run_holding(&h.old, &h.folders, &mut |_| true);
        assert_eq!(
            outcome,
            Outcome::Migrated {
                restart: vec!["fake".into()]
            }
        );
        assert!(lock.is_some());
        assert!(HostLock::acquire(&h.old.run).unwrap().is_none());
        drop(lock);
        // An old copy holding it does not keep the apps from starting.
        let held = HostLock::acquire(&h.old.run).unwrap().unwrap();
        let (outcome, lock) = run_holding(&h.old, &h.folders, &mut |_| true);
        assert!(matches!(outcome, Outcome::Migrated { .. }));
        assert!(lock.is_none());
        drop(held);
    }

    /// A file in the folder still open for a moment (an app's exe right after
    /// it was ended, a scanner reading it): Windows refuses the rename, and
    /// the move tries again instead of failing (the Bridge job's test home
    /// run failed here with "Access is denied").
    #[cfg(windows)]
    #[test]
    fn a_folder_still_in_use_for_a_moment_is_moved_once_free() {
        let h = homes();
        with_installed_app(&h);
        let held = std::fs::File::open(h.old.base.join("apps/fake/1.0.0/fake.exe")).unwrap();
        std::fs::create_dir_all(h.folders.base()).unwrap();
        let blocked = std::fs::rename(h.old.base.join("apps"), h.folders.base().join("probe"));
        assert!(
            blocked.as_ref().is_err_and(in_use),
            "the open file must block the rename, or this test proves nothing"
        );
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            drop(held);
        });
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::MovePending);
        assert!(host_moves(&h).is_empty());
        release.join().unwrap();
        check_done(&h);
    }

    #[test]
    fn an_old_host_still_running_means_no_move_this_time() {
        let h = homes();
        let held = HostLock::acquire(&h.old.run).unwrap().unwrap();
        // The lock is per open file; another handle in this process sees it
        // held on Windows and on Unix (flock).
        assert_eq!(run(&h.old, &h.folders, &mut |_| true), Outcome::Waiting);
        assert!(journal(&h.folders).is_none());
        drop(held);
        assert_eq!(
            run(&h.old, &h.folders, &mut |_| true),
            Outcome::Migrated { restart: vec![] }
        );
    }

    /// Today's log is already open in the new folder: the old day is added
    /// at its end once, however often the copy runs; a day this start does
    /// not write becomes a file of its own, also once.
    #[test]
    fn old_days_are_carried_over_once() {
        let h = homes();
        std::fs::write(h.old.base.join("logs/n8tray.2026-11-30.log"), "older\n").unwrap();
        std::fs::create_dir_all(&h.folders.logs).unwrap();
        let today = h.folders.logs.join("traybay.2026-12-01.log");
        std::fs::write(&today, "new\n").unwrap();
        copy_logs(&h.old.base.join("logs"), &h.folders.logs).unwrap();
        // This start goes on writing, then a crash and the copy runs again.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&today)
            .and_then(|mut f| std::io::Write::write_all(&mut f, b"later\n"))
            .unwrap();
        copy_logs(&h.old.base.join("logs"), &h.folders.logs).unwrap();
        assert_eq!(
            std::fs::read_to_string(&today).unwrap(),
            "new\n--- N8 Tray's log, moved from n8tray.2026-12-01.log ---\nline\nlater\n"
        );
        let older = h.folders.logs.join("traybay.2026-11-30.log");
        std::fs::OpenOptions::new()
            .append(true)
            .open(&older)
            .and_then(|mut f| std::io::Write::write_all(&mut f, b"x\n"))
            .unwrap();
        copy_logs(&h.old.base.join("logs"), &h.folders.logs).unwrap();
        assert_eq!(
            std::fs::read_to_string(&older).unwrap(),
            "--- N8 Tray's log, moved from n8tray.2026-11-30.log ---\nolder\nx\n"
        );
    }

    /// The owner's PC (0.7.0-rc.1 to 0.8.0-rc.1): the log opens the day's
    /// file before the move copies the earlier days, so that file is the
    /// oldest by creation time. Two days later the log's clean-up removed it
    /// with tracing-appender's `max_log_files`, and with it Traybay's first
    /// start, the move's own lines and N8 Tray's last day. The day log keeps
    /// the last 7 days by the date in the name.
    #[test]
    fn the_day_of_the_move_keeps_its_log_for_the_week() {
        use crate::logging::{DayLog, LOG_KEEP_DAYS, LOG_PREFIX};
        let h = homes();
        for day in ["11-30", "12-02", "12-03", "12-04", "12-05"] {
            std::fs::write(
                h.old.base.join(format!("logs/n8tray.2026-{day}.log")),
                format!("N8 Tray on {day}\n"),
            )
            .unwrap();
        }
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        // native/src/main.rs: the log starts, then the move runs.
        let mut log = DayLog::open_at(
            &h.folders.logs,
            LOG_PREFIX,
            LOG_KEEP_DAYS,
            at("2026-12-05T03:23:39Z"),
        )
        .unwrap();
        log.write_at(at("2026-12-05T03:23:39Z"), b"Traybay starts\n")
            .unwrap();
        assert_eq!(
            run(&h.old, &h.folders, &mut |_| true),
            Outcome::Migrated { restart: vec![] }
        );
        // The process runs on for days.
        for day in ["2026-12-06", "2026-12-07", "2026-12-08"] {
            log.write_at(at(&format!("{day}T01:00:00Z")), b"later\n")
                .unwrap();
        }
        let moved = std::fs::read_to_string(h.folders.logs.join("traybay.2026-12-05.log"))
            .expect("the day of the move is kept");
        assert!(moved.starts_with("Traybay starts\n"), "{moved}");
        assert!(
            moved.contains(
                "--- N8 Tray's log, moved from n8tray.2026-12-05.log ---\nN8 Tray on 12-05\n"
            ),
            "{moved}"
        );
        // The last 7 days by name: 12-02 to 12-08.
        assert!(!h.folders.logs.join("traybay.2026-11-30.log").exists());
        assert!(!h.folders.logs.join("traybay.2026-12-01.log").exists());
        for day in 2..=8 {
            assert!(
                h.folders
                    .logs
                    .join(format!("traybay.2026-12-0{day}.log"))
                    .is_file(),
                "12-0{day}"
            );
        }
    }

    #[test]
    fn no_old_folder_is_nothing_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let old = OldFolders::under(&dir.path().join("N8Tray"));
        let folders = Folders::under(&dir.path().join("Traybay"));
        assert_eq!(run(&old, &folders, &mut |_| true), Outcome::Nothing);
        assert!(journal(&folders).is_none());
        assert!(!old.base.exists(), "the old folder is never created");
    }
}
