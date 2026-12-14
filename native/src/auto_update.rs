//! Install automatically (D72): an update found by a check is downloaded and
//! verified in the background and kept ready in Traybay's own folder, then
//! installed the next time Traybay starts, silently and before its window or
//! host does anything. Never while Traybay runs, so nothing takes the focus
//! (the owner plays full-screen games).
//!
//! What lives in `<home>/update/`:
//!
//! - `Traybay_<v>_x64-setup.exe` and `staged.json` (its version, channel and
//!   signature): the update kept ready. Outside the system's temp folder, so
//!   `n8-update`'s cleanup of old downloads never takes it.
//! - `installing`: the version a start handed to its setup. The next start
//!   reads it: at that version, the install worked; still older, it failed.
//! - `failed`: the version an install at start did not install. It is never
//!   tried again by itself, only by a click; a newer version is.
//! - `notified`: the last version the "is ready" toast named, so it is shown
//!   once.
//! - `last-version`: the version that ran last, so the first start of a new
//!   one says "Traybay updated to <v>." once.
//!
//! The kept setup is checked again at start against the key built in, read
//! through a handle no other program may write through, and started while
//! that handle is held, so the bytes checked are the bytes Windows runs (as
//! `n8-update` does for a fresh download). A setup that fails the check is
//! removed and never run. The setup runs with `/S /UPDATE /R /ARGS <this
//! launch's arguments>`: no window at all, and `/R` starts Traybay again with
//! the same arguments, as a click's `/P` install does.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};

use n8_update::{Limits, Release};
use tracing::{info, warn};
use traybay_core::PRODUCT_NAME;
use traybay_core::folders::Folders;
use traybay_core::settings::{Channel, UpdateMode, UpdateSettings};

/// The folder of the update kept ready, in Traybay's home.
pub const DIR: &str = "update";
const RECORD: &str = "staged.json";
const ATTEMPT: &str = "installing";
const FAILED: &str = "failed";
const NOTIFIED: &str = "notified";
const LAST_VERSION: &str = "last-version";
/// The setup is a few MB; anything near this is not Traybay.
const MAX_SETUP_BYTES: u64 = 128 * 1024 * 1024;

pub fn dir(folders: &Folders) -> PathBuf {
    folders.base().join(DIR)
}

/// The update kept ready, as `staged.json` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub version: String,
    pub channel: Channel,
    /// The `.sig` file's content, as the feed gave it.
    pub signature: String,
    /// The setup's file name in the folder.
    pub file: String,
}

/// The name a kept setup has: nothing else is ever started from the folder.
pub fn setup_name(version: &str) -> String {
    format!("Traybay_{version}_x64-setup.exe")
}

fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "stable",
        Channel::Beta => "beta",
    }
}

/// Downloads `feeds`' newer release, checks its signature against
/// `public_key` and keeps it ready in `dir` for `channel`. Returns the
/// version kept ready, or `None` when no newer version is out, or it is
/// `skip` (the version an install at start did not install). Runs on a
/// worker thread.
pub fn stage(
    dir: &Path,
    feeds: &[String],
    channel: Channel,
    public_key: &str,
    limits: &Limits,
    skip: Option<&str>,
) -> Result<Option<String>, String> {
    let current = traybay_core::VERSION;
    let Some(release) = crate::update::find(feeds, current, limits).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let version = release.version.to_string();
    if skip == Some(version.as_str()) {
        info!(
            "{PRODUCT_NAME} {version} did not install at start; it is not made ready again (Install now still installs it)"
        );
        return Ok(None);
    }
    if let Some(record) = read_record(dir)
        && record.version == version
        && record.channel == channel
        && dir.join(&record.file).is_file()
    {
        return Ok(Some(version));
    }
    keep(dir, &release, channel, public_key, limits)?;
    Ok(Some(version))
}

