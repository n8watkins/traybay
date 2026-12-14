//! The update channel skeleton (plan section 10): which feed to read for the
//! stable or beta channel, when to look, and whether the feed names a newer
//! version. Installing is the native app's job (its updater checks the
//! update's signature against Traybay's public key); the host keeps the install's progress for the
//! snapshot. The setting "Updates" (D72) decides what a check leads to:
//! Install automatically has the app download and verify the update in the
//! background and install it at the next start; Ask me waits for a click;
//! Off makes no check at all. Safe mode (D44) works in every mode.

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;

use crate::settings::Channel;

/// How often to look, after the first look at start.
pub const INTERVAL_HOURS: i64 = 24;
/// The first look waits this long after start, so it never slows sign-in.
pub const FIRST_DELAY_SECONDS: i64 = 60;

pub const RELEASES_PAGE: &str = "https://github.com/n8watkins/traybay/releases";

/// Replaces the feed of every channel, for tests: an update served from this
/// computer. The update must still carry a signature made with the key whose
/// public half is built into Traybay, so the override cannot install anything
/// unsigned, and release builds read only HTTPS feeds.
pub const FEED_ENV: &str = "TRAYBAY_UPDATE_FEED";

/// The feeds for a channel, in the order they are read (see
/// [`default_feed_urls`]), or only the one `TRAYBAY_UPDATE_FEED` names.
pub fn feed_urls(channel: Channel) -> Vec<String> {
    match std::env::var(FEED_ENV) {
        Ok(url) if !url.trim().is_empty() => vec![url.trim().to_string()],
        _ => default_feed_urls(channel)
            .iter()
            .map(|url| url.to_string())
            .collect(),
    }
}

/// The published feeds for a channel, in the format Tauri's updater reads,
/// in the order they are read: Traybay's, at the repository's own name. (The
/// feeds installs from before the rename read stay where they are, frozen
/// at R2, the stepping stone (D70); docs/NATIVE-SWITCH.md, "The update feed
/// after the repo rename".) A list, so a later move can read a new feed first again.
pub fn default_feed_urls(channel: Channel) -> [&'static str; 1] {
    match channel {
        Channel::Stable => {
            ["https://github.com/n8watkins/traybay/releases/latest/download/traybay-windows.json"]
        }
        Channel::Beta => [
            "https://github.com/n8watkins/traybay/releases/download/beta/traybay-beta-windows.json",
        ],
    }
}

/// Reads `feeds` in order with `fetch` (the status and the body, or why the
/// feed could not be reached) and compares the first readable one with
/// `current`. A feed that cannot be reached, is missing or cannot be read
/// passes to the next; when none is readable, the last one's outcome stands
/// (no feed, or its error).
pub fn check_feeds(
    feeds: &[String],
    current: &str,
    mut fetch: impl FnMut(&str) -> Result<(u16, String), String>,
) -> Result<Outcome, String> {
    let mut last = Ok(Outcome::NoFeed);
    for feed in feeds {
        last = fetch(feed).and_then(|(status, body)| compare(status, &body, current));
        match &last {
            Ok(Outcome::NoFeed) | Err(_) => continue,
            Ok(_) => return last,
        }
    }
    last
}

/// The part of the feed this check reads.
#[derive(Debug, Deserialize)]
struct Feed {
    version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A newer version exists.
    Available {
        version: String,
        url: String,
    },
    UpToDate,
    /// The channel has no feed yet.
    NoFeed,
}

/// Reads a feed's text and compares it with `current`.
pub fn compare(status: u16, body: &str, current: &str) -> Result<Outcome, String> {
    if status == 404 {
        return Ok(Outcome::NoFeed);
    }
    if status != 200 {
        return Err(format!("the update feed answered HTTP {status}"));
    }
    let feed: Feed =
        serde_json::from_str(body).map_err(|e| format!("the update feed is unreadable: {e}"))?;
    let latest = semver::Version::parse(feed.version.trim_start_matches('v'))
        .map_err(|e| format!("the update feed's version is unreadable: {e}"))?;
    let current = semver::Version::parse(current).map_err(|e| e.to_string())?;
    Ok(if latest > current {
        Outcome::Available {
            url: format!("{RELEASES_PAGE}/tag/v{latest}"),
            version: latest.to_string(),
        }
    } else {
        Outcome::UpToDate
    })
}

/// Where installing an update stands. The app reports it to the host, which
/// shows it in the snapshot, the window and the tray menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Install {
    #[default]
    Idle,
    /// Downloading; the percentage once the size is known.
    Downloading(Option<u8>),
    /// Downloaded and verified; the installer runs and Traybay restarts.
    Installing,
    /// The last try failed, with why.
    Failed(String),
}

impl Install {
    /// The name the window reads: `idle`, `downloading`, `installing` or `failed`.
    pub fn name(&self) -> &'static str {
        match self {
            Install::Idle => "idle",
            Install::Downloading(_) => "downloading",
            Install::Installing => "installing",
            Install::Failed(_) => "failed",
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Install::Downloading(_) | Install::Installing)
    }
}

