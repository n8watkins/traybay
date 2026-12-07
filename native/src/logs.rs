//! The tray log: one file per day in the logs folder, the last 7 kept
//! (`traybay_core::logging::DayLog`). The same file names and folder as the
//! Tauri app's (a copy of its `logs.rs`; one of the two goes at the switch).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::WorkerGuard;
use traybay_core::logging::{DayLog, LOG_KEEP_DAYS, LOG_PREFIX};

pub fn init(dir: &Path) -> Option<WorkerGuard> {
    let appender = DayLog::open(dir, LOG_PREFIX, LOG_KEEP_DAYS).ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    use tracing_subscriber::prelude::*;
    let file = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false);
    tracing_subscriber::registry()
        .with(file.with_filter(tracing_subscriber::filter::LevelFilter::INFO))
        .with(crate::recent::RecentLayer)
        .init();
    Some(guard)
}

/// Today's log file, or the newest one.
pub fn latest(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("traybay") && n.ends_with(".log"))
        })
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}
