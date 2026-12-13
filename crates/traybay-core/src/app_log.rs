//! Each hosted app's error output, kept so a crash can be diagnosed (D69):
//! `logs\apps\<id>.log`.
//!
//! The app's standard error is this file itself, opened for appending and
//! handed to the process when Traybay starts it: the app writes to disk
//! directly, so it never waits on Traybay, and Traybay has no pipe to drain
//! and no thread to read it. Traybay adds one line when it starts the app and
//! one when the app exits unexpectedly, and keeps the file small: past
//! [`TRIM_ABOVE`] it keeps the last [`KEEP`] bytes, checked on every tick
//! (one file-size read per running app). Files of apps not run for
//! [`crate::logging::LOG_KEEP_DAYS`] days are removed when the host starts.
//! Standard output is not kept (D69 says why).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::util::timestamp;

/// The folder in the logs folder.
pub const DIR: &str = "apps";
/// A file over this size is trimmed.
pub const TRIM_ABOVE: u64 = 1024 * 1024;
/// What a trim keeps: the end of the file, from the first whole line.
pub const KEEP: u64 = 64 * 1024;

/// `logs\apps\<id>.log`.
pub fn path(logs: &Path, id: &str) -> PathBuf {
    logs.join(DIR).join(format!("{id}.log"))
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Opens the app's file for a new run (trimmed first when too big), writes
/// the start line, and returns the handle to give the process as its
/// standard error.
pub fn open_for_run(logs: &Path, id: &str, what: &str, now: DateTime<Utc>) -> io::Result<File> {
    let path = path(logs, id);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    trim(&path)?;
    let mut file = append(&path)?;
    writeln!(file, "==== {} Traybay starts {what} ====", timestamp(now))?;
    Ok(file)
}

/// Adds a line of Traybay's own to the app's file, if it has one (an exit
/// and its code).
pub fn note(logs: &Path, id: &str, text: &str, now: DateTime<Utc>) {
    let path = path(logs, id);
    if path.exists()
        && let Ok(mut file) = append(&path)
    {
        let _ = writeln!(file, "==== {} {text} ====", timestamp(now));
    }
}

/// Keeps the file under [`TRIM_ABOVE`]: past it, only the last [`KEEP`]
/// bytes stay, from the first line that starts in them. Returns whether it
/// trimmed. The running app keeps appending to the same file: its writes go
/// to the end, wherever that is.
pub fn trim(path: &Path) -> io::Result<bool> {
    let len = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if len <= TRIM_ABOVE {
        return Ok(false);
    }
    let mut tail = Vec::with_capacity(KEEP as usize);
    {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::End(-(KEEP as i64)))?;
        file.take(KEEP).read_to_end(&mut tail)?;
    }
    let start = tail.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
    // A write handle, not an append one: on Windows an append handle has no
    // right to cut the file (`set_len` fails with "Access is denied"). The
    // app's own handle appends, so its writes still go to the new end.
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.set_len(0)?;
    file.write_all(b"==== (earlier output trimmed) ====\n")?;
    file.write_all(&tail[start..])?;
    Ok(true)
}

/// Removes the files of apps whose output was last written over
/// `keep_days` days ago.
pub fn prune(logs: &Path, keep_days: u32) {
    let Ok(entries) = fs::read_dir(logs.join(DIR)) else {
        return;
    };
    let limit = std::time::Duration::from_secs(u64::from(keep_days.max(1)) * 24 * 3600);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > limit);
        let ours = entry.file_name().to_string_lossy().ends_with(".log");
        if old && ours {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_appends_after_a_start_line() {
        let logs = tempfile::tempdir().unwrap();
        let now = Utc::now();
        let mut file = open_for_run(logs.path(), "a", "a 1.0.0", now).unwrap();
        writeln!(file, "panicked at main.rs:3").unwrap();
        drop(file);
        note(logs.path(), "a", "exited unexpectedly: exit code 101", now);
        let text = fs::read_to_string(path(logs.path(), "a")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].starts_with("==== ") && lines[0].ends_with("Traybay starts a 1.0.0 ===="));
        assert_eq!(lines[1], "panicked at main.rs:3");
        assert!(lines[2].ends_with("exited unexpectedly: exit code 101 ===="));
        // No file, no note.
        note(logs.path(), "b", "exited", now);
        assert!(!path(logs.path(), "b").exists());
    }

    #[test]
    fn a_big_file_keeps_its_last_whole_lines() {
        let logs = tempfile::tempdir().unwrap();
        let file = path(logs.path(), "a");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let line = "x".repeat(99) + "\n";
        let mut body = line.repeat((TRIM_ABOVE / 100) as usize);
        body.push_str(&"y".repeat((TRIM_ABOVE as usize) - body.len() - 1));
        body.push('\n');
        assert_eq!(body.len() as u64, TRIM_ABOVE);
        fs::write(&file, body).unwrap();
        assert!(!trim(&file).unwrap(), "at the limit");
        let mut handle = append(&file).unwrap();
        handle.write_all(b"the last words\n").unwrap();
        assert!(trim(&file).unwrap());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.len() as u64 <= KEEP + 64, "{}", text.len());
        assert!(text.starts_with("==== (earlier output trimmed) ====\nxxx"));
        assert!(text.ends_with("the last words\n"));
        assert!(
            text.lines()
                .skip(1)
                .all(|l| l.len() == 99 || l.starts_with('y') || l == "the last words"),
            "only whole lines are kept"
        );
        // A handle the app still holds appends after the kept tail.
        handle.write_all(b"after the trim\n").unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.ends_with("the last words\nafter the trim\n"), "{text}");
        assert!(!trim(&path(logs.path(), "none")).unwrap());
    }

    #[test]
    fn prune_keeps_recent_files() {
        let logs = tempfile::tempdir().unwrap();
        let file = path(logs.path(), "a");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        prune(logs.path(), 7);
        assert!(file.exists());
        prune(logs.path(), 0);
        assert!(file.exists(), "0 days counts as 1");
        let week_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 3600);
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(week_ago)
            .unwrap();
        prune(logs.path(), 7);
        assert!(!file.exists(), "not written for 8 days");
    }
}
