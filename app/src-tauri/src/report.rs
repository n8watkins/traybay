//! The status as plain text, for Copy status in the status details: what a
//! user pastes into a bug report.

use std::fmt::Write as _;

use traybay_core::model::{HostSnapshot, WarningView};

fn mb(value: Option<f64>) -> String {
    value.map_or_else(|| "-".into(), traybay_core::util::mb_text)
}

pub fn status_text(s: &HostSnapshot, warnings: &[WarningView]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "N8 Tray {}: {}", s.version, s.headline);
    if let Some(reason) = &s.reason {
        let _ = writeln!(out, "Reason: {reason}");
    }
    let _ = writeln!(
        out,
        "{} of {} running · {}",
        s.running, s.total, s.memory.text
    );
    let _ = writeln!(
        out,
        "This app: {} (private {}), window {} (private {})",
        mb(Some(s.tray.rss_mb)),
        mb(s.tray.private_mb),
        mb(Some(s.tray.window_mb)),
        mb(s.tray.window_private_mb),
    );
    for app in &s.apps {
        let pids: Vec<String> = app
            .processes
            .iter()
            .filter(|p| p.verdict == "verified")
            .map(|p| p.pid.to_string())
            .collect();
        let _ = writeln!(
            out,
            "- {} {}: {} ({}){}, {}, CPU {}{}",
            app.name,
            app.version,
            app.words,
            app.state,
            if app.hosted { "" } else { ", own icon" },
            mb(app.memory_mb),
            app.cpu_percent
                .map(|c| format!("{c:.1}%"))
                .unwrap_or_else(|| "-".into()),
            if pids.is_empty() {
                String::new()
            } else {
                format!(", pid {}", pids.join(" "))
            },
        );
    }
    for problem in &s.problems {
        let _ = writeln!(out, "Problem: {}: {}", problem.file, problem.message);
    }
    if !warnings.is_empty() {
        let _ = writeln!(out, "Recent warnings:");
        for w in warnings {
            let times = if w.count > 1 {
                format!(" (x{})", w.count)
            } else {
                String::new()
            };
            let _ = writeln!(out, "  {} {}{times}", w.at, w.message);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::mb;

    /// The figures read as they did with the report's own formatter.
    #[test]
    fn memory_figures_read_as_before() {
        assert_eq!(mb(None), "-");
        assert_eq!(mb(Some(0.0)), "0 MB");
        assert_eq!(mb(Some(15.2)), "15 MB");
        assert_eq!(mb(Some(999.4)), "999 MB");
        assert_eq!(mb(Some(999.6)), "1000 MB");
        assert_eq!(mb(Some(1000.0)), "1.0 GB");
        assert_eq!(mb(Some(1950.0)), "1.9 GB");
    }
}
