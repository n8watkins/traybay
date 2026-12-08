//! The tray icon's hover text. The shell shows at most 127 characters; the
//! status line comes first (cut at 63), the notes (Traybay's memory in all)
//! come before a long list of apps, and the list gets the room that is
//! left (the PowerShell tray's rules).

pub const LIMIT: usize = 127;
const STATUS_LIMIT: usize = 63;
const MIN_RUNNING: usize = 24;

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(3)).collect();
    out = out.trim_end().to_string();
    out.push_str("...");
    out
}

/// The tooltip's first line: "Traybay: Healthy · 4 MB RAM", Traybay's own RAM
/// (`TrayUsage::own_ram_mb`, the private working set, so it can be checked
/// against Task Manager's Memory column) after the status, joined with " · "
/// as the hub's rows and the menu do. Without a measurement yet it is the
/// status alone, never "0 MB RAM". The status is first and short, so the cut
/// in `format` never reaches it.
pub fn status_line(status: &str, own_ram_mb: Option<f64>) -> String {
    match own_ram_mb {
        Some(mb) => format!("{status} \u{b7} {} RAM", crate::util::mb_text(mb)),
        None => status.to_string(),
    }
}

/// `status` such as "Traybay: Healthy", `running` the names of running apps in
/// the main view, `more_running` how many apps outside it run (the snapshot's
/// `more.running`, said only as "N more running", D32), `notes` lines such as
/// "310 MB in all".
pub fn format(status: &str, running: &[String], more_running: usize, notes: &[String]) -> String {
    let status = cut(status, STATUS_LIMIT);
    let mut notes: Vec<String> = notes.to_vec();
    let used = |notes: &[String]| {
        status.chars().count() + notes.iter().map(|m| m.chars().count() + 1).sum::<usize>()
    };
    let any = !running.is_empty() || more_running > 0;
    if any {
        // Drop notes from the end until the list has some room.
        while !notes.is_empty() && LIMIT.saturating_sub(used(&notes) + 1) < MIN_RUNNING {
            notes.pop();
        }
    }
    let mut lines = vec![status.clone()];
    if any {
        let room = LIMIT.saturating_sub(used(&notes) + 1);
        let more = format!("{more_running} more running");
        lines.push(match (running.is_empty(), more_running) {
            (_, 0) => cut(&format!("Running: {}", running.join(", ")), room),
            (true, _) => cut(&more, room),
            // The count stays whole when the names are cut.
            (false, _) => {
                let suffix = format!(" · {more}");
                let names = cut(
                    &format!("Running: {}", running.join(", ")),
                    room.saturating_sub(suffix.chars().count()),
                );
                format!("{names}{suffix}")
            }
        });
    }
    lines.extend(notes);
    cut(&lines.join("\n"), LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_shell_limit() {
        let text = format(
            "Traybay: Healthy",
            &["N8 Hotkeys".into(), "VoiceDock".into()],
            0,
            &["667 MB in all".into()],
        );
        assert_eq!(
            text,
            "Traybay: Healthy\nRunning: N8 Hotkeys, VoiceDock\n667 MB in all"
        );
        let many: Vec<String> = (0..30).map(|i| format!("App number {i}")).collect();
        let long_status = "Traybay: Problem: ".to_string() + &"x".repeat(100);
        let notes = [
            "1.9 GB in all".to_string(),
            "App monitor restarted after an error".to_string(),
        ];
        let text = format(&long_status, &many, 0, &notes);
        assert!(text.chars().count() <= LIMIT, "{}", text.chars().count());
        assert!(text.lines().next().unwrap().chars().count() <= STATUS_LIMIT);
        assert!(text.contains("Running: App number 0"));
    }

    /// The host puts the memory in all last, so it gives way before another note.
    #[test]
    fn the_memory_line_gives_way_first() {
        let status = format!("Traybay: Problem: {}", "x".repeat(22));
        assert_eq!(status.chars().count(), 40);
        let notes = [
            "App monitor restarted after an error, see the log for details".to_string(),
            "117 MB in all".to_string(),
        ];
        let text = format(&status, &["N8 Hotkeys".into()], 0, &notes);
        assert!(text.chars().count() <= LIMIT, "{}", text.chars().count());
        assert!(text.contains("Running: N8 Hotkeys"), "{text}");
        assert!(text.ends_with(notes[0].as_str()), "{text}");
        assert!(!text.contains("in all"), "{text}");
    }

    #[test]
    fn nothing_running() {
        assert_eq!(
            format("Traybay: Nothing running", &[], 0, &[]),
            "Traybay: Nothing running"
        );
    }

    #[test]
    fn unpinned_apps_are_counted_not_named() {
        let notes = ["310 MB in all".to_string()];
        assert_eq!(
            format("Traybay: Healthy", &["N8 Hotkeys".into()], 2, &notes),
            "Traybay: Healthy\nRunning: N8 Hotkeys · 2 more running\n310 MB in all"
        );
        assert_eq!(
            format("Traybay: Healthy", &[], 1, &notes),
            "Traybay: Healthy\n1 more running\n310 MB in all"
        );

        // The `pinned` interface fixture's tooltip.
        assert_eq!(
            format(
                "Traybay: Needs attention",
                &["Lead Scraper".into(), "VoiceDock".into()],
                1,
                &["768 MB in all".into()]
            ),
            "Traybay: Needs attention\nRunning: Lead Scraper, VoiceDock · 1 more running\n768 MB in all"
        );

        // A long list is cut, the count is not.
        let many: Vec<String> = (0..30).map(|i| format!("App number {i}")).collect();
        let text = format("Traybay: Healthy", &many, 3, &notes);
        assert!(text.chars().count() <= LIMIT, "{}", text.chars().count());
        let line = text.lines().nth(1).unwrap();
        assert!(line.starts_with("Running: App number 0"), "{line}");
        assert!(line.ends_with("... · 3 more running"), "{line}");
    }

    #[test]
    fn own_memory_follows_the_status() {
        let line = status_line("Traybay: Healthy", Some(4.2));
        assert_eq!(line, "Traybay: Healthy \u{b7} 4 MB RAM");
        let text = format(
            &line,
            &["N8 Hotkeys".into(), "VoiceDock".into()],
            0,
            &["60 MB in all".into()],
        );
        assert_eq!(
            text,
            "Traybay: Healthy \u{b7} 4 MB RAM\nRunning: N8 Hotkeys, VoiceDock\n60 MB in all"
        );
        assert_eq!(
            status_line("Traybay: Needs attention", Some(1500.0)),
            "Traybay: Needs attention \u{b7} 1.5 GB RAM"
        );
        assert_eq!(
            status_line("Traybay: Problem", Some(12.8)),
            "Traybay: Problem \u{b7} 13 MB RAM"
        );
    }

    /// The figure is the private working set (what Task Manager shows), never
    /// the commit size; the whole working set stands in where the OS gives no
    /// private figure, and nothing is said before the first measurement.
    #[test]
    fn the_ram_is_the_private_working_set() {
        use crate::model::TrayUsage;
        let mut tray = TrayUsage {
            pid: 1,
            rss_mb: 15.2,
            window_mb: 0.0,
            private_mb: Some(16.4),
            window_private_mb: None,
            ram_mb: Some(4.6),
            cpu_percent: None,
            history: None,
        };
        assert_eq!(tray.own_ram_mb(), Some(4.6));
        assert_eq!(
            status_line("Traybay: Healthy", tray.own_ram_mb()),
            "Traybay: Healthy \u{b7} 5 MB RAM"
        );
        tray.ram_mb = None;
        assert_eq!(tray.own_ram_mb(), Some(15.2));
        tray.rss_mb = 0.0;
        assert_eq!(tray.own_ram_mb(), None);
    }

    #[test]
    fn unmeasured_own_memory_shows_no_number() {
        let line = status_line("Traybay: Healthy", None);
        assert_eq!(line, "Traybay: Healthy");
        assert_eq!(
            format(&line, &["N8 Hotkeys".into()], 0, &["60 MB in all".into()]),
            "Traybay: Healthy\nRunning: N8 Hotkeys\n60 MB in all"
        );
    }

    #[test]
    fn a_long_list_is_cut_and_the_first_line_stays_whole() {
        let many: Vec<String> = (0..30).map(|i| format!("App number {i}")).collect();
        let line = status_line("Traybay: Needs attention", Some(1500.0));
        let text = format(&line, &many, 0, &["1.9 GB in all".into()]);
        assert!(text.chars().count() <= LIMIT, "{}", text.chars().count());
        assert_eq!(text.lines().next().unwrap(), line);
        assert!(
            text.lines()
                .nth(1)
                .unwrap()
                .starts_with("Running: App number 0")
        );
    }
}
