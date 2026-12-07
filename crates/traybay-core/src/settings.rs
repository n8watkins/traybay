//! The host's settings: one JSON file, the single source of truth for what
//! the user chose. Written atomically as UTF-8 without a BOM; a file that does
//! not parse is reported and never overwritten (the PowerShell tray's rules).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::util::write_atomic;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    pub startup: Startup,
    pub memory: MemorySettings,
    /// Notifications for problems (red) only, once per episode.
    pub notifications: bool,
    pub updates: UpdateSettings,
    pub history: HistorySettings,
    /// Compact rows in the native window: one line per app instead of two.
    /// Global, not per app (D35). A file without it reads as off, so it needs
    /// no new schema version.
    pub compact: bool,
    /// The height the native window stops growing at before its list scrolls
    /// (D35). A file without it reads as `short`.
    pub window_height: WindowHeight,
    /// Per app, by id. An app missing here has the defaults.
    pub apps: BTreeMap<String, AppSettings>,
    /// Sections this version does not know, kept as they are (such as a
    /// `wslMemory` section an earlier import copied from the PowerShell tray).
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema_version: SCHEMA_VERSION,
            startup: Startup::default(),
            memory: MemorySettings::default(),
            notifications: true,
            updates: UpdateSettings::default(),
            history: HistorySettings::default(),
            compact: false,
            window_height: WindowHeight::default(),
            apps: BTreeMap::new(),
            other: Map::new(),
        }
    }
}

/// The three heights the window may stop growing at (D35).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowHeight {
    #[default]
    Short,
    Medium,
    Tall,
}

impl WindowHeight {
    /// The preset's name as the file and the commands write it.
    pub fn name(self) -> &'static str {
        match self {
            WindowHeight::Short => "short",
            WindowHeight::Medium => "medium",
            WindowHeight::Tall => "tall",
        }
    }

    /// The preset's name, or `None` for anything else.
    pub fn from_name(name: &str) -> Option<WindowHeight> {
        match name {
            "short" => Some(WindowHeight::Short),
            "medium" => Some(WindowHeight::Medium),
            "tall" => Some(WindowHeight::Tall),
            _ => None,
        }
    }

    /// The height in pixels (logical) the window stops growing at.
    pub fn pixels(self) -> u32 {
        match self {
            WindowHeight::Short => 400,
            WindowHeight::Medium => 500,
            WindowHeight::Tall => 600,
        }
    }
}