/// The download's percentage from the bytes so far and the total, if known.
pub fn percent(done: u64, total: Option<u64>) -> Option<u8> {
    match total {
        Some(total) if total > 0 => Some((done.min(total) * 100 / total) as u8),
        _ => None,
    }
}

/// When the next look is due.
pub fn next_check(started: DateTime<Utc>, last: Option<DateTime<Utc>>) -> DateTime<Utc> {
    match last {
        None => started + Duration::seconds(FIRST_DELAY_SECONDS),
        Some(last) => last + Duration::hours(INTERVAL_HOURS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_have_their_own_feed() {
        let [stable] = default_feed_urls(Channel::Stable);
        let [beta] = default_feed_urls(Channel::Beta);
        // Traybay's feeds, at the repository's name after the rename.
        assert_eq!(
            stable,
            "https://github.com/n8watkins/traybay/releases/latest/download/traybay-windows.json"
        );
        assert!(beta.starts_with("https://github.com/n8watkins/traybay/"));
        assert!(beta.ends_with("/traybay-beta-windows.json"));
    }

    fn feeds(urls: &[&str]) -> Vec<String> {
        urls.iter().map(|u| u.to_string()).collect()
    }

    #[test]
    fn the_first_readable_feed_decides() {
        let newer = r#"{ "version": "0.8.0", "platforms": {} }"#;
        let older = r#"{ "version": "0.7.0", "platforms": {} }"#;
        let mut asked = Vec::new();
        // Before the rename: Traybay's feed does not exist yet.
        let got = check_feeds(&feeds(&["new", "old"]), "0.7.0", |url| {
            asked.push(url.to_string());
            Ok(match url {
                "new" => (404, String::new()),
                _ => (200, newer.into()),
            })
        });
        assert_eq!(asked, ["new", "old"]);
        assert!(matches!(got, Ok(Outcome::Available { ref version, .. }) if version == "0.8.0"));
        // After it: the new feed answers, and the old one is never read, even
        // when it names something else.
        let mut asked = Vec::new();
        let got = check_feeds(&feeds(&["new", "old"]), "0.7.0", |url| {
            asked.push(url.to_string());
            Ok((200, if url == "new" { older } else { newer }.into()))
        });
        assert_eq!(asked, ["new"]);
        assert_eq!(got, Ok(Outcome::UpToDate));
    }

    #[test]
    fn an_unreachable_or_unreadable_feed_passes_to_the_next() {
        let newer = r#"{ "version": "0.8.0", "platforms": {} }"#;
        for first in [
            Err("no connection".to_string()),
            Ok((500, String::new())),
            Ok((200, "{".to_string())),
        ] {
            let got = check_feeds(&feeds(&["new", "old"]), "0.7.0", |url| {
                if url == "new" {
                    first.clone()
                } else {
                    Ok((200, newer.into()))
                }
            });
            assert!(matches!(got, Ok(Outcome::Available { .. })), "{first:?}");
        }
        // None readable: the last one's outcome.
        let got = check_feeds(&feeds(&["new", "old"]), "0.7.0", |url| {
            if url == "new" {
                Ok((200, newer.into()))
            } else {
                unreachable!()
            }
        });
        assert!(got.is_ok());
        assert_eq!(
            check_feeds(&feeds(&["new", "old"]), "0.7.0", |_| Ok((
                404,
                String::new()
            ))),
            Ok(Outcome::NoFeed)
        );
        assert_eq!(
            check_feeds(&feeds(&["new", "old"]), "0.7.0", |url| Err(format!(
                "{url} down"
            ))),
            Err("old down".to_string())
        );
        assert_eq!(
            check_feeds(&[], "0.7.0", |_| unreachable!()),
            Ok(Outcome::NoFeed)
        );
    }

    #[test]
    fn install_progress() {
        assert_eq!(percent(0, Some(200)), Some(0));
        assert_eq!(percent(100, Some(200)), Some(50));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(100, None), None);
        assert_eq!(percent(100, Some(0)), None);
        assert!(Install::Downloading(None).busy());
        assert!(Install::Installing.busy());
        assert!(!Install::Failed("x".into()).busy());
        assert_eq!(Install::default().name(), "idle");
    }

    #[test]
    fn compares_versions() {
        let feed = r#"{ "version": "v1.2.0", "platforms": {} }"#;
        assert_eq!(
            compare(200, feed, "1.1.9").unwrap(),
            Outcome::Available {
                version: "1.2.0".into(),
                url: format!("{RELEASES_PAGE}/tag/v1.2.0")
            }
        );
        assert_eq!(compare(200, feed, "1.2.0").unwrap(), Outcome::UpToDate);
        assert_eq!(compare(404, "", "1.0.0").unwrap(), Outcome::NoFeed);
        assert!(compare(500, "", "1.0.0").is_err());
        assert!(compare(200, "{", "1.0.0").is_err());
    }

    #[test]
    fn schedule() {
        let start = Utc::now();
        assert_eq!(next_check(start, None), start + Duration::seconds(60));
        assert_eq!(next_check(start, Some(start)), start + Duration::hours(24));
    }
}
