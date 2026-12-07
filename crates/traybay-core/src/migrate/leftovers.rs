//! What N8 Tray left that Traybay never uses, deleted by the first starts in
//! the real home and logged (docs/NATIVE-SWITCH.md, "The install itself, on
//! Windows"; D47 for the WebView data):
//!
//! - the Tauri window's WebView data, `%LOCALAPPDATA%\com.n8watkins.n8tray`
//!   (Tauri keeps it in a folder named after the app's identifier), and
//!   `com.n8watkins.n8tray.measure`, left by a measuring run;
//! - the old install folder `%LOCALAPPDATA%\N8 Tray`, when only our files are
//!   left in it (the installer removes them, but a file still locked then is
//!   left for this); anything else in it keeps the folder, and the log says
//!   what.
//!
//! Only while nothing uses them: a folder is renamed first, which Windows
//! refuses while a file in it is open (a WebView2 process of a Tauri copy
//! that has not ended yet, an exe still running), and only the renamed
//! folder is deleted. A folder in use is tried again a few times, then at
//! the next start. A home of its own (`TRAYBAY_HOME`, tests) never touches
//! them.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tracing::{info, warn};

use super::{OLD_INSTALL_FOLDER, TAURI_IDENTIFIER};
use crate::folders::Folders;

/// How often a folder in use is tried again, and how many times in all.
const RETRY_EVERY: Duration = Duration::from_secs(15);
const TRIES: u32 = 20;

/// The files N8 Tray's installers put in the install folder, lower case.
const OLD_INSTALL_FILES: [&str; 4] = [
    "n8tray.exe",
    "n8tray.exe.old",
    "n8tray.exe.new",
    "uninstall.exe",
];

/// A folder to delete, and what it is, for the log.
#[derive(Debug, Clone, PartialEq)]
pub struct Leftover {
    pub folder: PathBuf,
    pub what: &'static str,
    /// Deleted only when every entry in it is one of these (lower case);
    /// `None`: whatever it holds.
    pub only: Option<&'static [&'static str]>,
}

/// The leftovers under a `%LOCALAPPDATA%`.
pub fn leftovers(local_app_data: &Path) -> Vec<Leftover> {
    vec![
        Leftover {
            folder: local_app_data.join(TAURI_IDENTIFIER),
            what: "the Tauri window's WebView data",
            only: None,
        },
        Leftover {
            folder: local_app_data.join(format!("{TAURI_IDENTIFIER}.measure")),
            what: "a measuring run's WebView data",
            only: None,
        },
        Leftover {
            folder: local_app_data.join(OLD_INSTALL_FOLDER),
            what: "N8 Tray's old install folder",
            only: Some(&OLD_INSTALL_FILES),
        },
    ]
}

/// How one try ended.
#[derive(Debug)]
pub enum Removal {
    /// There is no such folder.
    Absent,
    /// Deleted: this many files and bytes.
    Removed { files: u64, bytes: u64 },
    /// It holds something that is not ours: these names.
    NotOurs(Vec<String>),
    /// It could not be renamed: something still uses it.
    InUse(io::Error),
    /// Renamed, but not all of it could be deleted.
    Failed(io::Error),
}

/// Deletes the leftover and what is left of an earlier try
/// (`<folder>.removing-*`), renaming it first so that a folder in use is
/// never half deleted.
pub fn remove(leftover: &Leftover) -> Removal {
    let folder = &leftover.folder;
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Removal::Absent;
    };
    let name = name.to_string_lossy().to_string();
    let mut removed = (0u64, 0u64);
    // An earlier try renamed it and could not finish.
    if let Ok(entries) = std::fs::read_dir(parent) {
        let earlier = format!("{name}.removing-");
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&earlier) {
                let (files, bytes) = measure(&entry.path());
                if std::fs::remove_dir_all(entry.path()).is_ok() {
                    removed = (removed.0 + files, removed.1 + bytes);
                }
            }
        }
    }
    if !folder.exists() {
        return if removed.0 > 0 || removed.1 > 0 {
            Removal::Removed {
                files: removed.0,
                bytes: removed.1,
            }
        } else {
            Removal::Absent
        };
    }
    if let Some(only) = leftover.only {
        let others: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| !only.contains(&n.to_lowercase().as_str()))
                    .collect()
            })
            .unwrap_or_default();
        if !others.is_empty() {
            return Removal::NotOurs(others);
        }
    }
    let aside = parent.join(format!("{name}.removing-{}", std::process::id()));
    if let Err(e) = std::fs::rename(folder, &aside) {
        return Removal::InUse(e);
    }
    let (files, bytes) = measure(&aside);
    match std::fs::remove_dir_all(&aside) {
        Ok(()) => Removal::Removed {
            files: removed.0 + files,
            bytes: removed.1 + bytes,
        },
        Err(e) => Removal::Failed(e),
    }
}

/// The files under `dir` and their bytes.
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

/// In the real home, deletes the leftovers on a thread of its own, trying
/// again while one is in use, and logs what happened.
pub fn remove_in_background(folders: &Folders) {
    if folders.isolated {
        return;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) else {
        return;
    };
    let all = leftovers(Path::new(&local));
    let _ = std::thread::Builder::new()
        .name("traybay-leftovers".into())
        .spawn(move || {
            for leftover in all {
                remove_with_retries(&leftover);
            }
        });
}

