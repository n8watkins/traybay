//! The end of N8 Tray's data folder, `%LOCALAPPDATA%\N8Tray`
//! (docs/NATIVE-SWITCH.md, "What R2 does"; removed in R3).
//!
//! Once the move is done ([`super::data`]: the journal says done, from this
//! folder), every start looks at what the old folder holds:
//!
//! - only N8 Tray's own files: it goes to the Recycle Bin, whole, and the
//!   log names each entry it held;
//! - anything else: it stays, the log names what is unknown, and Details
//!   shows one line naming it, so the user can move it out; the next start
//!   looks again.
//!
//! N8 Tray's own files ([`unknown_entries`] reads them):
//!
//! - what the move copied: `settings.json`, `status.json`, and the files in
//!   `history` and `logs`;
//! - what N8 Tray's native shell kept for itself: `start-count`;
//! - contract 2's folders, emptied by the apps' Traybay releases: `modules`
//!   with no file in it, and in `run` only the old lease and lock
//!   (`host.json`, `host.lock`) and the apps' `<id>.token` and
//!   `<id>.status.json`;
//! - the PowerShell N8 Tray's leftovers: `build` (N8 Hotkeys' old build
//!   output), `cache`, and `settings.pre-import-*.json`.
//!
//! A manifest still in `modules` is an app not yet on Traybay's contract;
//! Details names the app. `apps` and `tools` are moved by the move; one
//! still there holds an entry the move could not take, and is named too.
//!
//! The Recycle Bin, not a delete: the folder held the user's settings and
//! history, and the user may want something of it back. Before that, the
//! folder is renamed aside and back, which Windows refuses while a file in
//! it is open, so a folder in use is left whole for the next start rather
//! than half recycled.

use std::io;
use std::path::{MAIN_SEPARATOR, Path};

use tracing::{info, warn};

use super::OldFolders;
use crate::discovery::{Problem, ProblemKind};
use crate::folders::Folders;
use crate::lease::HostLock;

/// How many unknown entries Details names before "and N more".
const NAMED: usize = 4;

/// Removes the old folder when the move from it is done and it holds only
/// N8 Tray's own files; otherwise keeps it. Returns the line for Details
/// when it is kept for something unknown in it.
pub fn remove(
    old: &OldFolders,
    folders: &Folders,
    recycle: &dyn Fn(&Path) -> io::Result<()>,
) -> Option<Problem> {
    if !old.exists() {
        return None;
    }
    let journal = super::data::journal(folders);
    if !journal
        .as_ref()
        .is_some_and(|j| j.step == super::data::Step::Done && j.from == old.base)
    {
        info!(
            "The old folder {} stays: the move from it is not done",
            old.base.display()
        );
        return None;
    }
    let unknown = match unknown_entries(old) {
        Ok(unknown) => unknown,
        Err(e) => {
            warn!(
                "The old folder {} could not be read ({e}); it stays until a later start",
                old.base.display()
            );
            return None;
        }
    };
    if !unknown.is_empty() {
        info!(
            "The old folder {} stays: it holds what is not N8 Tray's own ({})",
            old.base.display(),
            unknown.join(", ")
        );
        return Some(kept(old, &unknown));
    }
    // An earlier copy that holds the old lock is still running.
    if old.run.is_dir() {
        match HostLock::acquire(&old.run) {
            Ok(Some(lock)) => drop(lock),
            Ok(None) => {
                info!(
                    "The old folder {} stays: an earlier N8 Tray holds its lock",
                    old.base.display()
                );
                return None;
            }
            Err(e) => {
                warn!(
                    "The old folder {} stays: its lock could not be checked ({e})",
                    old.base.display()
                );
                return None;
            }
        }
    }
    let target = match free_to_remove(&old.base) {
        Ok(target) => target,
        Err(e) => {
            info!(
                "The old folder {} is still in use ({e}); Traybay tries again at the next start",
                old.base.display()
            );
            return None;
        }
    };
    let held = describe(&target);
    match recycle(&target) {
        Ok(()) => info!(
            "Moved the old folder {} to the Recycle Bin; it held {}",
            old.base.display(),
            held.join(", ")
        ),
        Err(e) => warn!(
            "The old folder {} could not be moved to the Recycle Bin ({e}); Traybay tries again at the next start",
            target.display()
        ),
    }
    None
}

