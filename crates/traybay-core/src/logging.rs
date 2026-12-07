//! The log: one file per day, `traybay.<day>.log` ([`DayLog`]), and its
//! hygiene: status changes are logged once, and the same error at most once
//! per 5 minutes (the PowerShell tray's rules), so the log stays readable
//! during a long outage.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDate, Utc};

/// The day log's file name prefix: `traybay.<YYYY-MM-DD>.log`, the day in UTC.
pub const LOG_PREFIX: &str = "traybay";

/// The last 7 days of the log are kept, today's included.
pub const LOG_KEEP_DAYS: u32 = 7;

/// The log file of each day (UTC) in one folder, appended to, and the days
/// older than the last `keep_days` removed by the day in their name.
///
/// Not by when a file was created (tracing-appender's `max_log_files`): the
/// move from the old data folder (`crate::migrate::data`) writes the earlier
/// days' files after this start's own,
/// so the day of the move was the oldest file by that measure, and two days
/// later its clean-up removed it, with Traybay's first start and the move's
/// own lines in it.
#[derive(Debug)]
pub struct DayLog {
    dir: PathBuf,
    prefix: String,
    keep_days: u32,
    day: Option<NaiveDate>,
    file: Option<File>,
}

impl DayLog {
    /// Opens today's file in `dir` (created when missing) and removes the
    /// days no longer kept.
    pub fn open(dir: &Path, prefix: &str, keep_days: u32) -> io::Result<DayLog> {
        Self::open_at(dir, prefix, keep_days, Utc::now())
    }

    /// [`DayLog::open`] as at `now`.
    pub fn open_at(
        dir: &Path,
        prefix: &str,
        keep_days: u32,
        now: DateTime<Utc>,
    ) -> io::Result<DayLog> {
        std::fs::create_dir_all(dir)?;
        let mut log = DayLog {
            dir: dir.to_path_buf(),
            prefix: prefix.to_string(),
            keep_days,
            day: None,
            file: None,
        };
        log.file_at(now)?;
        Ok(log)
    }

    /// The file of `day`.
    pub fn path(&self, day: NaiveDate) -> PathBuf {
        self.dir
            .join(format!("{}.{}.log", self.prefix, day.format("%Y-%m-%d")))
    }

    /// Writes `buf` to the file of `now`'s day, opening it (and pruning)
    /// when the day changed.
    pub fn write_at(&mut self, now: DateTime<Utc>, buf: &[u8]) -> io::Result<()> {
        self.file_at(now)?.write_all(buf)
    }

    fn file_at(&mut self, now: DateTime<Utc>) -> io::Result<&mut File> {
        let today = now.date_naive();
        if self.day != Some(today) || self.file.is_none() {
            // The folder may have been deleted since the last day began.
            std::fs::create_dir_all(&self.dir)?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.path(today))?;
            self.file = Some(file);
            self.day = Some(today);
            self.prune(today);
        }
        Ok(self.file.as_mut().expect("opened above"))
    }

    /// Removes this log's day files older than the days kept; any other
    /// file in the folder stays.
    fn prune(&self, today: NaiveDate) {
        let oldest = today - Duration::days(i64::from(self.keep_days.max(1)) - 1);
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(date) = name
                .strip_prefix(&self.prefix)
                .and_then(|rest| rest.strip_prefix('.'))
                .and_then(|rest| rest.strip_suffix(".log"))
                .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                && date < oldest
                && entry.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

impl Write for DayLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_at(Utc::now(), buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

/// Says whether a message is due, per key.
#[derive(Debug, Default)]
pub struct Limiter {
    last: HashMap<String, (DateTime<Utc>, String)>,
}

impl Limiter {
    pub const WINDOW_MINUTES: i64 = 5;

    /// True when `message` under `key` was not logged in the last 5 minutes,
    /// or differs from what was.
    pub fn due(&mut self, key: &str, message: &str, now: DateTime<Utc>) -> bool {
        match self.last.get(key) {
            Some((at, last))
                if last == message && now - *at < Duration::minutes(Self::WINDOW_MINUTES) =>
            {
                false
            }
            _ => {
                self.last
                    .insert(key.to_string(), (now, message.to_string()));
                true
            }
        }
    }

    /// Forgets a key, so its next message is logged (the problem went away).
    pub fn clear(&mut self, key: &str) {
        self.last.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_per_five_minutes() {
        let mut limiter = Limiter::default();
        let now = Utc::now();
        assert!(limiter.due("a", "boom", now));
        assert!(!limiter.due("a", "boom", now + Duration::minutes(4)));
        assert!(limiter.due("a", "other", now + Duration::minutes(4)));
        assert!(limiter.due("b", "boom", now));
        assert!(limiter.due("a", "other", now + Duration::minutes(10)));
        limiter.clear("b");
        assert!(limiter.due("b", "boom", now));
    }

    fn at(day: &str, time: &str) -> DateTime<Utc> {
        format!("{day}T{time}Z").parse().unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    /// One file per UTC day, appended to across starts; the days older than
    /// the last 7 go by the date in their name, whatever their file times,
    /// and other files in the folder stay.
    #[test]
    fn keeps_the_last_seven_days_by_name() {
        let dir = tempfile::tempdir().unwrap();
        // Written before the earlier days' files: the newest day is the
        // oldest file by creation time.
        let mut log =
            DayLog::open_at(dir.path(), LOG_PREFIX, 7, at("2026-12-05", "03:23:39")).unwrap();
        log.write_at(at("2026-12-05", "03:23:39"), b"start\n")
            .unwrap();
        for day in 1..=4 {
            std::fs::write(
                dir.path().join(format!("traybay.2026-12-0{day}.log")),
                "x\n",
            )
            .unwrap();
        }
        std::fs::write(dir.path().join("traybay.2026-11-29.log"), "x\n").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "x\n").unwrap();
        std::fs::write(dir.path().join("traybay.old.log"), "x\n").unwrap();
        // A later start the same day appends.
        let mut log =
            DayLog::open_at(dir.path(), LOG_PREFIX, 7, at("2026-12-05", "09:00:00")).unwrap();
        log.write_at(at("2026-12-05", "09:00:00"), b"again\n")
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("traybay.2026-12-05.log")).unwrap(),
            "start\nagain\n"
        );
        for day in ["2026-12-06", "2026-12-07", "2026-12-08"] {
            log.write_at(at(day, "00:00:01"), day.as_bytes()).unwrap();
        }
        assert_eq!(
            names(dir.path()),
            [
                "notes.txt",
                "traybay.2026-12-02.log",
                "traybay.2026-12-03.log",
                "traybay.2026-12-04.log",
                "traybay.2026-12-05.log",
                "traybay.2026-12-06.log",
                "traybay.2026-12-07.log",
                "traybay.2026-12-08.log",
                "traybay.old.log",
            ]
        );
    }
}