/// Unlike `Channel`, an unknown value (a hand-edited file, or a later version's
/// preset) reads as `short` and is not a settings error: a cosmetic limit must
/// never put the whole file in the error state, where nothing can be saved.
impl<'de> Deserialize<'de> for WindowHeight {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(value
            .as_str()
            .and_then(WindowHeight::from_name)
            .unwrap_or_default())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Startup {
    /// Start Traybay at sign-in. Off until the user turns it on.
    pub launch_at_sign_in: bool,
}

/// The memory pressure levels pushed to apps (D21): attention below
/// `attentionBelowGiB` free, problem below `problemBelowGiB` (the PowerShell
/// tray's 3 and 1.5 GB). Traybay does not show the PC's memory (D34).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MemorySettings {
    #[serde(rename = "attentionBelowGiB")]
    pub attention_below_gib: f64,
    #[serde(rename = "problemBelowGiB")]
    pub problem_below_gib: f64,
    /// Keys this version does not read, kept as they are: `notify`, the
    /// low-memory notification setting of 0.6.0 and earlier, so going back
    /// a version keeps the user's choice.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for MemorySettings {
    fn default() -> Self {
        MemorySettings {
            attention_below_gib: 3.0,
            problem_below_gib: 1.5,
            other: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    pub channel: Channel,
    /// Look for updates at start and every 24 h. Nothing installs without a click.
    pub check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            channel: Channel::Stable,
            check: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistorySettings {
    /// Days of per-minute history kept on disk.
    pub keep_days: u32,
}

impl Default for HistorySettings {
    fn default() -> Self {
        HistorySettings { keep_days: 7 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// Turned off: never started, not hosted, shown as off.
    pub enabled: bool,
    /// Start with Traybay. `None` follows the manifest's `autoStartDefault`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_start: Option<bool>,
    /// "Use its own icon": the app is not hosted and not in the hub.
    pub own_icon: bool,
    /// Pinned: shown in the main view. Unpinned apps sit behind one "N more"
    /// line; what is seen only, never what runs (D32). A file without it reads
    /// as pinned, so it needs no new schema version.
    pub pinned: bool,
    /// The user's alert thresholds. Memory alerts come only from here (D38):
    /// `budget.warnMb` is the panel's "Memory warning", and a hand-set
    /// `maxMb`, `cpuWarnPercent` or `sustainSeconds` keeps working as before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetOverride>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            enabled: true,
            auto_start: None,
            own_icon: false,
            pinned: true,
            budget: None,
            other: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_warn_percent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustain_seconds: Option<u32>,
}

/// The memory warnings the host takes, in MiB: from 16 MB to 1 TB. Anything
/// else is refused, never clamped.
pub const MEMORY_WARNING_MB: std::ops::RangeInclusive<u64> = 16..=1_048_576;

impl AppSettings {
    /// The user's memory warning in MiB, or `None` when it is off (D38).
    pub fn memory_warning_mb(&self) -> Option<u64> {
        self.budget.as_ref().and_then(|b| b.warn_mb)
    }

    /// Sets the memory warning (`None` turns it off), keeping the rest of a
    /// hand-set override; an override left empty is removed.
    pub fn set_memory_warning(&mut self, mb: Option<u64>) {
        let mut budget = self.budget.take().unwrap_or_default();
        budget.warn_mb = mb;
        self.budget = (budget != BudgetOverride::default()).then_some(budget);
    }
}

impl Settings {
    /// The app's settings, or the defaults.
    pub fn app(&self, id: &str) -> AppSettings {
        self.apps.get(id).cloned().unwrap_or_default()
    }

    pub fn app_mut(&mut self, id: &str) -> &mut AppSettings {
        self.apps.entry(id.to_string()).or_default()
    }
}

/// The settings as loaded, with the reason they could not be read.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub settings: Settings,
    /// The file did not parse: the defaults are in use and nothing is saved
    /// until the file is fixed and reloaded.
    pub error: Option<String>,
    pub path: PathBuf,
}

impl Loaded {
    /// Saves the settings, unless the file had a parse error.
    pub fn save(&self) -> io::Result<()> {
        if let Some(error) = &self.error {
            return Err(io::Error::other(format!(
                "not saved: {} has an error ({error}); fix it and reload",
                self.path.display()
            )));
        }
        save(&self.path, &self.settings)
    }
}

/// Reads the settings file; a missing file is the defaults.
pub fn load(path: &Path) -> Loaded {
    let (settings, error) = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Settings::default(), None),
        Err(e) => (Settings::default(), Some(e.to_string())),
        Ok(text) => match traybay_contract::parse_json(&text)
            .map_err(|e| e.to_string())
            .and_then(|v| serde_json::from_value::<Settings>(v).map_err(|e| e.to_string()))
        {
            Ok(settings) if settings.schema_version > SCHEMA_VERSION => (
                Settings::default(),
                Some(format!(
                    "schemaVersion {} is newer than this Traybay reads ({SCHEMA_VERSION})",
                    settings.schema_version
                )),
            ),
            Ok(settings) => (settings, None),
            Err(e) => (Settings::default(), Some(e)),
        },
    };
    Loaded {
        settings,
        error,
        path: path.to_path_buf(),
    }
}

pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let mut text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 0.6.0 settings file, with the low-memory notification turned on and
    /// the WSL Memory built-in's app settings: it loads without an error,
    /// and a save keeps both as they were, so going back a version keeps
    /// the user's choices (D34).
    #[test]
    fn a_0_6_settings_file_loads_and_keeps_what_it_no_longer_reads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{ "schemaVersion": 1, "notifications": true,
                 "memory": { "attentionBelowGiB": 4, "problemBelowGiB": 2, "notify": true },
                 "apps": { "wslmemory": { "enabled": true, "autoStart": true, "ownIcon": true, "pinned": false } },
                 "wslMemory": { "distro": "Ubuntu-24.04" } }"#,
        )
        .unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert_eq!(SCHEMA_VERSION, 1);
        assert!(loaded.settings.notifications);
        assert_eq!(loaded.settings.memory.attention_below_gib, 4.0);
        assert_eq!(loaded.settings.memory.problem_below_gib, 2.0);
        assert_eq!(
            loaded.settings.memory.other.get("notify"),
            Some(&Value::Bool(true))
        );
        assert!(!loaded.settings.app("wslmemory").pinned);