/// The entries of the old folder that are not N8 Tray's own, as paths
/// relative to it (see the module's list).
pub fn unknown_entries(old: &OldFolders) -> io::Result<Vec<String>> {
    let mut unknown = Vec::new();
    for entry in sorted(&old.base)? {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        let kind = entry.file_type()?;
        if kind.is_file() {
            let own = matches!(
                lower.as_str(),
                "settings.json" | "status.json" | "start-count"
            ) || (lower.starts_with("settings.pre-import-") && lower.ends_with(".json"));
            if !own {
                unknown.push(name);
            }
            continue;
        }
        if !kind.is_dir() {
            unknown.push(name);
            continue;
        }
        match lower.as_str() {
            // The PowerShell tray's leftovers, whatever they hold.
            "build" | "cache" => {}
            // What the move copied: files only.
            "history" | "logs" => {
                for inner in sorted(&entry.path())? {
                    if !inner.file_type()?.is_file() {
                        unknown.push(inside(&name, &inner));
                    }
                }
            }
            // Every manifest is an app still on contract 2.
            "modules" => {
                for inner in sorted(&entry.path())? {
                    unknown.push(inside(&name, &inner));
                }
            }
            "run" => {
                for inner in sorted(&entry.path())? {
                    let file = inner.file_name().to_string_lossy().to_lowercase();
                    let own = inner.file_type()?.is_file()
                        && (matches!(file.as_str(), "host.json" | "host.lock")
                            || file.ends_with(".token")
                            || file.ends_with(".status.json"));
                    if !own {
                        unknown.push(inside(&name, &inner));
                    }
                }
            }
            _ => unknown.push(name),
        }
    }
    Ok(unknown)
}

fn sorted(dir: &Path) -> io::Result<Vec<std::fs::DirEntry>> {
    let mut entries = std::fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    Ok(entries)
}

fn inside(folder: &str, entry: &std::fs::DirEntry) -> String {
    format!(
        "{folder}{MAIN_SEPARATOR}{}",
        entry.file_name().to_string_lossy()
    )
}

/// The line in Details for a kept folder: what is left in it, and what to do.
fn kept(old: &OldFolders, unknown: &[String]) -> Problem {
    let mut named: Vec<String> = unknown
        .iter()
        .take(NAMED)
        .map(|entry| {
            let manifest = entry
                .strip_prefix(&format!("modules{MAIN_SEPARATOR}"))
                .and_then(|file| file.strip_suffix(".json"));
            match manifest {
                Some(id) => format!("{entry} (the app {id}, not yet updated for Traybay)"),
                None => entry.clone(),
            }
        })
        .collect();
    if unknown.len() > NAMED {
        named.push(format!("{} more", unknown.len() - NAMED));
    }
    Problem {
        file: old.base.clone(),
        id: None,
        kind: ProblemKind::Migration,
        message: format!(
            "Your old N8 Tray folder was kept because it still holds {}. Move or delete that, and Traybay removes the folder at its next start",
            named.join(", ")
        ),
    }
}

/// Renames the folder aside and back, which Windows refuses while a file in
/// it is open. Returns where the folder now is: its own place, or the aside
/// name when the rename back failed.
fn free_to_remove(folder: &Path) -> io::Result<std::path::PathBuf> {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let aside = folder.with_file_name(format!("{name}.removing-{}", std::process::id()));
    std::fs::rename(folder, &aside)?;
    match std::fs::rename(&aside, folder) {
        Ok(()) => Ok(folder.to_path_buf()),
        Err(e) => {
            warn!(
                "{} could not be named back ({e}); it is removed from there",
                aside.display()
            );
            Ok(aside)
        }
    }
}

/// Each entry of the folder with its files and size, for the log.
fn describe(folder: &Path) -> Vec<String> {
    let Ok(entries) = sorted(folder) else {
        return Vec::new();
    };
    entries
        .iter()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.file_type().is_ok_and(|k| k.is_dir()) {
                let (files, bytes) = measure(&entry.path());
                format!(
                    "{name} ({files} files, {:.1} MB)",
                    bytes as f64 / (1024.0 * 1024.0)
                )
            } else {
                name
            }
        })
        .collect()
}

