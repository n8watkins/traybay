//! Requests from another program to the running host: `traybay --stop-app
//! <id>` and `traybay --start-app <id>`, for installers that replace an
//! app's files (D68).
//!
//! A request is a file `requests/<nonce>.json` in the runtime folder, written
//! atomically. The host takes it on its next tick (about once a second),
//! deletes it, carries it out as the user's Stop or Start in the window
//! would, and answers in `requests/<nonce>.result.json`: for a stop once the
//! app's process has ended (or the stop failed), for a start once its process
//! runs. The asking copy waits for the answer and deletes it; when no host is
//! running it writes nothing; and when the host does not take the request in
//! time, it deletes the request again, so a later host never acts on it.
//!
//! These are Traybay's own files, not part of the contract.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::PRODUCT_NAME;
use crate::util::write_atomic;

/// The folder in the runtime folder.
pub const DIR: &str = "requests";
/// A request older than this when the host finds it is dropped: its asker
/// has given up.
pub const STALE_SECONDS: i64 = 30;
/// How long the host works on a request before it answers that it did not
/// finish: past the longest grace period (120 s) and the force stop after it.
pub const HOST_LIMIT_SECONDS: i64 = 150;
/// How long the asking copy waits for the host to take its request.
pub const TAKE_WAIT: StdDuration = StdDuration::from_secs(10);

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Op {
    StopApp,
    StartApp,
}

impl Op {
    fn verb(self) -> &'static str {
        match self {
            Op::StopApp => "stop",
            Op::StartApp => "start",
        }
    }
}

/// A request file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub op: Op,
    pub app: String,
    pub at: DateTime<Utc>,
}

/// How a request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Stopped, or started.
    Done,
    /// It was already stopped, or already running.
    Already,
    /// It did not stop or start; the message says why.
    Failed,
    /// The host has no app with this id.
    Unknown,
}

/// The host's answer file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub outcome: Outcome,
    pub message: String,
}

fn dir(run: &Path) -> PathBuf {
    run.join(DIR)
}

fn answer_path(run: &Path, nonce: &str) -> PathBuf {
    dir(run).join(format!("{nonce}.result.json"))
}

/// The id rule of the contract (spec 3.1).
pub fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

// ---- the host's side ------------------------------------------------------

/// The requests waiting in the runtime folder, each deleted as it is read.
/// A stale, unreadable or foreign file is deleted and skipped. Costs one
/// directory read when there is none (the folder exists only once a request
/// was made).
pub fn take(run: &Path, now: DateTime<Utc>) -> Vec<(String, Request)> {
    let Ok(entries) = std::fs::read_dir(dir(run)) else {
        return Vec::new();
    };
    let mut taken = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Temporary files of an atomic write start with a dot; answers are
        // the host's own.
        if name.starts_with('.') || name.ends_with(".result.json") {
            continue;
        }
        let Some(nonce) = name.strip_suffix(".json") else {
            continue;
        };
        let path = entry.path();
        let text = std::fs::read_to_string(&path).ok();
        // Deleted before it is acted on: a request runs at most once.
        if std::fs::remove_file(&path).is_err() {
            continue;
        }
        let Some(request) = text.and_then(|t| serde_json::from_str::<Request>(&t).ok()) else {
            continue;
        };
        let age = (now - request.at).num_seconds();
        if age.abs() >= STALE_SECONDS || !valid_id(&request.app) {
            continue;
        }
        taken.push((nonce.to_string(), request));
    }
    taken
}

/// Writes the answer to a request.
pub fn answer(run: &Path, nonce: &str, answer: &Answer) -> io::Result<()> {
    let text = serde_json::to_string(answer).map_err(io::Error::other)?;
    write_atomic(&answer_path(run, nonce), text.as_bytes())
}

// ---- the asking side ------------------------------------------------------

/// What asking found.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// The host answered.
    Answered(Answer),
    /// No host runs: nothing was written.
    NotRunning,
    /// The host did not take the request in time; it was deleted again.
    NotTaken,
    /// The host took the request but did not answer in time, or exited.
    NoAnswer,
}

/// Whether a host runs for this runtime folder: its lease is fresh and its
/// process alive (spec 8.1).
pub fn host_running(run: &Path, now: DateTime<Utc>) -> bool {
    let Ok(text) = std::fs::read_to_string(run.join(traybay_contract::lease::FILE_NAME)) else {
        return false;
    };
    let Some(lease) = traybay_contract::lease::parse(&text) else {
        return false;
    };
    // The platform reads creation times in whole seconds.
    lease.is_fresh(now)
        && traybay_platform::process::started_at(lease.pid)
            .is_some_and(|s| (s - lease.pid_started_at).num_seconds().abs() <= 2)
}

