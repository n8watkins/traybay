//! The tray log: one file per UTC day in the logs folder, the last 7 kept by
//! the date in the file name (`traybay_core::logging::DayLog`, D50), a day's
//! file capped in size, each line stamped with the local time, its date and
//! its offset.
#![forbid(unsafe_code)]

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
use traybay_core::logging::{DayLog, LOG_KEEP_DAYS, LOG_PREFIX, stamp};

/// `2026-12-16T09:12:01.204-08:00`: what the wall clock said, and the instant.
struct LocalStamp;

impl FormatTime for LocalStamp {
    fn format_time(&self, w: &mut Writer<'_>) -> std::fmt::Result {
        w.write_str(&stamp(chrono::Utc::now()))
    }
}

pub fn init(dir: &Path) -> Option<WorkerGuard> {
    let appender = DayLog::open(dir, LOG_PREFIX, LOG_KEEP_DAYS).ok()?;
    // "Recent warnings" starts from what today's file already says, before
    // this start's own lines.
    crate::recent::seed(&appender.path(chrono::Utc::now().date_naive()));
    let (writer, guard) = tracing_appender::non_blocking(appender);
    use tracing_subscriber::prelude::*;
    let file = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_timer(LocalStamp)
        .with_ansi(false)
        .with_target(false);
    tracing_subscriber::registry()
        .with(file.with_filter(tracing_subscriber::filter::LevelFilter::INFO))
        .with(crate::recent::RecentLayer)
        .init();
    Some(guard)
}