fn measure(dir: &Path) -> (u64, u64) {
    let mut out = (0, 0);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let (f, b) = measure(&entry.path());
            out = (out.0 + f, out.1 + b);
        } else {
            out.0 += 1;
            out.1 += entry.metadata().map_or(0, |m| m.len());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate::data::{self, Outcome};
    use std::cell::RefCell;
    use std::path::PathBuf;

    struct Homes {
        _dir: tempfile::TempDir,
        old: OldFolders,
        folders: Folders,
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A copy of the shape of the owner's `%LOCALAPPDATA%\N8Tray` on
    /// 2026-12-07, after all four of his apps moved to contract 3.
    fn owners_old_folder() -> Homes {
        let dir = tempfile::tempdir().unwrap();
        let old = OldFolders::under(&dir.path().join("N8Tray"));
        let folders = Folders::under(&dir.path().join("Traybay"));
        let base = &old.base;
        for file in [
            "build/n8hotkeys/.rustc_info.json",
            "build/n8hotkeys/CACHEDIR.TAG",
            "build/n8hotkeys/release/.cargo-lock",
            "build/n8hotkeys/release/deps/n8hotkeys_helper.d",
            "build/n8hotkeys/release/.fingerprint/a/b",
            "cache/N8Tray.Types.81ba8be4f3360692.dll",
            "cache/N8Tray.Types.c44387c8377e4db9.dll",
            "history/2026-11-29.csv",
            "history/2026-12-05.csv",
            "logs/n8tray.2026-11-30.log",
            "logs/n8tray.2026-12-05.log",
            "run/fakeone.token",
            "run/host.json",
            "run/host.lock",
            "run/n8hotkeys.status.json",
            "run/voicedock.token",
            "settings.json",
            "settings.pre-import-20261125-173906.json",
            "start-count",
            "status.json",
        ] {
            write(&base.join(file), "x");
        }
        std::fs::create_dir_all(&old.modules).unwrap();
        Homes {
            _dir: dir,
            old,
            folders,
        }
    }

    fn migrated(h: &Homes) {
        assert!(matches!(
            data::run(&h.old, &h.folders, &mut |_| true),
            Outcome::Migrated { .. }
        ));
    }

    /// The Recycle Bin, as the tests have it: deleted.
    fn delete(path: &Path) -> io::Result<()> {
        std::fs::remove_dir_all(path)
    }

    #[test]
    fn the_owners_old_folder_is_all_n8_tray_s_own() {
        let h = owners_old_folder();
        assert_eq!(unknown_entries(&h.old).unwrap(), Vec::<String>::new());
        migrated(&h);
        let given = RefCell::new(Vec::<PathBuf>::new());
        let recycle = |path: &Path| {
            given.borrow_mut().push(path.to_path_buf());
            delete(path)
        };
        assert_eq!(remove(&h.old, &h.folders, &recycle), None);
        assert_eq!(
            given.borrow().as_slice(),
            std::slice::from_ref(&h.old.base),
            "the folder, whole"
        );
        assert!(!h.old.exists());
        let left: Vec<String> = std::fs::read_dir(h.old.base.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(left, ["Traybay"], "nothing else is touched");
        // Its settings and history were moved first.
        assert!(h.folders.settings_file.is_file());
        assert!(h.folders.history.join("2026-12-05.csv").is_file());
    }

    #[test]
    fn nothing_goes_before_the_move_is_done() {
        let h = owners_old_folder();
        let never = |_: &Path| -> io::Result<()> { panic!("recycled before the move") };
        assert_eq!(remove(&h.old, &h.folders, &never), None);
        // A move done from another folder is not this folder's move.
        let other = OldFolders::under(&h.old.base.with_file_name("Other"));
        write(&other.base.join("settings.json"), "{}");
        assert!(matches!(
            data::run(&other, &h.folders, &mut |_| true),
            Outcome::Migrated { .. }
        ));
        assert!(data::is_done(&h.folders));
        assert_eq!(remove(&h.old, &h.folders, &never), None);
        assert!(h.old.exists());
    }

    /// What is not N8 Tray's own keeps the folder, and Details names it: an
    /// app's manifest by the app, anything else by its path.
    #[test]
    fn unknown_entries_keep_the_folder_and_are_named() {
        let h = owners_old_folder();
        write(&h.old.modules.join("voicedock.json"), "{}");
        write(&h.old.run.join("notes.txt"), "mine");
        write(&h.old.base.join("history/sub/x.csv"), "x");
        write(&h.old.base.join("apps/fake/fake.exe"), "x");
        let sep = MAIN_SEPARATOR;
        assert_eq!(
            unknown_entries(&h.old).unwrap(),
            [
                "apps".to_string(),
                format!("history{sep}sub"),
                format!("modules{sep}voicedock.json"),
                format!("run{sep}notes.txt"),
            ]
        );
        // The move takes `apps`; the rest stays named.
        migrated(&h);
        let never = |_: &Path| -> io::Result<()> { panic!("recycled a folder it does not know") };
        let line = remove(&h.old, &h.folders, &never).expect("a line in Details");
        assert_eq!(line.kind, ProblemKind::Migration);
        assert_eq!(line.file, h.old.base);
        assert_eq!(
            line.message,
            format!(
                "Your old N8 Tray folder was kept because it still holds history{sep}sub, \
                 modules{sep}voicedock.json (the app voicedock, not yet updated for Traybay), \
                 run{sep}notes.txt. Move or delete that, and Traybay removes the folder at its next start"
            )
        );
        assert!(h.old.modules.join("voicedock.json").is_file());
        // Once they are gone, the next start removes the folder.
        std::fs::remove_dir_all(h.old.base.join("history/sub")).unwrap();
        std::fs::remove_file(h.old.modules.join("voicedock.json")).unwrap();
        std::fs::remove_file(h.old.run.join("notes.txt")).unwrap();
        assert_eq!(remove(&h.old, &h.folders, &delete), None);
        assert!(!h.old.exists());
    }

    #[test]
    fn many_unknown_entries_are_counted() {
        let h = owners_old_folder();
        for i in 0..6 {
            write(&h.old.base.join(format!("extra-{i}.txt")), "x");
        }
        migrated(&h);
        let never = |_: &Path| -> io::Result<()> { panic!("recycled") };
        let line = remove(&h.old, &h.folders, &never).unwrap();
        assert!(
            line.message
                .contains("extra-0.txt, extra-1.txt, extra-2.txt, extra-3.txt, 2 more."),
            "{}",
            line.message
        );
    }

    /// An earlier copy holding the old lock keeps the folder, quietly.
    #[test]
    fn a_held_old_lock_keeps_the_folder() {
        let h = owners_old_folder();
        migrated(&h);
        let held = HostLock::acquire(&h.old.run).unwrap().unwrap();
        let never = |_: &Path| -> io::Result<()> { panic!("recycled under a held lock") };
        assert_eq!(remove(&h.old, &h.folders, &never), None);
        drop(held);
        assert!(h.old.exists());
    }

    /// The Recycle Bin refusing it leaves the folder for the next start.
    #[test]
    fn a_refused_recycle_leaves_the_folder() {
        let h = owners_old_folder();
        migrated(&h);
        let refuse = |_: &Path| -> io::Result<()> { Err(io::Error::other("no")) };
        assert_eq!(remove(&h.old, &h.folders, &refuse), None);
        assert!(h.old.base.join("settings.json").is_file());
        assert_eq!(remove(&h.old, &h.folders, &delete), None);
        assert!(!h.old.exists());
    }

    /// A file open in the folder (an app of the old contract still writing
    /// its status): Windows refuses the rename, and the folder is left whole.
    #[cfg(windows)]
    #[test]
    fn a_folder_in_use_is_left_whole() {
        let h = owners_old_folder();
        migrated(&h);
        let open = std::fs::File::open(h.old.run.join("voicedock.token")).unwrap();
        let never = |_: &Path| -> io::Result<()> { panic!("recycled a folder in use") };
        assert_eq!(remove(&h.old, &h.folders, &never), None);
        drop(open);
        assert!(h.old.base.join("settings.json").is_file());
        assert_eq!(remove(&h.old, &h.folders, &delete), None);
        assert!(!h.old.exists());
    }
}
