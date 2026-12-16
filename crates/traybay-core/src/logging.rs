//! The log: one file per day, `traybay.<day>.log` ([`DayLog`]), and its
//! hygiene: status changes are logged once, and the same error at most once
//! per 5 minutes (the PowerShell tray's rules), so the log stays readable
//! during a long outage.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, NaiveDate, SecondsFormat, TimeZone, Utc};

/// The day log's file name prefix: `traybay.<YYYY-MM-DD>.log`, the day in UTC.
pub const LOG_PREFIX: &str = "traybay";

/// The last 7 days of the log are kept, today's included.
pub const LOG_KEEP_DAYS: u32 = 7;

/// A day's file stops growing at this size (5 MiB): one "log full" line, then
/// nothing until the next day's file. A healthy day is about 20 KB.
pub const LOG_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// The log file of each day (UTC) in one folder, appended to, and the days
/// older than the last `keep_days` removed by the day in their name.
///
/// Not by when a file was created (tracing-appender's `max_log_files`): a
/// file copied into the folder later (as the move from the data folder of
/// before the rename did, D50) is not newer by its day, and keeping by
/// creation time removed the wrong day.
#[derive(Debug)]
pub struct DayLog {
    dir: PathBuf,
    prefix: String,
    keep_days: u32,
    day: Option<NaiveDate>,
    file: Option<File>,
    max_bytes: u64,
    /// The size of today's file so far.
    written: u64,
    /// Today's file reached the cap: nothing more is written.
    full: bool,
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
            max_bytes: LOG_MAX_BYTES,
            written: 0,
            full: false,
        };
        log.file_at(now)?;
        Ok(log)
    }

    /// The same log with another size cap (tests).
    pub fn with_max_bytes(mut self, max_bytes: u64) -> DayLog {
        self.max_bytes = max_bytes;
        self.full = self.written >= max_bytes;
        self
    }

    /// The file of `day`.
    pub fn path(&self, day: NaiveDate) -> PathBuf {
        self.dir
            .join(format!("{}.{}.log", self.prefix, day.format("%Y-%m-%d")))
    }

    /// Writes `buf` to the file of `now`'s day, opening it (and pruning)
    /// when the day changed.
    ///
    /// One write is one line: line breaks and other control characters
    /// inside it become spaces (text from an app cannot start a line that
    /// looks like Traybay's own), and past the size cap one "log full" line
    /// ends the day's file.
    pub fn write_at(&mut self, now: DateTime<Utc>, buf: &[u8]) -> io::Result<()> {
        self.file_at(now)?;
        if self.full {
            return Ok(());
        }
        let line = one_line(buf);
        if self.written + line.len() as u64 > self.max_bytes {
            self.full = true;
            let notice = format!(
                "{}  WARN log full for today ({} MB); nothing more is written until tomorrow\n",
                stamp(now),
                self.max_bytes / (1024 * 1024)
            );
            return self.append(notice.as_bytes());
        }
        self.append(&line)
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file
            .as_mut()
            .expect("opened by file_at")
            .write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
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
            self.written = file.metadata().map(|m| m.len()).unwrap_or(0);
            // A file already at its cap (a start later the same day) has said so.
            self.full = self.written >= self.max_bytes;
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

/// A log line's time: local, with the date and the offset
/// (`2026-12-16T09:12:01.204-08:00`), so a line says what the clock on the
/// wall said and still names the instant.
pub fn stamp(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local)
        .to_rfc3339_opts(SecondsFormat::Millis, false)
}

/// One write as one line: control characters (a break inside it, a terminal
/// escape) become spaces, and a single newline ends it.
fn one_line(buf: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(buf);
    let mut line: String = text
        .trim_end_matches(['\r', '\n'])
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.push('\n');
    line.into_bytes()
}

/// One line of a day file: when, its level and its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedLine {
    pub at: DateTime<Utc>,
    pub level: String,
    pub message: String,
}

/// Reads a line as the log writes it (`<time>  <LEVEL> <message>`); `None`
/// for anything else.
pub fn parse_line(line: &str) -> Option<LoggedLine> {
    let (time, rest) = line.split_once(' ')?;
    let at = DateTime::parse_from_rfc3339(time).ok()?.with_timezone(&Utc);
    let rest = rest.trim_start();
    let (level, message) = rest.split_once(' ').unwrap_or((rest, ""));
    if !matches!(level, "TRACE" | "DEBUG" | "INFO" | "WARN" | "ERROR") {
        return None;
    }
    Some(LoggedLine {
        at,
        level: level.to_string(),
        message: message.trim().to_string(),
    })
}

/// The warnings and errors of a day file, oldest first (what "Recent
/// warnings" shows again after a start); empty when there is no file.
pub fn warnings_in(file: &Path) -> Vec<LoggedLine> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(parse_line)
        .filter(|l| l.level == "WARN" || l.level == "ERROR")
        .collect()
}

