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
    /// Keys this version does not know, kept as they are (as in every
    /// section), so a later version's choice survives a save here.
    #[serde(flatten)]
    pub other: Map<String, Value>,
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

/// What Traybay does about updates (D72): the setting "Updates".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    /// "Install automatically": a newer signed version is downloaded and
    /// verified in the background, kept ready, and installed silently the
    /// next time Traybay starts, before its window or host does anything.
    /// Never while it runs, so nothing takes the focus.
    #[default]
    Auto,
    /// "Ask me": the banner and the tray menu offer it; nothing installs
    /// without a click (the behavior before D72).
    Ask,
    /// "Off": no checks at all. Safe mode (D44) still works.
    Off,
}

impl UpdateMode {
    /// The name in the settings file and the window: `auto`, `ask`, `off`.
    pub fn name(self) -> &'static str {
        match self {
            UpdateMode::Auto => "auto",
            UpdateMode::Ask => "ask",
            UpdateMode::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<UpdateMode> {
        [UpdateMode::Auto, UpdateMode::Ask, UpdateMode::Off]
            .into_iter()
            .find(|m| m.name() == name)
    }

    /// Whether Traybay looks for updates at all.
    pub fn checks(self) -> bool {
        self != UpdateMode::Off
    }
}

/// The `updates` section. In the file it is `channel`, `mode`, `check` and
/// `notifications` (D72):
///
/// - `mode` is the Updates choice. A file without it (written before D72)
///   reads `check`: `false` is Off, anything else Install automatically.
/// - `check` is still written, `false` only for Off, for an older version
///   that reads only it. When it says otherwise than `mode` about being off,
///   an older version changed it after this one wrote the file, so it wins:
///   `false` is Off, and `true` with `mode: off` is Install automatically.
/// - `notifications` is "Update notifications", apart from the problem
///   notifications: on unless the file says otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "UpdatesInFile", into = "UpdatesInFile")]
pub struct UpdateSettings {
    pub channel: Channel,
    pub mode: UpdateMode,
    /// A toast when an update is ready and on the first start of the new
    /// version, once each.
    pub notifications: bool,
    /// Keys this version does not know, kept on save (D66).
    pub other: Map<String, Value>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            channel: Channel::Stable,
            mode: UpdateMode::Auto,
            notifications: true,
            other: Map::new(),
        }
    }
}

/// [`UpdateSettings`] as the file has it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatesInFile {
    #[serde(default)]
    channel: Channel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode: Option<UpdateMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    check: Option<bool>,
    #[serde(default = "on")]
    notifications: bool,
    #[serde(flatten)]
    other: Map<String, Value>,
}

fn on() -> bool {
    true
}

impl From<UpdatesInFile> for UpdateSettings {
    fn from(file: UpdatesInFile) -> Self {
        let mode = match (file.mode, file.check) {
            (_, Some(false)) => UpdateMode::Off,
            (Some(UpdateMode::Off), Some(true)) | (None, _) => UpdateMode::Auto,
            (Some(mode), _) => mode,
        };
        UpdateSettings {
            channel: file.channel,
            mode,
            notifications: file.notifications,
            other: file.other,
        }
    }
}

