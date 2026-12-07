//! The status as plain text, for Copy status in the status details: what a
//! user pastes into a bug report. It began as a copy of the Tauri app's
//! (`app/src-tauri/src/report.rs`), which says the old name and goes with
//! that app (lane 5).
#![forbid(unsafe_code)]

use std::fmt::Write as _;

use traybay_core::PRODUCT_NAME;
use traybay_core::model::{HostSnapshot, WarningView};

fn mb(value: Option<f64>) -> String {
    value.map_or_else(|| "-".into(), traybay_core::util::mb_text)
}

pub fn status_text(s: &HostSnapshot, warnings: &[WarningView]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{PRODUCT_NAME} {}: {}", s.version, s.headline);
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
    use super::*;
    use crate::tests::fixture;

    #[test]
    fn it_names_each_app_and_the_warnings() {
        let s = fixture("busy");
        let warnings = vec![WarningView {
            at: "18:02".into(),
            level: "warn".into(),
            message: "VoiceDock did not answer".into(),
            count: 3,
        }];
        let text = status_text(&s, &warnings);
        assert!(text.starts_with(&format!("{PRODUCT_NAME} {}: {}\n", s.version, s.headline)));
        for app in &s.apps {
            assert!(text.contains(&format!("- {} ", app.name)), "{}", app.name);
        }
        assert!(text.ends_with("Recent warnings:\n  18:02 VoiceDock did not answer (x3)\n"));
        assert_eq!(mb(None), "-");
        assert_eq!(mb(Some(1950.0)), "1.9 GB");
    }
}