/// Asks the running host to stop or start an app, and waits for its answer.
pub fn ask(run: &Path, op: Op, app: &str) -> io::Result<Asked> {
    if !host_running(run, Utc::now()) {
        return Ok(Asked::NotRunning);
    }
    let nonce = format!(
        "{:x}-{:x}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    let request = Request {
        op,
        app: app.to_string(),
        at: Utc::now(),
    };
    let path = dir(run).join(format!("{nonce}.json"));
    write_atomic(
        &path,
        serde_json::to_string(&request)
            .map_err(io::Error::other)?
            .as_bytes(),
    )?;
    let taken_by = Instant::now() + TAKE_WAIT;
    while path.exists() {
        if Instant::now() >= taken_by {
            // Not taken: delete it, unless the host took it just now.
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                _ => return Ok(Asked::NotTaken),
            }
        }
        std::thread::sleep(StdDuration::from_millis(100));
    }
    let answer_file = answer_path(run, &nonce);
    let limit = Instant::now() + StdDuration::from_secs(HOST_LIMIT_SECONDS as u64 + 10);
    let mut checked = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(&answer_file)
            && let Ok(answer) = serde_json::from_str::<Answer>(&text)
        {
            let _ = std::fs::remove_file(&answer_file);
            return Ok(Asked::Answered(answer));
        }
        if Instant::now() >= limit {
            return Ok(Asked::NoAnswer);
        }
        // A host that exited never answers.
        if checked.elapsed() >= StdDuration::from_secs(2) {
            if !host_running(run, Utc::now()) && !answer_file.exists() {
                return Ok(Asked::NoAnswer);
            }
            checked = Instant::now();
        }
        std::thread::sleep(StdDuration::from_millis(100));
    }
}

/// Exit codes of `--stop-app` and `--start-app`, for installers.
pub mod exit {
    /// Stopped (or started), or it already was.
    pub const DONE: i32 = 0;
    /// It did not stop (or start); the message says why.
    pub const FAILED: i32 = 1;
    /// No app id, or not a valid one.
    pub const USAGE: i32 = 2;
    /// Traybay is not running: nothing changed.
    pub const NOT_RUNNING: i32 = 4;
    /// Traybay has no app with this id.
    pub const UNKNOWN_APP: i32 = 5;
    /// Traybay did not take the request, or did not answer in time.
    pub const NO_ANSWER: i32 = 6;
}

/// `traybay --stop-app <id>` and `--start-app <id>`: the exit code and one
/// line to print.
pub fn command(run: &Path, op: Op, app: Option<&str>) -> (i32, String) {
    let verb = op.verb();
    let Some(app) = app.filter(|a| valid_id(a)) else {
        return (
            exit::USAGE,
            format!(
                "--{verb}-app needs an app id ([a-z0-9], then up to 47 of [a-z0-9-]), such as n8hotkeys"
            ),
        );
    };
    match ask(run, op, app) {
        Err(e) => (
            exit::NO_ANSWER,
            format!("Could not ask {PRODUCT_NAME} to {verb} {app}: {e}"),
        ),
        Ok(Asked::NotRunning) => (
            exit::NOT_RUNNING,
            format!("{PRODUCT_NAME} is not running; nothing changed"),
        ),
        Ok(Asked::NotTaken) => (
            exit::NO_ANSWER,
            format!("{PRODUCT_NAME} runs but did not take the request; nothing changed"),
        ),
        Ok(Asked::NoAnswer) => (
            exit::NO_ANSWER,
            format!("{PRODUCT_NAME} did not say whether {app} could {verb}"),
        ),
        Ok(Asked::Answered(answer)) => {
            let code = match answer.outcome {
                Outcome::Done | Outcome::Already => exit::DONE,
                Outcome::Failed => exit::FAILED,
                Outcome::Unknown => exit::UNKNOWN_APP,
            };
            (code, answer.message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_contract_s_rule() {
        for ok in ["n8hotkeys", "a", "0x", "voice-dock", &"a".repeat(48)] {
            assert!(valid_id(ok), "{ok}");
        }
        for bad in ["", "-a", "A", "a_b", "a.b", "a/b", "..", &"a".repeat(49)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_host_takes_each_request_once_and_drops_stale_and_broken_ones() {
        let run = tempfile::tempdir().unwrap();
        let now = Utc::now();
        assert!(take(run.path(), now).is_empty(), "no folder yet");
        let put =
            |name: &str, text: &str| std::fs::write(dir(run.path()).join(name), text).unwrap();
        std::fs::create_dir_all(dir(run.path())).unwrap();
        let request = |op, app: &str, at| {
            serde_json::to_string(&Request {
                op,
                app: app.into(),
                at,
            })
            .unwrap()
        };
        put("a.json", &request(Op::StopApp, "n8hotkeys", now));
        put(
            "b.json",
            &request(
                Op::StartApp,
                "n8hotkeys",
                now - chrono::Duration::seconds(31),
            ),
        );
        put("c.json", "{ half");
        put("d.json", &request(Op::StopApp, "../x", now));
        put(".e.json.1.tmp", &request(Op::StopApp, "x", now));
        put("f.result.json", "{}");
        let taken = take(run.path(), now);
        assert_eq!(taken.len(), 1, "{taken:?}");
        assert_eq!(taken[0].0, "a");
        assert_eq!(taken[0].1.op, Op::StopApp);
        assert!(take(run.path(), now).is_empty(), "taken once");
        let left: Vec<String> = std::fs::read_dir(dir(run.path()))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let mut left = left;
        left.sort();
        assert_eq!(left, [".e.json.1.tmp", "f.result.json"]);
    }

    #[test]
    fn nothing_is_written_when_no_host_runs() {
        let run = tempfile::tempdir().unwrap();
        let (code, message) = command(run.path(), Op::StopApp, Some("n8hotkeys"));
        assert_eq!(code, exit::NOT_RUNNING, "{message}");
        assert!(!dir(run.path()).exists());
        let (code, _) = command(run.path(), Op::StopApp, None);
        assert_eq!(code, exit::USAGE);
        let (code, _) = command(run.path(), Op::StartApp, Some("Bad Id"));
        assert_eq!(code, exit::USAGE);
    }
}