/// Downloads `release` (into a temporary folder of its own), checks it as an
/// install would, and copies the checked bytes into `dir` with its record.
fn keep(
    dir: &Path,
    release: &Release,
    channel: Channel,
    public_key: &str,
    limits: &Limits,
) -> Result<(), String> {
    let current = traybay_core::VERSION;
    let version = release.version.to_string();
    let name = setup_name(&version);
    info!(
        "Downloading {PRODUCT_NAME} {version} from {} to install at the next start",
        release.url
    );
    let file =
        n8_update::download(&release.url, limits, &name, |_| {}).map_err(|e| e.to_string())?;
    let verified = file
        .verify(release, &crate::update::trust(public_key))
        .map_err(|e| e.to_string())?;
    // What an install refuses is never kept: not a setup, or not newer.
    let installer = n8_update::Installer::nsis(verified, n8_update::InstallMode::Quiet, current)
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Any update kept before goes first, so the record never names a file
    // that is being replaced.
    discard(dir);
    let part = dir.join(format!("{name}.part"));
    let target = dir.join(&name);
    std::fs::copy(installer.path(), &part)
        .and_then(|_| std::fs::rename(&part, &target))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", target.display())
        })?;
    // The temporary download goes on this worker, not later on the UI
    // thread (it can wait seconds for a virus scanner).
    drop(installer);
    let record = serde_json::json!({
        "version": version,
        "channel": channel_name(channel),
        "signature": release.signature,
        "file": name,
    });
    let text = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    traybay_core::util::write_atomic(&dir.join(RECORD), text.as_bytes())
        .map_err(|e| format!("{}: {e}", dir.join(RECORD).display()))?;
    info!(
        "{PRODUCT_NAME} {version} verified and kept ready in {}",
        dir.display()
    );
    Ok(())
}

/// What a start found in the folder (`prepare_at_start`).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// This is the first start of this version after an older one ran:
    /// "Traybay updated to <v>." once.
    pub updated_to: Option<String>,
    /// An install at start did not install this version, which is newer than
    /// this one: the window says so, and it is never tried again by itself.
    pub auto_failed: Option<String>,
    /// A kept setup failed its check and was removed, with why.
    pub refused: Option<String>,
}

/// A kept setup checked and held, ready to start.
#[derive(Debug)]
pub struct Prepared {
    pub version: String,
    path: PathBuf,
    /// Held from the check to the start (see the module docs).
    _held: File,
    parameters: OsString,
}

impl Prepared {
    /// The setup's arguments, for the log and the tests.
    pub fn parameters(&self) -> String {
        self.parameters.to_string_lossy().into_owned()
    }
}

/// What the start does.
#[derive(Debug)]
pub enum AtStart {
    /// Start normally.
    Normal(Report),
    /// Install the kept update first.
    Install(Prepared, Report),
}

/// Reads the folder at start, before anything else runs: says whether the
/// last install worked, and returns the kept update to install when the
/// setting is Install automatically, the settings file reads (D66: `holds`
/// is false), it is for this channel, newer than `current`, not the version
/// that failed, and its setup passes the check against `public_key`.
pub fn prepare_at_start(
    dir: &Path,
    current: &str,
    updates: &UpdateSettings,
    holds: bool,
    public_key: &str,
    restart: Vec<OsString>,
) -> AtStart {
    let mut report = Report::default();
    // The version that ran before: a newer one now is said once.
    let before = read_line(&dir.join(LAST_VERSION));
    if let Some(before) = &before
        && newer_than(current, before)
    {
        info!("{PRODUCT_NAME} was updated from {before} to {current}");
        report.updated_to = Some(current.to_string());
    }
    if before.as_deref() != Some(current)
        && let Err(e) = traybay_core::util::write_atomic(
            &dir.join(LAST_VERSION),
            format!("{current}\n").as_bytes(),
        )
    {
        warn!("The version that ran could not be recorded: {e}");
    }
    // An install at start that came back to this version: it failed.
    if let Some(tried) = read_line(&dir.join(ATTEMPT)) {
        let _ = std::fs::remove_file(dir.join(ATTEMPT));
        if newer_than(&tried, current) {
            warn!(
                "The update to {tried} did not install; {PRODUCT_NAME} {current} started again and does not try {tried} again by itself"
            );
            if let Err(e) =
                traybay_core::util::write_atomic(&dir.join(FAILED), format!("{tried}\n").as_bytes())
            {
                warn!("The failed update could not be recorded: {e}");
            }
        } else {
            info!("The update to {tried} installed at start");
        }
        discard(dir);
    }
    report.auto_failed = failed_version(dir, current);
    let Some(record) = read_record(dir) else {
        // A setup or a part left without a record.
        discard(dir);
        return AtStart::Normal(report);
    };
    if holds {
        info!(
            "{PRODUCT_NAME} {} stays ready: the settings file cannot be read, so nothing is installed",
            record.version
        );
        return AtStart::Normal(report);
    }
    let why_not = if updates.mode != UpdateMode::Auto {
        Some("the update choice is not Install automatically")
    } else if record.channel != updates.channel {
        Some("it is for the other channel")
    } else if !newer_than(&record.version, current) {
        Some("it is not newer")
    } else if report.auto_failed.as_deref() == Some(record.version.as_str()) {
        Some("it did not install before")
    } else {
        None
    };
    if let Some(why) = why_not {
        info!(
            "{PRODUCT_NAME} {} kept ready is dropped: {why}",
            record.version
        );
        discard(dir);
        return AtStart::Normal(report);
    }
    match check(dir, &record, current, public_key, restart) {
        Ok(prepared) => AtStart::Install(prepared, report),
        Err(e) => {
            warn!(
                "{PRODUCT_NAME} {} kept ready failed its check and is removed, never run: {e}",
                record.version
            );
            discard(dir);
            report.refused = Some(e);
            AtStart::Normal(report)
        }
    }
}

