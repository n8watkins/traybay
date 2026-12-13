//! The tray log: one file per UTC day in the logs folder, the last 7 kept by
//! the date in the file name (`traybay_core::logging::DayLog`, D50).
#![forbid(unsafe_code)]

use std::path::Path;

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
