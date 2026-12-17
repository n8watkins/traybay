//! The last warnings and errors from the tray log, kept in memory for the
//! status details ("Recent warnings"). A `tracing` layer next to the log
//! file's, so every warning anywhere in the host is seen once.
#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::Mutex;

use chrono::{Local, TimeZone, Utc};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};
use traybay_core::logging::{self, LoggedLine};
use traybay_core::model::WarningView;

/// How many are kept.
const KEEP: usize = 20;

static RECENT: Mutex<VecDeque<WarningView>> = Mutex::new(VecDeque::new());

/// The kept warnings, newest first.
pub fn list() -> Vec<WarningView> {
    RECENT.lock().unwrap().iter().rev().cloned().collect()
}

/// Adds one; the same message again right after only counts up.
pub fn push(level: &str, message: String, at: String) {
    push_into(&mut RECENT.lock().unwrap(), level, message, at);
}

fn push_into(recent: &mut VecDeque<WarningView>, level: &str, message: String, at: String) {
    if let Some(last) = recent.back_mut()
        && last.message == message
        && last.level == level
    {
        last.count += 1;
        last.at = at;
        return;
    }
    recent.push_back(WarningView {
        at,
        level: level.into(),
        message,
        count: 1,
    });
    while recent.len() > KEEP {
        recent.pop_front();
    }
}

/// Fills the list from the warnings and errors of today's log file, as the
/// start of the process finds it: after a crash or a restart it is the first
/// thing someone opens, and an empty list says nothing went wrong.
pub fn seed(file: &std::path::Path) {
    let kept = from_lines(&logging::warnings_in(file), &Local);
    *RECENT.lock().unwrap() = kept;
}

fn from_lines<Tz: TimeZone>(lines: &[LoggedLine], tz: &Tz) -> VecDeque<WarningView>
where
    Tz::Offset: std::fmt::Display,
{
    let mut kept = VecDeque::new();
    for line in lines {
        let level = if line.level == "ERROR" {
            "error"
        } else {
            "warn"
        };
        let at = logging::warning_time(line.at, tz);
        push_into(&mut kept, level, line.message.clone(), at);
    }
    kept
}

pub struct RecentLayer;

impl<S: Subscriber> Layer<S> for RecentLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warn",
            _ => return,
        };
        let mut message = Message(String::new());
        event.record(&mut message);
        let at = logging::warning_time(Utc::now(), &Local);
        push(level, one_line(&message.0), at);
    }
}

/// A message as the log file holds it: one line, so the list and the file
/// agree (text from an app may have line breaks, and the file turns them into
/// spaces).
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

struct Message(String);

impl Visit for Message {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_count_up_and_the_newest_comes_first() {
        push("warn", "a".into(), "10:00".into());
        push("warn", "a".into(), "10:01".into());
        push("error", "b".into(), "10:02".into());
        let list = list();
        let a = list.iter().find(|w| w.message == "a").unwrap();
        assert_eq!((a.count, a.at.as_str()), (2, "10:01"));
        let b = list.iter().position(|w| w.message == "b").unwrap();
        let a = list.iter().position(|w| w.message == "a").unwrap();
        assert!(b < a);
    }

    /// After a start the list is today's file, newest first: the times
    /// carry the date in the user's zone, a repeat folds into a count, and
    /// lines that are not warnings stay out.
    #[test]
    fn it_starts_from_the_warnings_in_todays_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("traybay.2026-12-16.log");
        std::fs::write(
            &file,
            "2026-12-16T01:00:00.000Z  INFO started\n\
             2026-12-16T01:05:00.000Z  WARN Update check failed: No such host is known\n\
             2026-12-16T01:35:00.000Z  WARN Update check failed: No such host is known\n\
             2026-12-16T03:12:00.000Z ERROR n8hotkeys: exited (code 1)\n",
        )
        .unwrap();
        let west = chrono::FixedOffset::west_opt(8 * 3600).unwrap();
        let kept = from_lines(&traybay_core::logging::warnings_in(&file), &west);
        let list: Vec<_> = kept
            .iter()
            .rev()
            .map(|w| (w.at.as_str(), w.level.as_str(), w.message.as_str(), w.count))
            .collect();
        assert_eq!(
            list,
            [
                ("Dec 15 19:12", "error", "n8hotkeys: exited (code 1)", 1),
                (
                    "Dec 15 17:35",
                    "warn",
                    "Update check failed: No such host is known",
                    2
                ),
            ]
        );
    }

    #[test]
    fn a_message_from_an_app_is_one_line() {
        assert_eq!(one_line("a\r\nb\x1b[2Jc "), "a  b [2Jc");
    }
}