/// Whether `a` is a newer version than `b`; unreadable is not newer.
fn newer_than(a: &str, b: &str) -> bool {
    match (n8_update::parse_version(a), n8_update::parse_version(b)) {
        (Ok(a), Ok(b)) => n8_update::is_newer(&a, &b),
        _ => false,
    }
}

/// The first line of a small file, trimmed; `None` when missing or empty.
fn read_line(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Opens the kept setup so no other program can write, rename or delete it
/// until it is closed (Windows), reads it through that handle and checks it
/// against `public_key` as an install does.
fn check(
    dir: &Path,
    record: &Record,
    current: &str,
    public_key: &str,
    restart: Vec<OsString>,
) -> Result<Prepared, String> {
    if record.file != setup_name(&record.version) {
        return Err(format!("the record names {:?}", record.file));
    }
    let path = dir.join(&record.file);
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        // FILE_SHARE_READ: others may read and start it, never change it.
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0x1);
    }
    let mut held = options
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut held, MAX_SETUP_BYTES + 1),
        &mut bytes,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_SETUP_BYTES || !bytes.starts_with(b"MZ") {
        return Err("it is not a setup".into());
    }
    let verified = n8_update::verify(
        &bytes,
        &record.signature,
        public_key,
        &record.version,
        n8_update::SignedVersion::Required,
    )
    .map_err(|e| e.to_string())?;
    // `Required` made the signed version the recorded one; it must be newer.
    if !newer_than(&record.version, current) {
        return Err(format!("{} is not newer than {current}", record.version));
    }
    info!(
        "{PRODUCT_NAME} {} kept ready verified: {}",
        record.version,
        verified.trusted_comment.replace('\t', " ")
    );
    Ok(Prepared {
        version: record.version.clone(),
        path,
        _held: held,
        parameters: quiet_parameters(&restart),
    })
}

/// `/S /UPDATE /R /ARGS <arguments>`: no window, keep the user's choices,
/// start Traybay again with these arguments, quoted as `n8-update` quotes
/// them for a click's install.
fn quiet_parameters(restart: &[OsString]) -> OsString {
    let mut wide: Vec<u16> = "/S /UPDATE /R /ARGS".encode_utf16().collect();
    for arg in restart {
        wide.push(u16::from(b' '));
        wide.extend(n8_update::escape_nsis_arg(&os_wide(arg)));
    }
    from_wide(&wide)
}

#[cfg(windows)]
fn os_wide(s: &OsString) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().collect()
}

#[cfg(not(windows))]
fn os_wide(s: &OsString) -> Vec<u16> {
    s.to_string_lossy().encode_utf16().collect()
}

#[cfg(windows)]
fn from_wide(wide: &[u16]) -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(wide)
}

#[cfg(not(windows))]
fn from_wide(wide: &[u16]) -> OsString {
    String::from_utf16_lossy(wide).into()
}

