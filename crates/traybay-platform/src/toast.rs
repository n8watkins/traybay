//! A desktop notification (a toast), sent as one AppUserModelID.
//!
//! Windows only for now (the native shell); elsewhere [`show`] says it is
//! not supported. The caller decides whether the user wants notifications.

/// What Windows did with a toast it was handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// Handed to the notification center.
    Shown,
    /// Windows or the user turned this sender's notifications off (the
    /// reason is the notifier's setting); nothing was shown.
    Blocked(String),
    /// Handed over, but Windows has no record of the sender (no shortcut, no
    /// registration), so it may drop the toast without an error.
    Unverified,
}

/// The longest title and body a toast keeps, in characters (Windows shows
/// about this much; a longer text is cut with "...").
pub const MAX_TITLE: usize = 100;
pub const MAX_BODY: usize = 300;

/// The toast's XML: a title and one line of text, both cut to their limit
/// and escaped.
pub fn toast_xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape(&truncate(title, MAX_TITLE)),
        escape(&truncate(body, MAX_BODY))
    )
}

/// `text` cut to `max` characters, the last three being "..." when it was cut.
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max - 3).collect();
    out.push_str("...");
    out
}

/// Registers a test sender under the current user (Windows; elsewhere an
/// error), so its toasts show without a Start menu shortcut.
pub fn register_test_sender(aumid: &str, display_name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::win::toast::register(aumid, display_name)
    }
    #[cfg(not(windows))]
    {
        let _ = (aumid, display_name);
        Err("toasts are not supported on this system yet".into())
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            // Not XML characters, even escaped.
            '\u{FFFE}' | '\u{FFFF}' => {}
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 refuses most control characters, even escaped.
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Shows a toast from the sender `aumid`, or says why not. Blocks while
/// Windows takes it, so call it from a worker thread.
pub fn show(aumid: &str, title: &str, body: &str) -> Result<Shown, String> {
    #[cfg(windows)]
    {
        crate::win::toast::show(aumid, &toast_xml(title, body))
    }
    #[cfg(not(windows))]
    {
        let _ = (aumid, title, body);
        Err("toasts are not supported on this system yet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_to_its_limit() {
        let long = "x".repeat(500);
        let xml = toast_xml(&long, &long);
        assert!(xml.contains(&format!("{}...</text>", "x".repeat(MAX_TITLE - 3))));
        assert!(xml.contains(&format!("{}...</text>", "x".repeat(MAX_BODY - 3))));
        assert!(!xml.contains(&"x".repeat(MAX_BODY)));
        // At the limit it is kept whole, and the cut counts characters.
        let exact = "é".repeat(MAX_TITLE);
        assert!(toast_xml(&exact, "b").contains(&format!("<text>{exact}</text>")));
        assert_eq!(
            truncate(&"é".repeat(MAX_TITLE + 1), MAX_TITLE)
                .chars()
                .count(),
            MAX_TITLE
        );
    }

    #[test]
    fn characters_xml_forbids_are_dropped() {
        let xml = toast_xml("a\u{FFFE}b\u{FFFF}c", "d\u{1}e");
        assert!(xml.contains("<text>abc</text><text>de</text>"), "{xml}");
    }

    #[test]
    fn the_xml_escapes_what_an_app_name_can_hold() {
        let xml = toast_xml("Traybay: <Problem>", "A & B \"stopped\" it's\u{7} down");
        assert_eq!(
            xml,
            "<toast><visual><binding template=\"ToastGeneric\"><text>Traybay: &lt;Problem&gt;</text><text>A &amp; B &quot;stopped&quot; it&apos;s down</text></binding></visual></toast>"
        );
    }
}