fn remove_with_retries(leftover: &Leftover) {
    let (folder, what) = (leftover.folder.display(), leftover.what);
    for attempt in 1..=TRIES {
        match remove(leftover) {
            Removal::Absent => return,
            Removal::Removed { files, bytes } => {
                info!(
                    "Deleted {what} {folder} ({files} files, {:.1} MB); Traybay does not use it",
                    bytes as f64 / (1024.0 * 1024.0)
                );
                return;
            }
            Removal::NotOurs(names) => {
                info!(
                    "Kept {what} {folder}: it holds files that are not N8 Tray's ({})",
                    names.join(", ")
                );
                return;
            }
            Removal::Failed(e) => {
                warn!(
                    "{what} {folder} was only partly deleted ({e}); the rest goes at the next start"
                );
                return;
            }
            Removal::InUse(e) if attempt < TRIES => {
                info!(
                    "{what} {folder} is still in use ({e}); trying again in {} s",
                    RETRY_EVERY.as_secs()
                );
                std::thread::sleep(RETRY_EVERY);
            }
            Removal::InUse(e) => {
                warn!("{what} {folder} is still in use ({e}); trying again at the next start")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn webview(dir: &Path) -> Leftover {
        leftovers(dir).remove(0)
    }

    #[test]
    fn the_folders_are_n8_tray_s() {
        let all = leftovers(Path::new("C:/Users/x/AppData/Local"));
        let folders: Vec<_> = all.iter().map(|l| l.folder.clone()).collect();
        assert_eq!(
            folders,
            [
                Path::new("C:/Users/x/AppData/Local/com.n8watkins.n8tray"),
                Path::new("C:/Users/x/AppData/Local/com.n8watkins.n8tray.measure"),
                Path::new("C:/Users/x/AppData/Local/N8 Tray"),
            ]
        );
    }

    #[test]
    fn deletes_the_folder_and_says_what_it_held() {
        let dir = tempfile::tempdir().unwrap();
        let leftover = webview(dir.path());
        let folder = &leftover.folder;
        assert!(matches!(remove(&leftover), Removal::Absent));
        std::fs::create_dir_all(folder.join("EBWebView/Default")).unwrap();
        std::fs::write(folder.join("EBWebView/Local State"), b"12345").unwrap();
        std::fs::write(folder.join("EBWebView/Default/Preferences"), b"123").unwrap();
        // Next to it, what is not its own stays.
        std::fs::create_dir_all(dir.path().join("Traybay")).unwrap();
        match remove(&leftover) {
            Removal::Removed { files, bytes } => assert_eq!((files, bytes), (2, 8)),
            other => panic!("{other:?}"),
        }
        assert!(!folder.exists());
        let left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(left, ["Traybay"]);
        assert!(matches!(remove(&leftover), Removal::Absent));
    }

    #[test]
    fn the_old_install_folder_goes_only_with_nothing_but_our_files() {
        let dir = tempfile::tempdir().unwrap();
        let leftover = leftovers(dir.path()).remove(2);
        std::fs::create_dir_all(&leftover.folder).unwrap();
        std::fs::write(leftover.folder.join("n8tray.exe.old"), b"x").unwrap();
        std::fs::write(leftover.folder.join("Uninstall.exe"), b"y").unwrap();
        std::fs::write(leftover.folder.join("notes.txt"), b"mine").unwrap();
        match remove(&leftover) {
            Removal::NotOurs(names) => assert_eq!(names, ["notes.txt"]),
            other => panic!("{other:?}"),
        }
        assert!(leftover.folder.join("notes.txt").exists());
        std::fs::remove_file(leftover.folder.join("notes.txt")).unwrap();
        assert!(matches!(
            remove(&leftover),
            Removal::Removed { files: 2, bytes: 2 }
        ));
        assert!(!leftover.folder.exists());
    }

    #[test]
    fn what_an_earlier_try_left_goes_too() {
        let dir = tempfile::tempdir().unwrap();
        let leftover = webview(dir.path());
        let earlier = dir.path().join(format!("{TAURI_IDENTIFIER}.removing-42"));
        std::fs::create_dir_all(&earlier).unwrap();
        std::fs::write(earlier.join("f"), b"1").unwrap();
        assert!(matches!(
            remove(&leftover),
            Removal::Removed { files: 1, bytes: 1 }
        ));
        assert!(!earlier.exists());
    }

    /// A file held open, as a WebView2 process holds its profile: the folder
    /// is left whole and reported in use.
    #[cfg(windows)]
    #[test]
    fn a_folder_in_use_is_left_whole() {
        let dir = tempfile::tempdir().unwrap();
        let leftover = webview(dir.path());
        let folder = &leftover.folder;
        std::fs::create_dir_all(folder.join("EBWebView")).unwrap();
        let path = folder.join("EBWebView/lock");
        std::fs::write(&path, b"x").unwrap();
        let held = std::fs::File::open(&path).unwrap();
        assert!(matches!(remove(&leftover), Removal::InUse(_)));
        assert!(path.exists());
        drop(held);
        assert!(matches!(
            remove(&leftover),
            Removal::Removed { files: 1, .. }
        ));
    }
}