/// A warning's time as the window shows it in `tz`: `Dec 16 09:12`.
pub fn warning_time<Tz: TimeZone>(t: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    t.with_timezone(tz).format("%b %-d %H:%M").to_string()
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

    /// A day's file stops at its cap with one line saying so, and the next
    /// day's file starts afresh; a start the same day does not say it again.
    #[test]
    fn a_day_file_stops_at_its_cap_with_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let day = at("2026-12-16", "10:00:00");
        let mut log = DayLog::open_at(dir.path(), LOG_PREFIX, 7, day)
            .unwrap()
            .with_max_bytes(100);
        for i in 0..50 {
            log.write_at(day, format!("line {i:02}\n").as_bytes())
                .unwrap();
        }
        let text = std::fs::read_to_string(dir.path().join("traybay.2026-12-16.log")).unwrap();
        assert!(text.len() < 300, "{} bytes", text.len());
        assert_eq!(text.matches("log full for today").count(), 1, "{text}");
        assert!(
            text.contains("line 00\n") && !text.contains("line 49"),
            "{text}"
        );
        assert!(text.trim_end().ends_with("until tomorrow"), "{text}");

        // A start later the same day finds it full and says nothing more.
        let mut again = DayLog::open_at(dir.path(), LOG_PREFIX, 7, day)
            .unwrap()
            .with_max_bytes(100);
        again.write_at(day, b"after restart\n").unwrap();
        let text = std::fs::read_to_string(dir.path().join("traybay.2026-12-16.log")).unwrap();
        assert_eq!(text.matches("log full for today").count(), 1, "{text}");
        assert!(!text.contains("after restart"));

        // The next day is a new file.
        again
            .write_at(at("2026-12-17", "00:00:01"), b"new day\n")
            .unwrap();
        let next = std::fs::read_to_string(dir.path().join("traybay.2026-12-17.log")).unwrap();
        assert_eq!(next, "new day\n");
    }

    /// Text that came from an app cannot start a line of its own: breaks and
    /// other control characters inside one write become spaces.
    #[test]
    fn line_breaks_inside_a_message_cannot_forge_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let day = at("2026-12-16", "10:00:00");
        let mut log = DayLog::open_at(dir.path(), LOG_PREFIX, 7, day).unwrap();
        log.write_at(
            day,
            b"2026-12-16T10:00:00Z  INFO app: ready\r\n2026-12-16T10:00:01Z ERROR forged\x1b[2J\n",
        )
        .unwrap();
        let text = std::fs::read_to_string(dir.path().join("traybay.2026-12-16.log")).unwrap();
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(text.ends_with('\n'));
        assert!(!text.contains('\r') && !text.contains('\u{1b}'), "{text:?}");
        assert!(
            text.contains("ready  2026-12-16T10:00:01Z ERROR forged"),
            "{text:?}"
        );
    }

    #[test]
    fn a_line_has_the_local_time_date_and_offset() {
        let t = at("2026-12-16", "17:12:01");
        let s = stamp(t);
        // Parses back to the same instant, with a date and an offset.
        let back = DateTime::parse_from_rfc3339(&s).unwrap();
        assert_eq!(back.with_timezone(&Utc), t);
        assert_eq!(s.len(), "2026-12-16T09:12:01.000-08:00".len(), "{s}");
    }

    #[test]
    fn it_reads_back_the_lines_it_writes() {
        let new =
            parse_line("2026-12-16T09:12:01.204-08:00  WARN app: could not start: x y").unwrap();
        assert_eq!(
            new.at,
            at("2026-12-16", "17:12:01") + Duration::milliseconds(204)
        );
        assert_eq!(
            (new.level.as_str(), new.message.as_str()),
            ("WARN", "app: could not start: x y")
        );
        // The older files wrote UTC with a microsecond fraction.
        let old = parse_line("2026-12-13T16:50:01.204519Z  INFO Window created").unwrap();
        assert_eq!(old.level, "INFO");
        assert_eq!(old.message, "Window created");
        assert!(parse_line("not a log line").is_none());
        assert!(parse_line("").is_none());
    }

    #[test]
    fn the_warnings_of_a_file_are_the_warn_and_error_lines_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("traybay.2026-12-16.log");
        std::fs::write(
            &file,
            "2026-12-16T10:00:00.000Z  INFO started\n\
             2026-12-16T10:01:00.000Z  WARN a: late\n\
             garbage\n\
             2026-12-16T10:02:00.000Z ERROR b: down\n\
             2026-12-16T10:03:00.000Z DEBUG ignored\n",
        )
        .unwrap();
        let lines = warnings_in(&file);
        let got: Vec<_> = lines
            .iter()
            .map(|l| (l.level.as_str(), l.message.as_str()))
            .collect();
        assert_eq!(got, [("WARN", "a: late"), ("ERROR", "b: down")]);
        assert!(warnings_in(&dir.path().join("none.log")).is_empty());
    }

    #[test]
    fn a_warning_time_has_the_date() {
        let east = chrono::FixedOffset::west_opt(8 * 3600).unwrap();
        assert_eq!(
            warning_time(at("2026-12-16", "17:12:01"), &east),
            "Dec 16 09:12"
        );
        // Across midnight in the zone: the zone's date.
        assert_eq!(
            warning_time(at("2026-12-17", "03:05:00"), &east),
            "Dec 16 19:05"
        );
        assert_eq!(
            warning_time(at("2026-12-05", "20:00:00"), &east),
            "Dec 5 12:00"
        );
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
