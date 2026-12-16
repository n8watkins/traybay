//! What the host publishes: one [`HostSnapshot`], rebuilt on every tick and
//! sent to the tray and the window only when it changed. The window is a view
//! of it; it never computes state of its own.

use serde::{Deserialize, Serialize};

/// The host's levels, worst last (spec section 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LevelName {
    Hidden,
    Off,
    Ok,
    Attention,
    Problem,
}

impl From<traybay_contract::status::Level> for LevelName {
    fn from(level: traybay_contract::status::Level) -> Self {
        use traybay_contract::status::Level;
        match level {
            Level::Hidden => Self::Hidden,
            Level::Off => Self::Off,
            Level::Ok => Self::Ok,
            Level::Attention => Self::Attention,
            Level::Problem => Self::Problem,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSnapshot {
    pub version: String,
    /// The worst level of every app in the hub.
    pub level: LevelName,
    /// "Healthy", "Needs attention" or "Problem", or why nothing runs.
    pub headline: String,
    /// The first reason for the level, such as "VoiceDock: Stopped: crashed".
    pub reason: Option<String>,
    /// Apps in the hub that run, pinned or not.
    pub running: u32,
    /// Apps in the hub (shown in Traybay, not hidden), pinned or not.
    pub total: u32,
    /// Pinned apps that run, for the pinned headline (D32). An unpinned app
    /// pulled into the main view by trouble is shown but not counted.
    pub pinned_running: u32,
    /// Pinned apps in the hub.
    pub pinned_total: u32,
    /// The pinned headline: "2 of 2 running", "Nothing pinned" or "No apps".
    pub pinned_text: String,
    /// The apps outside the main view, behind one "N more" line; `None` when
    /// every app is in it (D32).
    pub more: Option<MoreView>,
    pub memory: MemoryView,
    /// The memory pressure level pushed to apps (10 s in, 60 s out).
    pub pressure: LevelName,
    pub apps: Vec<AppView>,
    pub problems: Vec<ProblemView>,
    pub tray: TrayUsage,
    /// The tray's hover text, at most 127 characters.
    pub tooltip: String,
    pub settings: SettingsView,
    pub update: UpdateView,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    /// Traybay plus every hosted app, in MiB. The PC's own memory is not
    /// Traybay's to show (D34).
    pub n8_mb: f64,
    /// "310 MB in all" (GB from 1000 MB), for the tooltip, the tray menu's
    /// status line and Copy status.
    pub text: String,
}

/// The apps outside the main view (unpinned and not in trouble), as one line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoreView {
    /// At least 1.
    pub count: u32,
    pub running: u32,
    /// The memory of those that run, in MiB, as their rows show it (measured
    /// plus reported inside WSL); 0 when none runs.
    pub memory_mb: f64,
    /// "2 more", or "2 more · 1 running, 40 MB" while some run.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayUsage {
    pub pid: u32,
    /// The tray process alone.
    pub rss_mb: f64,
    /// Its window's processes (the WebView), while there is a window.
    pub window_mb: f64,
    /// The tray process's private memory: what it alone costs the system.
    pub private_mb: Option<f64>,
    /// The window's processes' private memory (the window's budget metric).
    pub window_private_mb: Option<f64>,
    /// The tray process's private working set: the figure Task Manager's
    /// Memory column shows (the tooltip's "RAM"). `None` where the OS does
    /// not give it.
    pub ram_mb: Option<f64>,
    pub cpu_percent: Option<f64>,
    pub history: Option<HistoryView>,
}

/// The last 15 minutes in 10 s steps, oldest first (0 where nothing ran).
impl TrayUsage {
    /// The RAM the tooltip says: the private working set, as Task Manager
    /// shows it, else the whole working set (a little more, never the commit
    /// size). `None` while the process is not measured yet.
    pub fn own_ram_mb(&self) -> Option<f64> {
        self.ram_mb.or((self.rss_mb > 0.0).then_some(self.rss_mb))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub interval_seconds: u32,
    /// The maximum memory of each step, in MiB.
    pub memory_mb: Vec<f64>,
    /// The average CPU of each step, share of the whole machine.
    pub cpu_percent: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
    pub description: Option<String>,
    /// The icon's absolute path, when the manifest has one.
    pub icon: Option<String>,
    pub version: String,
    pub level: LevelName,
    /// The state in the contract's vocabulary (spec section 6).
    pub state: String,
    /// The state in words users see.
    pub words: String,
    /// One line for the row.
    pub summary: String,
    pub detail: Option<String>,
    pub running: bool,
    pub should_run: bool,
    pub enabled: bool,
    /// Shown in Traybay (false: the app uses its own icon).
    pub hosted: bool,
    /// The user's pin: pinned apps are in the main view (D32).
    pub pinned: bool,
    /// In the main view: shown in Traybay, not hidden, and pinned or in
    /// trouble (degraded, failed, a problem or an alert; not starting or busy),
    /// and for 30 s after the trouble clears. The others are in `more`.
    pub in_main_view: bool,
    pub auto_start: bool,
    /// What is happening now, such as "Stopping".
    pub pending: Option<String>,
    /// The last action's outcome, shown for 10 s.
    pub last_outcome: Option<OutcomeView>,
    pub actions: Vec<ActionView>,
    pub components: Vec<ComponentView>,
    pub open: Vec<OpenView>,
    pub menu: Vec<MenuView>,
    /// Memory of every counted process, in MiB.
    pub memory_mb: Option<f64>,
    pub private_mb: Option<f64>,
    pub cpu_percent: Option<f64>,
    pub gpu: Option<GpuView>,
    /// Memory reported for processes the host cannot see (inside WSL).
    pub namespaced_mb: Option<f64>,
    pub processes: Vec<ProcessView>,
    /// A resource alert, such as "Over its 900 MB warning".
    pub alert: Option<String>,
    /// The user's memory warning in MiB; `None` is off, the default (D38).
    pub memory_warning_mb: Option<u32>,
    /// The warning the app's manifest suggests (`budget.warnMb`), offered
    /// when the user turns one on; never in force by itself.
    pub suggested_warning_mb: Option<u32>,
    pub history: Option<HistoryView>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeView {
    pub action: String,
    /// `ok`, `already`, `refused` or `failed`.
    pub outcome: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKindView {
    Start,
    Stop,
    Restart,
    App,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionView {
    pub id: String,
    pub label: String,
    pub kind: ActionKindView,
    /// Possible now; impossible actions are shown dimmed.
    pub enabled: bool,
    /// Applies to one component at a time.
    pub per_component: bool,
    pub confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentView {
    pub id: String,
    pub name: String,
    pub state: String,
    pub words: String,
    pub level: LevelName,
    pub detail: Option<String>,
    pub memory_mb: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenView {
    /// `settings`, `logs`, `folder` or `readme`.
    pub key: String,
    pub label: String,
    pub target: String,
    /// False when the file is missing (shown dimmed; never created to open it).
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuView {
    pub label: String,
    /// `open-url`, `open-path` or `action`.
    pub kind: String,
    pub target: String,
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuView {
    pub mem_mb: Option<f64>,
    pub percent: Option<f64>,
    /// `measured` by the host or `reported` by the app.
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessView {
    pub pid: u32,
    pub role: Option<String>,
    pub component: Option<String>,
    pub name: String,
    pub rss_mb: Option<f64>,
    pub private_mb: Option<f64>,
    pub cpu_percent: Option<f64>,
    pub started_at: String,
    /// `verified`, `unreported`, `unverified`, `rejected` or `reported` (a
    /// namespace the host cannot see).
    pub verdict: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemView {
    pub file: String,
    pub id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub launch_at_sign_in: bool,
    /// The sign-in entry exists but Traybay did not make it.
    pub sign_in_foreign: bool,
    pub notifications: bool,
    pub update_channel: String,
    /// The Updates choice (D72): `auto`, `ask` or `off`.
    pub update_mode: String,
    /// Toasts when an update is ready and after it installed (D72).
    pub update_notifications: bool,
    /// Compact rows (one line per app) in the window (D35).
    pub compact: bool,
    /// The window's height limit: `short`, `medium` or `tall`.
    pub window_height: String,
    /// `window_height` in pixels (400, 500 or 600), so a shell does not
    /// repeat the mapping.
    pub window_height_px: u32,
    /// Why the settings file cannot be read, and what Traybay does about it
    /// (D66): it runs on the last good copy, or holds; nothing is saved.
    pub error: Option<String>,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub channel: String,
    pub available: Option<String>,
    /// The release page of the available version.
    pub url: Option<String>,
    pub checked_at: Option<String>,
    /// Why the last check failed.
    pub error: Option<String>,
    /// Installing it: `idle`, `downloading`, `installing` or `failed`.
    pub install: String,
    /// The download's percentage, once its size is known.
    pub progress: Option<u8>,
    /// Why the last install failed.
    pub install_error: Option<String>,
    /// The version downloaded, verified and kept ready, which installs the
    /// next time Traybay starts (Install automatically, D72).
    pub staged: Option<String>,
    /// The version an install at start did not install: this version
    /// started instead, and never tries that one again by itself (D72).
    pub auto_failed: Option<String>,
}

/// A warning or error from the tray log, for the status details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WarningView {
    /// Local time with the date, `Dec 16 09:12`.
    pub at: String,
    /// `warn` or `error`.
    pub level: String,
    pub message: String,
    /// How many times in a row it was logged.
    pub count: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every optional field set, so the `Some` side of each round-trips too.
    #[test]
    fn views_round_trip_with_every_option_set() {
        let history = HistoryView {
            interval_seconds: 10,
            memory_mb: vec![1.5, 2.0],
            cpu_percent: vec![0.25, 0.5],
        };
        let gpu = GpuView {
            mem_mb: Some(512.0),
            percent: Some(37.5),
            source: "measured".into(),
        };
        let outcome = OutcomeView {
            action: "start".into(),
            outcome: "failed".into(),
            message: Some("no".into()),
        };
        let update = UpdateView {
            channel: "stable".into(),
            available: Some("1.2.3".into()),
            url: Some("https://example.test/r".into()),
            checked_at: Some("2026-11-25T10:00:00Z".into()),
            error: Some("offline".into()),
            install: "failed".into(),
            progress: Some(42),
            install_error: Some("bad signature".into()),
            staged: Some("1.2.3".into()),
            auto_failed: Some("1.2.2".into()),
        };
        let warning = WarningView {
            at: "10:00".into(),
            level: "warn".into(),
            message: "slow".into(),
            count: 3,
        };

        assert_round_trip(&history);
        assert_round_trip(&gpu);
        assert_round_trip(&outcome);
        assert_round_trip(&update);
        assert_round_trip(&warning);
        let more = MoreView {
            count: 2,
            running: 1,
            memory_mb: 40.0,
            text: "2 more · 1 running, 40 MB".into(),
        };
        assert_round_trip(&more);
        assert_eq!(serde_json::to_value(&more).unwrap()["memoryMb"], 40.0);
        assert_eq!(
            serde_json::to_value(&update).unwrap()["installError"],
            "bad signature"
        );
    }

    fn assert_round_trip<T>(value: &T)
    where
        T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_string(value).unwrap();
        let back: T = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, value);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