        // Saved by this version (any change saves the whole file).
        let mut settings = loaded.settings;
        settings.updates.check = false;
        save(&path, &settings).unwrap();
        let again = load(&path);
        assert_eq!(again.error, None);
        assert_eq!(again.settings, settings);
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["memory"]["notify"], true);
        assert_eq!(written["memory"]["attentionBelowGiB"], 4.0);
        assert_eq!(written["apps"]["wslmemory"]["autoStart"], true);
        assert_eq!(written["wslMemory"]["distro"], "Ubuntu-24.04");

        // The 0.6.0 memory settings read that file back as they wrote it.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OlderMemorySettings {
            #[serde(rename = "attentionBelowGiB")]
            attention_below_gib: f64,
            #[serde(rename = "problemBelowGiB")]
            problem_below_gib: f64,
            notify: bool,
        }
        let older: OlderMemorySettings = serde_json::from_value(written["memory"].clone()).unwrap();
        assert!(older.notify);
        assert_eq!(older.attention_below_gib, 4.0);
        assert_eq!(older.problem_below_gib, 2.0);
    }

    /// A file this version writes from scratch has no `notify`: 0.6.0 reads
    /// a missing `notify` as off, its default.
    #[test]
    fn a_new_file_has_no_low_memory_setting() {
        let text = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!text.contains("notify"), "{text}");
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["memory"]["attentionBelowGiB"], 3.0);
        assert_eq!(value["memory"]["problemBelowGiB"], 1.5);
    }

    #[test]
    fn round_trips_and_keeps_unknown_sections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::default();
        settings
            .other
            .insert("future".into(), serde_json::json!({ "x": 1 }));
        settings.app_mut("fake").own_icon = true;
        save(&path, &settings).unwrap();
        let text = std::fs::read(&path).unwrap();
        assert_ne!(&text[..3], b"\xEF\xBB\xBF", "no BOM");
        let loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert_eq!(loaded.settings, settings);
    }

    #[test]
    fn apps_are_pinned_unless_unpinned() {
        assert!(AppSettings::default().pinned);
        assert!(Settings::default().app("anything").pinned);

        // A file from before the setting existed: every app reads as pinned,
        // with no new schema version.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{ "schemaVersion": 1, "apps": { "voicedock": { "enabled": true, "ownIcon": false } } }"#,
        )
        .unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert_eq!(SCHEMA_VERSION, 1);
        assert!(loaded.settings.app("voicedock").pinned);

        // Unpinned, it is saved and read back.
        let mut settings = loaded.settings;
        settings.app_mut("voicedock").pinned = false;
        save(&path, &settings).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("\"pinned\": false")
        );
        let again = load(&path);
        assert!(!again.settings.app("voicedock").pinned);
        assert_eq!(again.settings, settings);
    }

    /// An older Traybay, whose app settings have no `pinned`, keeps the key
    /// through a load and a save, so going back a version and forward again
    /// loses no choice.
    #[test]
    fn an_older_build_keeps_an_unpinned_app_unpinned() {
        #[derive(Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        struct OlderAppSettings {
            enabled: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            auto_start: Option<bool>,
            own_icon: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            budget: Option<BudgetOverride>,
            #[serde(flatten)]
            other: Map<String, Value>,
        }
        impl Default for OlderAppSettings {
            fn default() -> Self {
                OlderAppSettings {
                    enabled: true,
                    auto_start: None,
                    own_icon: false,
                    budget: None,
                    other: Map::new(),
                }
            }
        }

        let mut settings = Settings::default();
        settings.app_mut("voicedock").pinned = false;
        let text = serde_json::to_string(&settings.apps["voicedock"]).unwrap();
        let older: OlderAppSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(older.other.get("pinned"), Some(&Value::Bool(false)));
        let written = serde_json::to_string(&older).unwrap();
        let back: AppSettings = serde_json::from_str(&written).unwrap();
        assert!(!back.pinned);
        assert!(!back.other.contains_key("pinned"), "read as the field");
    }

    /// The memory warning is `budget.warnMb`: off by default, saved per app,
    /// and a file with a hand-set override reads and keeps all of it (D38).
    #[test]
    fn the_memory_warning_is_saved_per_app_and_keeps_hand_set_overrides() {
        assert_eq!(AppSettings::default().memory_warning_mb(), None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{ "schemaVersion": 1, "apps": {
                 "leadscraper": { "budget": { "warnMb": 900, "maxMb": 1600, "cpuWarnPercent": 70 } },
                 "voicedock": { "enabled": true } } }"#,
        )
        .unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert_eq!(SCHEMA_VERSION, 1);
        let mut settings = loaded.settings;
        assert_eq!(settings.app("leadscraper").memory_warning_mb(), Some(900));
        assert_eq!(settings.app("voicedock").memory_warning_mb(), None);

        // Set on one app, changed on another: the rest of the override stays.
        settings.app_mut("voicedock").set_memory_warning(Some(2048));
        settings
            .app_mut("leadscraper")
            .set_memory_warning(Some(1024));
        save(&path, &settings).unwrap();
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["apps"]["voicedock"]["budget"]["warnMb"], 2048);
        assert_eq!(written["apps"]["leadscraper"]["budget"]["warnMb"], 1024);
        assert_eq!(written["apps"]["leadscraper"]["budget"]["maxMb"], 1600);
        assert_eq!(
            written["apps"]["leadscraper"]["budget"]["cpuWarnPercent"],
            70
        );
        assert_eq!(load(&path).settings, settings);

        // Off: an override with nothing else left goes; one with more keeps it.
        settings.app_mut("voicedock").set_memory_warning(None);
        settings.app_mut("leadscraper").set_memory_warning(None);
        assert_eq!(settings.app("voicedock").budget, None);
        let kept = settings.app("leadscraper").budget.unwrap();
        assert_eq!((kept.warn_mb, kept.max_mb), (None, Some(1600)));
        save(&path, &settings).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("warnMb"), "{text}");
    }

    #[test]
    fn density_and_height_default_to_normal_and_short() {
        let defaults = Settings::default();
        assert!(!defaults.compact);
        assert_eq!(defaults.window_height, WindowHeight::Short);
        assert_eq!(WindowHeight::Short.pixels(), 400);
        assert_eq!(WindowHeight::Medium.pixels(), 500);
        assert_eq!(WindowHeight::Tall.pixels(), 600);

        // A file from before the settings existed reads as the defaults, with
        // no new schema version.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{ "schemaVersion": 1, "notifications": false }"#).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert_eq!(SCHEMA_VERSION, 1);
        assert!(!loaded.settings.compact);
        assert_eq!(loaded.settings.window_height, WindowHeight::Short);

        // Chosen, they are saved and read back.
        let mut settings = loaded.settings;
        settings.compact = true;
        settings.window_height = WindowHeight::Tall;
        save(&path, &settings).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"compact\": true"), "{text}");
        assert!(text.contains("\"windowHeight\": \"tall\""), "{text}");
        let again = load(&path);
        assert_eq!(again.error, None);
        assert_eq!(again.settings, settings);
    }

    #[test]
    fn an_unknown_window_height_reads_as_short_without_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for bad in [
            r#""huge""#,
            r#""TALL""#,
            r#""""#,
            "500",
            "null",
            "true",
            "[]",
        ] {
            std::fs::write(
                &path,
                format!(r#"{{ "compact": true, "windowHeight": {bad}, "notifications": false }}"#),
            )
            .unwrap();
            let loaded = load(&path);
            assert_eq!(loaded.error, None, "{bad}");
            assert_eq!(loaded.settings.window_height, WindowHeight::Short, "{bad}");
            // The rest of the file is read as written.
            assert!(loaded.settings.compact, "{bad}");
            assert!(!loaded.settings.notifications, "{bad}");
        }
    }

    /// An older Traybay, whose settings have neither key, keeps both through a
    /// load and a save, so going back a version and forward again loses no
    /// choice.
    #[test]
    fn an_older_build_keeps_compact_and_the_window_height() {
        #[derive(Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        struct OlderSettings {
            schema_version: u32,
            notifications: bool,
            #[serde(flatten)]
            other: Map<String, Value>,
        }
        impl Default for OlderSettings {
            fn default() -> Self {
                OlderSettings {
                    schema_version: SCHEMA_VERSION,
                    notifications: true,
                    other: Map::new(),
                }
            }
        }

        let settings = Settings {
            compact: true,
            window_height: WindowHeight::Tall,
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let older: OlderSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(older.other.get("compact"), Some(&Value::Bool(true)));
        assert_eq!(
            older.other.get("windowHeight"),
            Some(&Value::String("tall".into()))
        );
        let written = serde_json::to_string(&older).unwrap();
        let back: Settings = serde_json::from_str(&written).unwrap();
        assert!(back.compact);
        assert_eq!(back.window_height, WindowHeight::Tall);
        assert!(!back.other.contains_key("compact"), "read as the field");
        assert!(!back.other.contains_key("windowHeight"));
    }

    #[test]
    fn a_broken_file_is_reported_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ broken").unwrap();
        let loaded = load(&path);
        assert!(loaded.error.is_some());
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.save().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
    }
}