/// The start's part, in `main` before safe mode and the host: installs the
/// kept update when there is one to install (the process then exits for its
/// setup), else returns what the start found and whether Update
/// notifications is on.
pub fn at_start(folders: &Folders) -> (Report, bool) {
    let loaded = traybay_core::settings::load(&folders.settings_file);
    let updates = loaded.settings.updates.clone();
    let dir = dir(folders);
    let at_start = prepare_at_start(
        &dir,
        traybay_core::VERSION,
        &updates,
        loaded.holds(),
        crate::update::PUBLIC_KEY,
        crate::update::restart_args(std::env::args_os().skip(1)),
    );
    match at_start {
        AtStart::Normal(report) => (report, updates.notifications),
        AtStart::Install(prepared, mut report) => {
            let version = prepared.version.clone();
            info!("Installing {PRODUCT_NAME} {version} before starting (Install automatically)");
            match launch(&dir, prepared) {
                Ok(()) => {
                    info!("{PRODUCT_NAME} exits for the update's setup (installed at start)");
                    crate::exit_now(0)
                }
                Err(e) => {
                    warn!(
                        "The update to {version} did not start ({e}); {PRODUCT_NAME} starts as it is and does not try {version} again by itself"
                    );
                    report.auto_failed = Some(version);
                    (report, updates.notifications)
                }
            }
        }
    }
}

/// Starts the setup, silently. On success this copy must exit at once; the
/// setup starts Traybay again. On failure nothing was started: the version
/// is recorded as failed and the kept setup removed.
pub fn launch(dir: &Path, prepared: Prepared) -> Result<(), String> {
    // Written first: if this process ends right after the setup starts, the
    // next start still knows what was tried.
    let attempt = dir.join(ATTEMPT);
    traybay_core::util::write_atomic(&attempt, format!("{}\n", prepared.version).as_bytes())
        .map_err(|e| format!("{}: {e}", attempt.display()))?;
    info!(
        "Starting the setup: \"{}\" {}",
        prepared.path.display(),
        prepared.parameters()
    );
    // Started while the file is still held (`prepared` lives to the end of
    // this function), so the bytes checked are the bytes Windows runs.
    let started = start(&prepared);
    if let Err(e) = &started {
        let _ = std::fs::remove_file(&attempt);
        if let Err(w) = traybay_core::util::write_atomic(
            &dir.join(FAILED),
            format!("{}\n", prepared.version).as_bytes(),
        ) {
            warn!("The failed update could not be recorded: {w}");
        }
        drop(prepared);
        discard(dir);
        return Err(e.clone());
    }
    Ok(())
}

#[cfg(windows)]
fn start(prepared: &Prepared) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(&prepared.path)
        .raw_arg(&prepared.parameters)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("the setup did not start: {e}"))
}

#[cfg(not(windows))]
fn start(_: &Prepared) -> Result<(), String> {
    Err("a setup starts on Windows only".into())
}

/// Removes the kept update, if any: its record, then every setup and part
/// in the folder. A setup still running (its own file in use) is left for
/// the next time.
pub fn discard(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(RECORD));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("Traybay_")
            && (name.ends_with("-setup.exe") || name.ends_with("-setup.exe.part"))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The version that failed at start and is still newer than `current`.
/// Once `current` has reached it (a click installed it), the record goes.
pub fn failed_version(dir: &Path, current: &str) -> Option<String> {
    let failed = read_line(&dir.join(FAILED))?;
    if newer_than(&failed, current) {
        Some(failed)
    } else {
        let _ = std::fs::remove_file(dir.join(FAILED));
        None
    }
}