impl From<UpdateSettings> for UpdatesInFile {
    fn from(s: UpdateSettings) -> Self {
        UpdatesInFile {
            channel: s.channel,
            mode: Some(s.mode),
            check: Some(s.mode.checks()),
            notifications: s.notifications,
            other: s.other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistorySettings {
    /// Days of per-minute history kept on disk.
    pub keep_days: u32,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for HistorySettings {
    fn default() -> Self {
        HistorySettings {
            keep_days: 7,
            other: Map::new(),
        }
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
    #[serde(flatten)]
    pub other: Map<String, Value>,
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

/// The settings as loaded, with the reason they could not be read (D66).
///
/// A file that cannot be read changes nothing: Traybay runs on the last good
/// copy (`settings.last-good.json`, the file as it last read or was saved),
/// and with no such copy it holds: no change to the sign-in entry and no app
/// started on its own. Either way nothing is saved until the file reads.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The settings in use: the file's, the last good copy's, or the defaults.
    pub settings: Settings,
    /// Why the file could not be read (a parse error names its line), or
    /// `None` when it was read or is missing.
    pub error: Option<String>,
    /// With an error: the settings in use are the last good copy's. Without
    /// one they are the defaults, and the host holds (`Loaded::holds`).
    pub last_good: bool,
    pub path: PathBuf,
    /// The file's text as last read or saved, to notice a hand edit.
    seen: Option<String>,
}

impl Loaded {
    /// The file cannot be read and there is no last good copy: the settings
    /// in use are the defaults, which must not be acted on. The host leaves
    /// the sign-in entry as it is and starts no app on its own.
    pub fn holds(&self) -> bool {
        self.error.is_some() && !self.last_good
    }

    /// What the user is told while the file cannot be read: the error, then
    /// what Traybay does about it.
    pub fn message(&self) -> Option<String> {
        let error = self.error.as_ref()?;
        let doing = if self.last_good {
            "running on the last good copy of it"
        } else {
            "start at sign-in is left as it is and no app starts on its own"
        };
        Some(format!(
            "{error}; {doing}, and nothing is saved until it is fixed and reloaded"
        ))
    }

    /// Whether the file on disk is not what was last read or saved here: a
    /// hand edit, which a save must not undo.
    pub fn changed_on_disk(&self) -> bool {
        let now = match std::fs::read_to_string(&self.path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            // Unreadable now: let the save try and say why it failed.
            Err(_) => return false,
        };
        now != self.seen
    }

    /// Saves the settings, unless the file could not be read; the last good
    /// copy follows.
    pub fn save(&mut self) -> io::Result<()> {
        if let Some(error) = &self.error {
            return Err(io::Error::other(format!(
                "not saved: {} has an error ({error}); fix it and reload",
                self.path.display()
            )));
        }
        let text = render(&self.settings)?;
        write_atomic(&self.path, text.as_bytes())?;
        self.seen = Some(text);
        self.keep_last_good()
    }

    /// Makes the last good copy the file as it now reads. Called by the host
    /// after a load without an error; a load itself never writes.
    pub fn keep_last_good(&self) -> io::Result<()> {
        let Some(text) = self.seen.as_ref().filter(|_| self.error.is_none()) else {
            return Ok(());
        };
        let copy = last_good_path(&self.path);
        if std::fs::read_to_string(&copy).is_ok_and(|old| old == *text) {
            return Ok(());
        }
        write_atomic(&copy, text.as_bytes())
    }
}

/// The last good copy of a settings file: `settings.last-good.json` next to
/// `settings.json`.
pub fn last_good_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("settings");
    path.with_file_name(format!("{stem}.last-good.json"))
}

/// Reads settings text. The type is read straight from the text, so an error
/// in a value names its line too, not only a syntax error.
fn parse(text: &str) -> Result<Settings, String> {
    let settings: Settings = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| e.to_string())?;
    if settings.schema_version > SCHEMA_VERSION {
        return Err(format!(
            "schemaVersion {} is newer than this Traybay reads ({SCHEMA_VERSION})",
            settings.schema_version
        ));
    }
    Ok(settings)
}

/// Reads the settings file; a missing file is the defaults. A file that
/// cannot be read falls back to the last good copy. Nothing is written.
pub fn load(path: &Path) -> Loaded {
    let mut loaded = Loaded {
        settings: Settings::default(),
        error: None,
        last_good: false,
        path: path.to_path_buf(),
        seen: None,
    };
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return loaded,
        Err(e) => loaded.error = Some(e.to_string()),
        Ok(text) => {
            match parse(&text) {
                Ok(settings) => loaded.settings = settings,
                Err(e) => loaded.error = Some(e),
            }
            loaded.seen = Some(text);
        }
    }
    if loaded.error.is_some()
        && let Some(settings) = std::fs::read_to_string(last_good_path(path))
            .ok()
            .and_then(|text| parse(&text).ok())
    {
        loaded.settings = settings;
        loaded.last_good = true;
    }
    loaded
}

fn render(settings: &Settings) -> io::Result<String> {
    let mut text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    text.push('\n');
    Ok(text)
}

pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    write_atomic(path, render(settings)?.as_bytes())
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
        settings.updates.mode = UpdateMode::Off;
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
        let mut loaded = load(&path);
        assert!(loaded.error.is_some());
        assert!(loaded.holds(), "no last good copy");
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.save().is_err());
        loaded.keep_last_good().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
        assert!(!last_good_path(&path).exists());
    }

    /// Every way a file can fail to read names what is wrong, and a wrong
    /// value names its line as a syntax error does.
    #[test]
    fn a_file_that_cannot_be_read_says_why_with_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for (text, says) in [
            (
                "{\n  \"schemaVersion\": 1\n  \"compact\": true\n}",
                "line 3",
            ),
            (
                "{\n  \"schemaVersion\": 1,\n  \"history\": { \"keepDays\": -1 }\n}",
                "line 3",
            ),
            ("{\n  \"notifications\": \"yes\"\n}", "line 2"),
            ("{ \"schemaVersion\": 2 }", "schemaVersion 2 is newer"),
        ] {
            std::fs::write(&path, text).unwrap();
            let loaded = load(&path);
            let error = loaded.error.clone().unwrap_or_default();
            assert!(error.contains(says), "{text}: {error}");
            let message = loaded.message().unwrap();
            assert!(message.starts_with(&error), "{message}");
            assert!(message.contains("no app starts on its own"), "{message}");
        }
    }

    /// The last good copy is the file as it last read or was saved; a file
    /// that cannot be read runs on it, and a save stays refused.
    #[test]
    fn a_broken_file_runs_on_the_last_good_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let copy = last_good_path(&path);
        assert_eq!(copy, dir.path().join("settings.last-good.json"));
        let good = "{ \"schemaVersion\": 1, \"startup\": { \"launchAtSignIn\": true } }";
        std::fs::write(&path, good).unwrap();
        let mut loaded = load(&path);
        assert_eq!(loaded.error, None);
        assert!(!copy.exists(), "a load writes nothing");
        loaded.keep_last_good().unwrap();
        assert_eq!(
            std::fs::read_to_string(&copy).unwrap(),
            good,
            "byte for byte"
        );

        // A save moves the copy along.
        loaded.settings.notifications = false;
        loaded.save().unwrap();
        assert_eq!(
            std::fs::read_to_string(&copy).unwrap(),
            std::fs::read_to_string(&path).unwrap()
        );

        std::fs::write(&path, "{ \"schemaVersion\": 1, oops }").unwrap();
        let mut broken = load(&path);
        assert!(broken.error.is_some());
        assert!(broken.last_good && !broken.holds());
        assert!(broken.settings.startup.launch_at_sign_in);
        assert!(!broken.settings.notifications);
        assert!(broken.message().unwrap().contains("last good copy"));
        assert!(broken.save().is_err());
        broken.keep_last_good().unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ \"schemaVersion\": 1, oops }"
        );
        assert!(
            std::fs::read_to_string(&copy)
                .unwrap()
                .contains("\"notifications\": false"),
            "the copy is not touched"
        );

        // A copy that does not read either: hold.
        std::fs::write(&copy, "{ \"schemaVersion\": 9 }").unwrap();
        assert!(load(&path).holds());
    }

    /// A hand edit is noticed: the file differs from what was read or saved.
    #[test]
    fn a_hand_edit_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut loaded = load(&path);
        assert!(!loaded.changed_on_disk(), "missing, still missing");
        loaded.save().unwrap();
        assert!(!loaded.changed_on_disk(), "as saved");
        std::fs::write(&path, "{ \"notifications\": false }").unwrap();
        assert!(loaded.changed_on_disk());
        let again = load(&path);
        assert!(!again.changed_on_disk());
        std::fs::remove_file(&path).unwrap();
        assert!(again.changed_on_disk(), "deleted by hand");
    }

    /// The Updates choice (D72) and the old `check` switch: an existing
    /// file's `check: false` is Off and `true` Install automatically; a save
    /// writes the choice and, for an older version, `check` to match.
    #[test]
    fn the_old_check_switch_becomes_the_updates_choice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let read = |updates: &str| {
            std::fs::write(
                &path,
                format!(r#"{{ "schemaVersion": 1, "updates": {updates} }}"#),
            )
            .unwrap();
            let loaded = load(&path);
            assert_eq!(loaded.error, None, "{updates}");
            loaded.settings.updates
        };
        assert_eq!(read(r#"{ "check": false }"#).mode, UpdateMode::Off);
        assert_eq!(read(r#"{ "check": true }"#).mode, UpdateMode::Auto);
        assert_eq!(read("{}").mode, UpdateMode::Auto);
        assert_eq!(Settings::default().updates.mode, UpdateMode::Auto);
        assert_eq!(read(r#"{ "mode": "ask" }"#).mode, UpdateMode::Ask);
        assert_eq!(
            read(r#"{ "mode": "ask", "check": true }"#).mode,
            UpdateMode::Ask
        );
        // An older version turned the checks off, or on again, after this
        // one wrote the choice: its switch wins.
        assert_eq!(
            read(r#"{ "mode": "auto", "check": false }"#).mode,
            UpdateMode::Off
        );
        assert_eq!(
            read(r#"{ "mode": "off", "check": true }"#).mode,
            UpdateMode::Auto
        );
        // Update notifications are on unless the file says otherwise.
        assert!(read("{}").notifications);
        assert!(Settings::default().updates.notifications);
        assert!(!read(r#"{ "notifications": false }"#).notifications);

        // A save writes the choice, the old switch to match and what this
        // version does not know.
        for (mode, check) in [
            (UpdateMode::Auto, true),
            (UpdateMode::Ask, true),
            (UpdateMode::Off, false),
        ] {
            std::fs::write(
                &path,
                r#"{ "schemaVersion": 1, "updates": { "check": true, "later": 5 } }"#,
            )
            .unwrap();
            let mut loaded = load(&path);
            loaded.settings.updates.mode = mode;
            loaded.settings.updates.notifications = false;
            loaded.save().unwrap();
            let written: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(written["updates"]["mode"], mode.name(), "{mode:?}");
            assert_eq!(written["updates"]["check"], check, "{mode:?}");
            assert_eq!(written["updates"]["notifications"], false);
            assert_eq!(written["updates"]["later"], 5);
            assert_eq!(written["updates"]["channel"], "stable");
            assert_eq!(load(&path).settings, loaded.settings);
        }

        // A choice this version does not know is an error that names its
        // line, as any wrong value (D66).
        std::fs::write(
            &path,
            "{ \"schemaVersion\": 1,\n  \"updates\": { \"mode\": \"sometimes\" } }",
        )
        .unwrap();
        let loaded = load(&path);
        let error = loaded.error.unwrap();
        assert!(
            error.contains("sometimes") && error.contains("line 2"),
            "{error}"
        );
        assert_eq!(UpdateMode::from_name("ask"), Some(UpdateMode::Ask));
        assert_eq!(UpdateMode::from_name("never"), None);
    }

    /// Keys this version does not know are kept in every section, so a
    /// later version's choice survives a save here.
    #[test]
    fn unknown_keys_are_kept_in_every_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{ "schemaVersion": 1,
                 "startup": { "launchAtSignIn": true, "delaySeconds": 30 },
                 "updates": { "check": false, "autoInstall": true },
                 "history": { "keepDays": 3, "folder": "D:\\history" },
                 "apps": { "a": { "budget": { "warnMb": 900, "gpuWarnMb": 500 } } } }"#,
        )
        .unwrap();
        let mut loaded = load(&path);
        assert_eq!(loaded.error, None);
        loaded.settings.notifications = false;
        loaded.settings.app_mut("a").set_memory_warning(None);
        loaded.save().unwrap();
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["startup"]["delaySeconds"], 30);
        assert_eq!(written["startup"]["launchAtSignIn"], true);
        assert_eq!(written["updates"]["autoInstall"], true);
        assert_eq!(written["updates"]["check"], false);
        assert_eq!(written["history"]["folder"], "D:\\history");
        assert_eq!(written["history"]["keepDays"], 3);
        assert_eq!(written["apps"]["a"]["budget"]["gpuWarnMb"], 500);
        assert!(written["apps"]["a"]["budget"].get("warnMb").is_none());
        assert_eq!(load(&path).settings, loaded.settings);
    }
}