/// The record of the kept update, if it reads.
pub fn read_record(dir: &Path) -> Option<Record> {
    let text = std::fs::read_to_string(dir.join(RECORD)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let text = |key: &str| value.get(key)?.as_str().map(str::to_string);
    Some(Record {
        version: text("version")?,
        channel: match text("channel")?.as_str() {
            "stable" => Channel::Stable,
            "beta" => Channel::Beta,
            _ => return None,
        },
        signature: text("signature")?,
        file: text("file")?,
    })
}

/// Whether the "is ready" toast for `version` is still to show; records it
/// as shown.
pub fn first_notice(dir: &Path, version: &str) -> bool {
    let path = dir.join(NOTIFIED);
    if read_line(&path).as_deref() == Some(version) {
        return false;
    }
    if let Err(e) = traybay_core::util::write_atomic(&path, format!("{version}\n").as_bytes()) {
        warn!("The update notice could not be recorded: {e}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::test_feed::{Key, newer, serve, setup_bytes};

    const CURRENT: &str = traybay_core::VERSION;

    fn auto() -> UpdateSettings {
        UpdateSettings::default()
    }

    fn with_mode(mode: UpdateMode) -> UpdateSettings {
        UpdateSettings {
            mode,
            ..UpdateSettings::default()
        }
    }

    /// A feed with a newer version signed by `key`.
    fn newer_feed(key: &Key) -> (String, String) {
        let setup = setup_bytes();
        let version = newer();
        let signature = key.sign(&setup, "Traybay_x64-setup.exe", Some(&version));
        (serve(&version, &signature, setup), version)
    }

    fn staged_once(dir: &Path, key: &Key) -> String {
        let (feed, version) = newer_feed(key);
        let got = stage(
            dir,
            &[feed],
            Channel::Stable,
            &key.public,
            &crate::update::limits(),
            None,
        )
        .unwrap();
        assert_eq!(got.as_deref(), Some(version.as_str()));
        version
    }

    fn start(dir: &Path, updates: &UpdateSettings, key: &Key) -> AtStart {
        prepare_at_start(
            dir,
            CURRENT,
            updates,
            false,
            &key.public,
            vec!["--autostart".into()],
        )
    }

    #[test]
    fn a_check_keeps_the_update_ready_in_the_home() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        let version = staged_once(&dir, &key);
        let setup = dir.join(setup_name(&version));
        assert_eq!(std::fs::read(&setup).unwrap(), setup_bytes());
        let record = read_record(&dir).unwrap();
        assert_eq!(record.version, version);
        assert_eq!(record.channel, Channel::Stable);
        assert_eq!(record.file, setup_name(&version));
        // Nothing of the download is left in the folder but the setup and
        // its record.
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, [setup_name(&version), RECORD.to_string()]);
    }

    #[test]
    fn a_refused_or_skipped_update_is_not_kept() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        let other = Key::new();
        let (feed, version) = newer_feed(&other);
        let limits = crate::update::limits();
        let error = stage(&dir, &[feed], Channel::Stable, &key.public, &limits, None);
        assert!(error.is_err(), "{error:?}");
        assert!(read_record(&dir).is_none());
        // The version that failed at start is never made ready again by
        // itself.
        let (feed, version2) = newer_feed(&key);
        assert_eq!(version, version2);
        let skipped = stage(
            &dir,
            &[feed],
            Channel::Stable,
            &key.public,
            &limits,
            Some(&version),
        );
        assert_eq!(skipped, Ok(None));
        assert!(read_record(&dir).is_none());
    }

    #[test]
    fn the_next_start_installs_the_kept_update_silently() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        let version = staged_once(&dir, &key);
        match start(&dir, &auto(), &key) {
            AtStart::Install(prepared, report) => {
                assert_eq!(prepared.version, version);
                assert_eq!(prepared.parameters(), "/S /UPDATE /R /ARGS --autostart");
                assert_eq!(report, Report::default());
                // Off Windows no setup starts: that is a failed install,
                // which records the version and drops the setup.
                if !cfg!(windows) {
                    assert!(launch(&dir, prepared).is_err());
                    assert_eq!(failed_version(&dir, CURRENT), Some(version.clone()));
                    assert!(read_record(&dir).is_none());
                    assert!(!dir.join(setup_name(&version)).exists());
                    assert!(!dir.join(ATTEMPT).exists());
                }
            }
            AtStart::Normal(report) => panic!("{report:?}"),
        }
    }

    #[test]
    fn only_install_automatically_installs_at_start() {
        let key = Key::new();
        for mode in [UpdateMode::Ask, UpdateMode::Off] {
            let home = tempfile::tempdir().unwrap();
            let dir = home.path().join(DIR);
            let version = staged_once(&dir, &key);
            assert!(
                matches!(start(&dir, &with_mode(mode), &key), AtStart::Normal(_)),
                "{mode:?}"
            );
            assert!(read_record(&dir).is_none(), "{mode:?}: dropped");
            assert!(!dir.join(setup_name(&version)).exists(), "{mode:?}");
        }
        // Another channel's update is dropped too.
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        staged_once(&dir, &key);
        let beta = UpdateSettings {
            channel: Channel::Beta,
            ..auto()
        };
        assert!(matches!(start(&dir, &beta, &key), AtStart::Normal(_)));
        assert!(read_record(&dir).is_none());
        // A settings file that cannot be read changes nothing (D66): no
        // install, and the update stays ready for a start that reads it.
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        staged_once(&dir, &key);
        let held = prepare_at_start(&dir, CURRENT, &auto(), true, &key.public, vec![]);
        assert!(matches!(held, AtStart::Normal(_)));
        assert!(read_record(&dir).is_some());
    }

    #[test]
    fn a_kept_setup_that_fails_its_check_is_removed_and_never_run() {
        let key = Key::new();
        // Changed on disk after it was kept.
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let version = staged_once(&dir, &key);
        let path = dir.join(setup_name(&version));
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[100] ^= 1;
        std::fs::write(&path, bytes).unwrap();
        match start(&dir, &auto(), &key) {
            AtStart::Normal(report) => {
                assert!(report.refused.is_some(), "{report:?}");
                assert_eq!(report.auto_failed, None);
            }
            AtStart::Install(..) => panic!("a changed setup was going to run"),
        }
        assert!(read_record(&dir).is_none());
        assert!(!path.exists());
        // Kept with a key this build does not trust.
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        staged_once(&dir, &Key::new());
        assert!(matches!(start(&dir, &auto(), &key), AtStart::Normal(r) if r.refused.is_some()));
        // A record that names a file outside the folder.
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let version = staged_once(&dir, &key);
        let text = std::fs::read_to_string(dir.join(RECORD)).unwrap();
        std::fs::write(
            dir.join(RECORD),
            text.replace(&setup_name(&version), "../evil.exe"),
        )
        .unwrap();
        assert!(matches!(start(&dir, &auto(), &key), AtStart::Normal(_)));
        assert!(read_record(&dir).is_none());
    }

    #[test]
    fn the_start_after_a_failed_install_keeps_the_old_version_and_never_retries() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        let version = staged_once(&dir, &key);
        // The setup was handed the update, and this version started again:
        // the install failed.
        std::fs::write(dir.join(ATTEMPT), format!("{version}\n")).unwrap();
        match start(&dir, &auto(), &key) {
            AtStart::Normal(report) => {
                assert_eq!(report.auto_failed.as_deref(), Some(version.as_str()))
            }
            AtStart::Install(..) => panic!("the failed version was tried again"),
        }
        assert!(!dir.join(ATTEMPT).exists());
        assert!(read_record(&dir).is_none());
        assert_eq!(failed_version(&dir, CURRENT), Some(version.clone()));
        // Every later start says so, and installs nothing.
        assert!(matches!(
            start(&dir, &auto(), &key),
            AtStart::Normal(Report { auto_failed: Some(v), .. }) if v == version
        ));
        // A later check does not make it ready again.
        let (feed, _) = newer_feed(&key);
        let skip = failed_version(&dir, CURRENT);
        assert_eq!(
            stage(
                &dir,
                &[feed],
                Channel::Stable,
                &key.public,
                &crate::update::limits(),
                skip.as_deref()
            ),
            Ok(None)
        );
        // Once this version is that one or newer (a click installed it), the
        // failure is behind it.
        assert_eq!(failed_version(&dir, &version), None);
        assert!(!dir.join(FAILED).exists());
    }

    #[test]
    fn the_first_start_of_a_new_version_says_so_once() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        // A first install: nothing to say.
        let first = |current: &str| match prepare_at_start(
            &dir,
            current,
            &auto(),
            false,
            &key.public,
            vec![],
        ) {
            AtStart::Normal(report) => report,
            AtStart::Install(..) => panic!(),
        };
        assert_eq!(first("0.10.0").updated_to, None);
        assert_eq!(first("0.10.0").updated_to, None);
        // The new version's first start, after an install at start: the
        // attempt worked.
        std::fs::write(dir.join(ATTEMPT), "0.11.0\n").unwrap();
        let report = first("0.11.0");
        assert_eq!(report.updated_to.as_deref(), Some("0.11.0"));
        assert_eq!(report.auto_failed, None);
        assert!(!dir.join(ATTEMPT).exists());
        assert_eq!(first("0.11.0").updated_to, None, "once");
        // Installed by a click or by hand: said too.
        assert_eq!(first("0.12.0").updated_to.as_deref(), Some("0.12.0"));
        // Going back a version says nothing.
        assert_eq!(first("0.11.0").updated_to, None);
    }

    #[test]
    fn the_ready_toast_shows_once_per_version() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        assert!(first_notice(&dir, "0.11.0"));
        assert!(!first_notice(&dir, "0.11.0"));
        assert!(first_notice(&dir, "0.12.0"));
    }

    #[test]
    fn discard_removes_the_kept_update() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(DIR);
        let key = Key::new();
        let version = staged_once(&dir, &key);
        discard(&dir);
        assert!(read_record(&dir).is_none());
        assert!(!dir.join(setup_name(&version)).exists());
        discard(&dir);
        // A missing folder is nothing to discard.
        discard(&home.path().join("nowhere"));
    }
}
