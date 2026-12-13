//! Installing updates in the native shell, the way the Tauri app's updater
//! does (`app/src-tauri/src/updater.rs`, `tauri-plugin-updater` 2.14.1):
//! the channel's feed, the NSIS setup it names, its minisign signature
//! checked against the key built in, then the host stopped (so `host.lock`
//! and the lease are released; apps keep running) and the setup started with
//! `/P /UPDATE /R /ARGS <this launch's arguments>`. The mechanism is
//! `n8-update` (n8watkins/native-kit), shared with Scribe; this module is
//! Traybay's policy: which feed, which key, when, and safe mode
//! (docs/NATIVE-SWITCH.md, sections 1 and 2; D44).
//!
//! - **The feeds** are the channel's (`traybay_core::update::feed_urls`):
//!   `traybay-windows.json` or `traybay-beta-windows.json`, the first one
//!   that can be read deciding; a test names one of its own with
//!   `TRAYBAY_UPDATE_FEED` (D47). A copy in a home of its own installs only
//!   from such a feed ([`installs_enabled`]); without one, Install opens the
//!   release page and safe mode does nothing.
//! - **Safe mode:** a start counts as failed when the process ends before its
//!   event loop has run for [`HEALTHY_AFTER`] (a panic, an error exit, a
//!   crash). After [`SAFE_MODE_AFTER`] failed starts in a row, the next start
//!   checks the feed before anything else and installs a newer signed
//!   version, even with update checks off, at most once per version.
//! - **Test builds** (the `test-updates` feature) trust a throwaway key given
//!   at compile time, accept a feed on this computer over plain HTTP, and
//!   read two test switches: `--install-update` and
//!   `TRAYBAY_TEST_FAIL_STARTS`.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use n8_update::{Error, InstallMode, Installer, Limits, Release, SignedVersion, StartGuard, Trust};
use tracing::{debug, info, warn};
use traybay_core::PRODUCT_NAME;
use traybay_core::folders::Folders;
use traybay_core::host::Command;
use traybay_core::settings::Channel;
use traybay_core::update::{self as core_update, Install};

/// Traybay's updater key: the public half of `TAURI_SIGNING_PRIVATE_KEY`,
/// byte for byte the line in `native/updater-key.pub`, which App release
/// and Release candidate verify every signature against (a test keeps them
/// equal). Key ID 9502A66874EE16A3. Every installed copy
/// trusts only this key, so it must never change.
#[cfg_attr(
    feature = "test-updates",
    allow(dead_code, reason = "a test build trusts its throwaway key instead")
)]
pub const TRAYBAY_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDk1MDJBNjY4NzRFRTE2QTMKUldTakZ1NTBhS1lDbFVEVDJzR0s3d2hUWEFEaHpuNnZLNENUQ3F0OXQzSVRqOUhDc3lJTWdJS1UK";

/// The key this build trusts: Traybay's, or in a test build the throwaway
/// key CI made for it, fixed at compile time.
#[cfg(not(feature = "test-updates"))]
pub const PUBLIC_KEY: &str = TRAYBAY_KEY;
#[cfg(feature = "test-updates")]
pub const PUBLIC_KEY: &str = env!(
    "TRAYBAY_TEST_UPDATE_PUBKEY",
    "the test-updates feature needs TRAYBAY_TEST_UPDATE_PUBKEY (a throwaway public key) at compile time"
);

/// After this many failed starts in a row, the next one runs safe mode.
pub const SAFE_MODE_AFTER: u32 = 2;
/// A start that has run its event loop this long is healthy.
pub const HEALTHY_AFTER: Duration = Duration::from_secs(30);
/// The start counter, in the host's folder.
pub const STARTS_FILE: &str = "start-count";
/// The last version safe mode tried to install, in the host's folder.
pub const SAFE_MODE_MEMO: &str = "safe-mode-tried";
/// The setup is a few MB; anything near this is not Traybay.
const MAX_SETUP_BYTES: u64 = 128 * 1024 * 1024;
/// Download folders older than this were left by a run that exited
/// mid-download or by a setup that has long finished.
const STALE_DOWNLOADS: Duration = Duration::from_secs(24 * 60 * 60);

/// The arguments that never go to the copy the setup starts again: a
/// restart's wait for a process long gone, and the test switch that would
/// install again.
const NOT_RESTARTED: &[&str] = &["--install-update"];
const NOT_RESTARTED_WITH_VALUE: &[&str] = &["--restart-after"];

/// The feeds to install from for `channel`, in the order they are read: the
/// host's check reads the same ones (`traybay_core::update::feed_urls`).
fn install_feeds(channel: Channel) -> Vec<String> {
    core_update::feed_urls(channel)
}

/// Whether a copy with `folders` installs updates itself. The installed
/// copy (the real home) does; a copy in a home of its own (`TRAYBAY_HOME`,
/// tests, measuring) only when a test names its own feed
/// (`TRAYBAY_UPDATE_FEED`): it must never run a real signed setup over the
/// real install. Otherwise Install opens the release page.
pub fn installs_enabled(folders: &Folders) -> bool {
    installs_enabled_with(folders.isolated, feed_override().is_some())
}

fn installs_enabled_with(isolated: bool, test_feed: bool) -> bool {
    !isolated || test_feed
}

/// The feed a test names (`TRAYBAY_UPDATE_FEED`).
fn feed_override() -> Option<String> {
    std::env::var(core_update::FEED_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The rules every request follows.
pub fn limits() -> Limits {
    Limits {
        max_bytes: MAX_SETUP_BYTES,
        user_agent: format!("traybay/{}", traybay_core::VERSION),
        ..Limits::default()
    }
}

/// Safe mode's rules: it runs before Traybay shows anything, so it gives up
/// quickly on a slow or silent server and starts normally instead.
pub fn safe_mode_limits() -> Limits {
    Limits {
        connect: Duration::from_secs(10),
        stall: Duration::from_secs(20),
        total: Duration::from_secs(120),
        ..limits()
    }
}

/// What an update must prove: a signature by `public_key` that names the
/// version the feed announces (every release since 0.6.0 is signed with it:
/// `tauri build` adds `version:` to the trusted comment). No file name
/// prefix: the key signs Traybay's setups only, and their names differ
/// between the Tauri bundle (`Traybay_<v>_x64-setup.exe`) and the native one
/// (`Traybay_<v>_x64-setup.exe`).
pub fn trust(public_key: &str) -> Trust<'_> {
    Trust {
        public_key,
        signed_version: SignedVersion::Required,
        file_prefix: None,
    }
}

/// This launch's arguments for the copy the setup starts again, as the
/// plugin passes them, without [`NOT_RESTARTED`] and
/// [`NOT_RESTARTED_WITH_VALUE`] (with their value).
pub fn restart_args(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let text = arg.to_string_lossy();
        if NOT_RESTARTED_WITH_VALUE.contains(&text.as_ref()) {
            it.next();
        } else if !NOT_RESTARTED.contains(&text.as_ref()) {
            out.push(arg);
        }
    }
    out
}

/// The newer release the first readable feed of `feeds` names for this
/// computer, if any. A feed that cannot be reached, is missing or cannot be
/// read passes to the next (as the host's check and the Tauri updater do);
/// when none can be read, the last one's error stands.
pub fn find(feeds: &[String], current: &str, limits: &Limits) -> Result<Option<Release>, Error> {
    let target = n8_update::target().ok_or(Error::Unsupported)?;
    let mut last = Err(Error::Http("no update feed".into()));
    for feed in feeds {
        last = n8_update::check(feed, current, target, limits);
        match &last {
            Ok(_) => return last,
            // Traybay's feed answers 404 until the repository is renamed:
            // expected on every check, so not worth a line in the log.
            Err(e) if e.to_string().contains("404") => {
                debug!("The update feed {feed} is not there yet ({e})")
            }
            Err(e) => info!("The update feed {feed} cannot be used ({e})"),
        }
    }
    last
}

/// Downloads `release`'s setup, checks its signature against `public_key`
/// and that it installs a version newer than `current`, and returns it ready
/// to start in passive mode, restarted with `restart`. `progress` hears the
/// percentage whenever it changes (`None` while the size is unknown).
pub fn fetch_verified(
    release: &Release,
    current: &str,
    public_key: &str,
    limits: &Limits,
    restart: Vec<OsString>,
    mut progress: impl FnMut(Option<u8>),
) -> Result<Installer, Error> {
    info!(
        "Downloading {PRODUCT_NAME} {} from {}",
        release.version, release.url
    );
    let name = format!("Traybay_{}_x64-setup.exe", release.version);
    let mut shown = None;
    let file = n8_update::download(&release.url, limits, &name, |p| {
        let percent = core_update::percent(p.downloaded, p.total);
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    })?;
    let verified = file.verify(release, &trust(public_key))?;
    info!(
        "{PRODUCT_NAME} {} verified: {}",
        release.version,
        verified.verified().trusted_comment.replace('\t', " ")
    );
    Ok(Installer::nsis(verified, InstallMode::Passive, current)?.restart_with(restart))
}

/// Starts the setup (its signature is checked once more first); on success
/// this copy must exit at once. Safe mode calls it before any host started.
pub fn start_setup(installer: Installer) -> Result<(), Error> {
    info!(
        "Starting the setup: \"{}\" {}",
        installer.path().display(),
        installer.parameters()
    );
    installer.launch().map(|_| ())
}

// ---- installing on a click ------------------------------------------------

/// One install at a time.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// One install in progress. Dropped, it ends the install: `INSTALLING` is
/// cleared, and unless the install ended in a known way ([`Ticket::fail`],
/// [`Ticket::handed_off`]) the host hears that it failed, so a panic on the
/// worker never leaves "Installing" showing or blocks the next click.
#[derive(Debug)]
pub struct Ticket {
    host: Sender<Command>,
    armed: bool,
}

impl Ticket {
    fn report(&self, install: Install) {
        let _ = self.host.send(Command::UpdateInstall(install));
    }

    /// The install ended without a running setup: say why, to `host` when
    /// given (a host started again after a failed hand-off), else to the
    /// host it started with.
    pub fn fail(mut self, host: Option<Sender<Command>>, why: String) {
        warn!("The update was not installed: {why}");
        if let Some(host) = host {
            self.host = host;
        }
        self.report(Install::Failed(why));
        self.armed = false;
    }

    /// The setup runs; this copy exits now.
    pub fn handed_off(mut self) {
        self.armed = false;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if self.armed {
            warn!("The update stopped unexpectedly");
            self.report(Install::Failed("the update stopped unexpectedly".into()));
        }
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// Installs the newest update of `channel`, as a click does; see
/// [`install_from`].
pub fn install_on_click(
    channel: Channel,
    host: Sender<Command>,
    stop_host: impl FnOnce(Sender<()>) + Send + 'static,
    finished: impl FnOnce(Result<(), Error>, Ticket) + Send + 'static,
) {
    install_from(
        install_feeds(channel),
        PUBLIC_KEY.to_string(),
        restart_args(std::env::args_os().skip(1)),
        host,
        stop_host,
        finished,
    );
}

/// On a worker thread, reporting progress to `host`: reads `feeds` (see
/// [`find`]), downloads and verifies the setup against `public_key`, then asks the UI
/// thread to stop the host (`stop_host` gets a sender to answer on once it
/// has), starts the setup, and hands the outcome to `finished` with the
/// install's [`Ticket`]. The setup is started, and a failed one's download
/// dropped, on the worker, never on the UI thread. Does nothing while
/// another install runs.
pub fn install_from(
    feeds: Vec<String>,
    public_key: String,
    restart: Vec<OsString>,
    host: Sender<Command>,
    stop_host: impl FnOnce(Sender<()>) + Send + 'static,
    finished: impl FnOnce(Result<(), Error>, Ticket) + Send + 'static,
) {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        info!("An update is already being installed");
        return;
    }
    let ticket = Ticket { host, armed: true };
    let spawned = std::thread::Builder::new()
        .name("traybay-updater".into())
        .spawn(move || {
            ticket.report(Install::Downloading(None));
            let current = traybay_core::VERSION;
            let limits = limits();
            let prepared = find(&feeds, current, &limits).and_then(|found| match found {
                Some(release) => {
                    fetch_verified(&release, current, &public_key, &limits, restart, |percent| {
                        ticket.report(Install::Downloading(percent))
                    })
                    .map(Some)
                }
                None => Ok(None),
            });
            let installer = match prepared {
                Ok(Some(installer)) => installer,
                Ok(None) => {
                    return ticket.fail(
                        None,
                        "the feed has no newer version for this computer".into(),
                    );
                }
                Err(e) => return ticket.fail(None, e.to_string()),
            };
            // The host is stopped first, as the plugin's `on_before_exit`
            // does, so `host.lock` and the lease are free when the setup
            // starts this exe again.
            ticket.report(Install::Installing);
            let (stopped_tx, stopped) = std::sync::mpsc::channel();
            stop_host(stopped_tx);
            // No time limit: the worker waits for as long as the UI thread
            // takes, so a late answer never finds the worker gone (a host
            // stopped with no setup to follow). Only a request dropped
            // unanswered (the event loop has ended) gives up.
            if stopped.recv().is_err() {
                return ticket.fail(None, "Traybay did not stop its host for the setup".into());
            }
            info!("The host stopped for the update (its lock and lease are released; apps keep running)");
            let result = start_setup(installer);
            finished(result, ticket);
        });
    if let Err(e) = spawned {
        warn!("The update could not start: {e}");
        // The ticket went with the closure and was dropped: INSTALLING is
        // clear again.
    }
}

/// Removes download folders an earlier run left, off the UI thread.
pub fn cleanup_in_background() {
    let _ = std::thread::Builder::new()
        .name("traybay-update-cleanup".into())
        .spawn(|| {
            let removed = n8_update::cleanup_stale(STALE_DOWNLOADS);
            if removed > 0 {
                info!("Removed {removed} old update download folder(s)");
            }
        });
}

// ---- the start counter and safe mode ----------------------------------------

/// Counts this start in the host's folder. `None` when the counter cannot be
/// written: then Traybay starts normally, without safe mode.
pub fn begin_start(folders: &Folders) -> Option<StartGuard> {
    match StartGuard::begin(folders.base().join(STARTS_FILE)) {
        Ok(guard) => {
            if guard.failed_before() > 0 {
                warn!(
                    "The last {} start(s) of {PRODUCT_NAME} ended before it had run {} s",
                    guard.failed_before(),
                    HEALTHY_AFTER.as_secs()
                );
            }
            Some(guard)
        }
        Err(e) => {
            warn!("The start counter could not be written ({e}); safe mode is off for this start");
            None
        }
    }
}

/// How safe mode ended.
#[derive(Debug)]
pub enum SafeMode {
    /// Fewer than [`SAFE_MODE_AFTER`] failed starts came before this one.
    NotNeeded,
    /// The feed names no newer version.
    UpToDate,
    /// Safe mode already tried this version; it never tries one twice.
    AlreadyTried(String),
    /// The check, the download or the signature failed.
    Failed(String),
    /// A newer, verified setup, ready to start.
    Install(Box<Installer>),
}

/// Safe mode's check: after [`SAFE_MODE_AFTER`] failed starts, the newest
/// version `feeds` name ([`find`]), downloaded and verified, unless it is not newer or
/// `memo` says safe mode already tried it. Runs before the host starts, so
/// there is no host to stop. The memo is written just before the setup is
/// handed back, so each version is tried at most once and safe mode can
/// never loop.
pub fn safe_mode(
    failed_before: u32,
    feeds: &[String],
    memo: &Path,
    public_key: &str,
    limits: &Limits,
    restart: Vec<OsString>,
) -> SafeMode {
    if failed_before < SAFE_MODE_AFTER {
        return SafeMode::NotNeeded;
    }
    let current = traybay_core::VERSION;
    // `limits.total` is safe mode's whole budget: the feeds and the download
    // share it, so the download gets what the feeds left.
    let began = std::time::Instant::now();
    let release = match find(feeds, current, limits) {
        Ok(Some(release)) => release,
        Ok(None) => return SafeMode::UpToDate,
        Err(e) => return SafeMode::Failed(e.to_string()),
    };
    let version = release.version.to_string();
    if std::fs::read_to_string(memo).is_ok_and(|tried| tried.trim() == version) {
        return SafeMode::AlreadyTried(version);
    }
    let left = limits.total.saturating_sub(began.elapsed());
    if left.is_zero() {
        return SafeMode::Failed("no time was left for the download".into());
    }
    let limits = Limits {
        total: left,
        ..limits.clone()
    };
    match fetch_verified(&release, current, public_key, &limits, restart, |_| {}) {
        Ok(installer) => {
            if let Err(e) = std::fs::write(memo, format!("{version}\n")) {
                // Without the memo it could try this version again.
                return SafeMode::Failed(format!("the safe mode memo was not written: {e}"));
            }
            SafeMode::Install(Box::new(installer))
        }
        Err(e) => SafeMode::Failed(e.to_string()),
    }
}

/// Runs safe mode for this start, if it needs it, and logs what happened.
/// Returns the setup to start, if there is one. It takes the start's count
/// rather than its guard: the guard waits in `main`'s `START` meanwhile, so
/// the end of the session can take the start back while this checks.
pub fn run_safe_mode(folders: &Folders, failed_before: u32) -> Option<Installer> {
    if failed_before < SAFE_MODE_AFTER {
        return None;
    }
    if !installs_enabled(folders) {
        info!(
            "Safe mode: a home of its own installs nothing without a test feed (TRAYBAY_UPDATE_FEED); starting normally"
        );
        return None;
    }
    let channel = traybay_core::settings::load(&folders.settings_file)
        .settings
        .updates
        .channel;
    warn!(
        "Safe mode: {failed_before} starts in a row failed; checking for an update before starting"
    );
    let began = std::time::Instant::now();
    let outcome = safe_mode(
        failed_before,
        &install_feeds(channel),
        &folders.base().join(SAFE_MODE_MEMO),
        PUBLIC_KEY,
        &safe_mode_limits(),
        restart_args(std::env::args_os().skip(1)),
    );
    info!(
        "Safe mode: the check took {:.1} s",
        began.elapsed().as_secs_f64()
    );
    match outcome {
        SafeMode::NotNeeded => None,
        SafeMode::UpToDate => {
            info!("Safe mode: no newer version; starting normally");
            None
        }
        SafeMode::AlreadyTried(version) => {
            info!("Safe mode: {version} was already tried once; starting normally");
            None
        }
        SafeMode::Failed(e) => {
            warn!("Safe mode: no update installed ({e}); starting normally");
            None
        }
        SafeMode::Install(installer) => {
            info!("Safe mode: installing the update");
            Some(*installer)
        }
    }
}

/// Starts safe mode's setup. When it does not start, no setup ran, so the
/// memo is removed: the next failed start may try this version again.
pub fn start_safe_mode_setup(folders: &Folders, installer: Installer) -> Result<(), Error> {
    let started = start_setup(installer);
    if started.is_err() {
        let _ = std::fs::remove_file(folders.base().join(SAFE_MODE_MEMO));
    }
    started
}

/// Test builds only: `TRAYBAY_TEST_FAIL_STARTS=<n>` makes a start fail (exit
/// code 101, as a panic) while fewer than `n` failed starts came before it,
/// so CI can test safe mode with a build that fails twice.
/// Other builds never fail on purpose, and do not contain the variable's
/// name (CI's release check looks for it).
pub fn test_fail_start(failed_before: u32) -> bool {
    #[cfg(feature = "test-updates")]
    {
        let wanted = std::env::var("TRAYBAY_TEST_FAIL_STARTS")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(0);
        if failed_before < wanted {
            tracing::error!("Test: this start fails on purpose ({failed_before} of {wanted})");
            return true;
        }
    }
    let _ = failed_before;
    false
}

/// The hook the rename's move of the data folder calls after each of its steps
/// (`traybay_core::migrate::data::run`). Test builds only:
/// `TRAYBAY_TEST_MIGRATION_CRASH=<copy|move|done>` ends the process right
/// after that step, as a crash would (exit code 99), so CI can check that the
/// next start finishes the move. Other builds always go on, and do not
/// contain the variable's name.
pub fn migration_crash_hook() -> impl Fn(traybay_core::migrate::data::Step) -> bool + Send + Sync {
    #[cfg(feature = "test-updates")]
    let wanted = std::env::var("TRAYBAY_TEST_MIGRATION_CRASH").ok();
    move |step| {
        #[cfg(feature = "test-updates")]
        if let Some(wanted) = &wanted {
            let name = format!("{step:?}").to_lowercase();
            if *wanted == name {
                tracing::error!("Test: the process ends on purpose after the move's {name} step");
                crate::exit_now(99);
            }
        }
        let _ = step;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    /// Tauri's form of a key or a signature: the base64 of minisign's text.
    fn encode(bytes: &[u8]) -> String {
        STANDARD.encode(bytes)
    }

    /// A throwaway key pair in Tauri's form: the public key as base64 of
    /// minisign's public key file, and a signer.
    struct Key {
        public: String,
        pair: minisign::KeyPair,
    }

    impl Key {
        fn new() -> Key {
            let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
            let public = encode(pair.pk.to_box().unwrap().to_string().as_bytes());
            Key { public, pair }
        }

        /// What `tauri signer sign --app-version <version>` writes (without a
        /// version when `version` is `None`).
        fn sign(&self, data: &[u8], file: &str, version: Option<&str>) -> String {
            let mut comment = format!("timestamp:1796000000\tfile:{file}");
            if let Some(version) = version {
                comment.push_str(&format!("\tversion:{version}"));
            }
            let signature = minisign::sign(
                Some(&self.pair.pk),
                &self.pair.sk,
                data,
                Some(&comment),
                Some("signature from tauri secret key"),
            )
            .unwrap();
            encode(signature.to_string().as_bytes())
        }
    }

    /// A setup: Windows programs start with MZ.
    fn setup_bytes() -> Vec<u8> {
        let mut bytes = b"MZ".to_vec();
        bytes.extend((0..4096u32).map(|i| (i % 251) as u8));
        bytes
    }

    /// Serves `/latest.json` (naming `/setup.exe` on this server for every
    /// target) and `/setup.exe`; returns the feed's address.
    fn serve(version: &str, signature: &str, setup: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let platforms: Vec<String> = [
            "windows-x86_64",
            "linux-x86_64",
            "linux-aarch64",
            "darwin-aarch64",
            "darwin-x86_64",
        ]
        .iter()
        .map(|t| format!(r#""{t}":{{"url":"{base}/setup.exe","signature":"{signature}"}}"#))
        .collect();
        let feed = format!(
            r#"{{"version":"{version}","notes":"Test.","pub_date":"2026-12-01T00:00:00Z","platforms":{{{}}}}}"#,
            platforms.join(",")
        )
        .into_bytes();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                let body = match request.split(' ').nth(1) {
                    Some("/latest.json") => Some(&feed),
                    Some("/setup.exe") => Some(&setup),
                    _ => None,
                };
                let _ = match body {
                    Some(body) => stream
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .and_then(|()| stream.write_all(body)),
                    None => stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    ),
                };
            }
        });
        format!("{base}/latest.json")
    }

    /// A version newer than this build's.
    fn newer() -> String {
        let mut v = n8_update::parse_version(traybay_core::VERSION).unwrap();
        v.minor += 1;
        v.patch = 0;
        v.to_string()
    }

    /// Checks, downloads and verifies from `feed` as a click does.
    fn prepare(feed: &str, key: &str) -> Result<Option<Installer>, Error> {
        prepare_from(&[feed.to_string()], key)
    }

    /// The same from several feeds, read in order.
    fn prepare_from(feeds: &[String], key: &str) -> Result<Option<Installer>, Error> {
        let limits = limits();
        match find(feeds, traybay_core::VERSION, &limits)? {
            Some(release) => fetch_verified(
                &release,
                traybay_core::VERSION,
                key,
                &limits,
                vec!["--autostart".into()],
                |_| {},
            )
            .map(Some),
            None => Ok(None),
        }
    }

    /// The key built in is the one every installed copy trusts, and the one
    /// the release workflows verify signatures against.
    #[test]
    fn the_key_is_the_one_releases_verify_against() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = std::fs::read(dir.join("updater-key.pub")).unwrap();
        assert_eq!(
            file,
            format!("{TRAYBAY_KEY}\n").as_bytes(),
            "native/updater-key.pub is the key and one line break"
        );
        // The Tauri app's copy, which installs before 0.7 trust, until that
        // app leaves the repository.
        let conf: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("../app/src-tauri/tauri.conf.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            conf["plugins"]["updater"]["pubkey"].as_str(),
            Some(TRAYBAY_KEY)
        );
        if !cfg!(feature = "test-updates") {
            assert_eq!(PUBLIC_KEY, TRAYBAY_KEY);
        }
        // And it is a minisign public key with the ID the docs name.
        let text = String::from_utf8(STANDARD.decode(TRAYBAY_KEY).unwrap()).unwrap();
        assert!(
            text.starts_with("untrusted comment: minisign public key: 9502A66874EE16A3\n"),
            "{text}"
        );
    }

    #[test]
    fn downloads_verifies_and_passes_the_plugins_arguments() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let signature = key.sign(&setup, "Traybay_x64-setup.exe", Some(&version));
        let feed = serve(&version, &signature, setup.clone());
        let installer = prepare(&feed, &key.public)
            .unwrap()
            .expect("a newer version");
        assert_eq!(installer.parameters(), "/P /UPDATE /R /ARGS --autostart");
        assert_eq!(std::fs::read(installer.path()).unwrap(), setup);
        assert!(
            installer
                .path()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_x64-setup.exe")
        );
        // Starting a setup is Windows' alone; elsewhere it is refused and the
        // download removed.
        if !cfg!(windows) {
            let folder = installer.path().parent().unwrap().to_path_buf();
            assert!(matches!(start_setup(installer), Err(Error::Unsupported)));
            assert!(!folder.exists());
        }
    }

    /// The tests that install through `install_from` share `INSTALLING`.
    static ONE_INSTALL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// What one `install_from` run did: the reports the host got, whether
    /// the host was asked to stop, and how it finished.
    struct Run {
        reports: Vec<Install>,
        stopped: bool,
        finished: Option<Result<(), String>>,
    }

    /// One `install_from` run to its end; `answer_stop` is when the UI
    /// thread answers the stop request (`None`: it drops it unanswered), and
    /// a finished run's ticket fails as `Shell::after_hand_off` does when the
    /// setup did not start.
    fn install_once(feed: &str, key: &str, answer_stop: Option<Duration>) -> Run {
        let (host, reports) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        install_from(
            vec![feed.to_string()],
            key.to_string(),
            vec!["--autostart".into()],
            host,
            move |stopped: Sender<()>| {
                let _ = stop_tx.send(());
                if let Some(after) = answer_stop {
                    // As a UI thread that is busy for a while.
                    std::thread::spawn(move || {
                        std::thread::sleep(after);
                        let _ = stopped.send(());
                    });
                }
            },
            move |started, ticket| {
                let _ = done_tx.send(started.as_ref().map_err(|e| e.to_string()).copied());
                if let Err(e) = started {
                    ticket.fail(None, format!("the setup did not start: {e}"));
                }
            },
        );
        // Every report, until the worker dropped its ticket (and with it the
        // host's sender).
        let reports: Vec<Install> = reports
            .iter()
            .map(|c| match c {
                Command::UpdateInstall(i) => i,
                other => panic!("{other:?}"),
            })
            .collect();
        Run {
            reports,
            stopped: stop_rx.try_recv().is_ok(),
            finished: done_rx.try_recv().ok(),
        }
    }

    #[test]
    fn a_refused_install_clears_the_way_for_the_next_click() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &other.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup,
        );
        for click in 1..=2 {
            let run = install_once(&feed, &key.public, Some(Duration::ZERO));
            assert!(
                !run.stopped,
                "click {click}: the host is never stopped for a refused update"
            );
            assert!(run.finished.is_none(), "click {click}");
            assert!(
                matches!(run.reports.last(), Some(Install::Failed(why)) if why.contains("signature")),
                "click {click}: {:?}",
                run.reports
            );
            assert!(!INSTALLING.load(Ordering::SeqCst), "click {click}");
        }
    }

    #[test]
    fn a_setup_that_does_not_start_shows_a_failure_and_allows_another_try() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        if cfg!(windows) {
            // Here the setup would really start.
            return;
        }
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup,
        );
        let run = install_once(&feed, &key.public, Some(Duration::ZERO));
        assert!(run.stopped, "the host is stopped before the setup starts");
        // Elsewhere than Windows no setup can start: the hand-off fails.
        assert!(matches!(&run.finished, Some(Err(_))), "{:?}", run.finished);
        assert!(
            run.reports.contains(&Install::Installing),
            "{:?}",
            run.reports
        );
        assert!(
            matches!(run.reports.last(), Some(Install::Failed(why)) if why.starts_with("the setup did not start")),
            "{:?}",
            run.reports
        );
        assert!(!INSTALLING.load(Ordering::SeqCst));
    }

    #[test]
    fn a_host_that_never_stops_starts_no_setup() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup,
        );
        // The UI thread drops the request without answering (it is gone).
        let run = install_once(&feed, &key.public, None);
        assert!(run.stopped);
        assert!(run.finished.is_none(), "no setup was started");
        assert!(matches!(run.reports.last(), Some(Install::Failed(_))));
        assert!(!INSTALLING.load(Ordering::SeqCst));
    }

    /// A UI thread that stops the host late (busy for a while) still finds
    /// the worker waiting: the setup is tried after the host stopped, never
    /// a stopped host with no setup and no failure to show.
    #[test]
    fn a_late_stop_still_hands_off() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        if cfg!(windows) {
            // Here the setup would really start.
            return;
        }
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup,
        );
        let run = install_once(&feed, &key.public, Some(Duration::from_secs(3)));
        assert!(run.stopped);
        // The hand-off ran (no setup can start off Windows, so it failed
        // and says so).
        assert!(matches!(&run.finished, Some(Err(_))), "{:?}", run.finished);
        assert!(
            matches!(run.reports.last(), Some(Install::Failed(why)) if why.starts_with("the setup did not start")),
            "{:?}",
            run.reports
        );
        assert!(!INSTALLING.load(Ordering::SeqCst));
    }

    #[test]
    fn a_ticket_dropped_unfinished_reports_a_failure() {
        let _one = ONE_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
        let (host, reports) = std::sync::mpsc::channel();
        INSTALLING.store(true, Ordering::SeqCst);
        drop(Ticket { host, armed: true });
        assert!(!INSTALLING.load(Ordering::SeqCst));
        assert!(matches!(
            reports.try_recv(),
            Ok(Command::UpdateInstall(Install::Failed(_)))
        ));
        // A ticket whose setup started reports nothing more.
        let (host, reports) = std::sync::mpsc::channel();
        Ticket { host, armed: true }.handed_off();
        assert!(reports.try_recv().is_err());
    }

    #[test]
    fn refuses_a_bad_signature() {
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();

        // Signed by another key.
        let feed = serve(
            &version,
            &other.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup.clone(),
        );
        let error = prepare(&feed, &key.public).unwrap_err();
        assert!(
            matches!(
                error,
                Error::BadSignature(_) | Error::InvalidSignatureFormat(_)
            ),
            "{error}"
        );

        // One byte changed after signing.
        let signature = key.sign(&setup, "Traybay_x64-setup.exe", Some(&version));
        let mut changed = setup.clone();
        changed[100] ^= 1;
        let feed = serve(&version, &signature, changed);
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::BadSignature(_))
        ));

        // Not a signature at all.
        let feed = serve(&version, "bm90IGEgc2lnbmF0dXJl", setup.clone());
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::InvalidSignatureFormat(_))
        ));
    }

    #[test]
    fn refuses_a_setup_signed_for_another_version_or_without_one() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        // An older signed setup offered as a newer version.
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(traybay_core::VERSION)),
            setup.clone(),
        );
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::SignedVersionMismatch { .. })
        ));
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", None),
            setup,
        );
        assert!(matches!(
            prepare(&feed, &key.public),
            Err(Error::MissingSignedVersion)
        ));
    }

    #[test]
    fn a_feed_that_is_not_newer_installs_nothing() {
        let key = Key::new();
        let setup = setup_bytes();
        let feed = serve(
            traybay_core::VERSION,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(traybay_core::VERSION)),
            setup,
        );
        assert!(prepare(&feed, &key.public).unwrap().is_none());
    }

    /// Of a list of feeds, one that is missing or cannot be reached passes to
    /// the next; the first that answers decides, even when a later one names
    /// something else (D47; today's list has one feed per channel).
    #[test]
    fn the_first_feed_that_can_be_read_decides() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup.clone(),
        );
        let missing = feed.replace("/latest.json", "/traybay-windows.json");
        let unreachable = "http://127.0.0.1:9/traybay-windows.json".to_string();
        for first in [missing, unreachable] {
            let found = prepare_from(&[first.clone(), feed.clone()], &key.public)
                .unwrap_or_else(|e| panic!("{first}: {e}"));
            assert!(found.is_some(), "{first}");
        }
        let current = serve(
            traybay_core::VERSION,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(traybay_core::VERSION)),
            setup,
        );
        assert!(
            prepare_from(&[current, feed], &key.public)
                .unwrap()
                .is_none()
        );
        // None at all: an error, never a silent "up to date".
        assert!(prepare_from(&[], &key.public).is_err());
    }

    #[test]
    fn a_feed_must_be_https_outside_this_computer() {
        assert!(matches!(
            find(
                &["http://example.com/latest.json".to_string()],
                traybay_core::VERSION,
                &limits()
            ),
            Err(Error::InsecureUrl(_))
        ));
    }

    /// The installed copy installs; a home of its own only with a test feed,
    /// so a test copy never runs a real signed setup over the real install.
    #[test]
    fn a_home_of_its_own_installs_only_from_a_test_feed() {
        assert!(installs_enabled_with(false, false));
        assert!(installs_enabled_with(false, true));
        assert!(installs_enabled_with(true, true));
        assert!(!installs_enabled_with(true, false));
    }

    /// The published feeds are the host's, Traybay's first.
    #[test]
    fn a_click_reads_the_published_feeds() {
        if std::env::var_os(core_update::FEED_ENV).is_some() {
            return;
        }
        let feeds = install_feeds(Channel::Stable);
        assert_eq!(feeds, core_update::default_feed_urls(Channel::Stable));
        assert!(feeds[0].ends_with("/traybay-windows.json"), "{feeds:?}");
    }

    #[test]
    fn the_restarted_copy_gets_this_launchs_arguments_but_no_test_switch() {
        let args =
            |line: &str| -> Vec<OsString> { line.split_whitespace().map(Into::into).collect() };
        assert_eq!(restart_args(args("--autostart")), args("--autostart"));
        assert_eq!(restart_args(args("")), args(""));
        assert_eq!(
            restart_args(args(
                "--restart-after 4242 --autostart --install-update --show"
            )),
            args("--autostart --show")
        );
        assert_eq!(restart_args(args("--restart-after")), args(""));
    }

    fn memo_dir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let memo = dir.path().join(SAFE_MODE_MEMO);
        (dir, memo)
    }

    #[test]
    fn safe_mode_waits_for_two_failed_starts() {
        let (_dir, memo) = memo_dir();
        let feeds = ["http://127.0.0.1:9/latest.json".to_string()];
        for failed in 0..SAFE_MODE_AFTER {
            assert!(matches!(
                safe_mode(failed, &feeds, &memo, TRAYBAY_KEY, &limits(), vec![]),
                SafeMode::NotNeeded
            ));
        }
        assert!(!memo.exists());
    }

    #[test]
    fn safe_mode_installs_a_newer_version_once() {
        let key = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup,
        );
        let (_dir, memo) = memo_dir();
        let run = |failed| {
            safe_mode(
                failed,
                std::slice::from_ref(&feed),
                &memo,
                &key.public,
                &limits(),
                vec!["--autostart".into()],
            )
        };
        match run(SAFE_MODE_AFTER) {
            SafeMode::Install(installer) => {
                assert_eq!(installer.parameters(), "/P /UPDATE /R /ARGS --autostart");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read_to_string(&memo).unwrap().trim(), version);
        // Never the same version twice, however many starts fail after it.
        assert!(matches!(run(SAFE_MODE_AFTER + 3), SafeMode::AlreadyTried(v) if v == version));
    }

    #[test]
    fn safe_mode_refuses_what_a_click_refuses() {
        let key = Key::new();
        let other = Key::new();
        let setup = setup_bytes();
        let version = newer();
        let feed = serve(
            &version,
            &other.sign(&setup, "Traybay_x64-setup.exe", Some(&version)),
            setup.clone(),
        );
        let (_dir, memo) = memo_dir();
        assert!(matches!(
            safe_mode(
                SAFE_MODE_AFTER,
                std::slice::from_ref(&feed),
                &memo,
                &key.public,
                &limits(),
                vec![]
            ),
            SafeMode::Failed(_)
        ));
        assert!(!memo.exists(), "a refused version may be tried again");
        let feed = serve(
            traybay_core::VERSION,
            &key.sign(&setup, "Traybay_x64-setup.exe", Some(traybay_core::VERSION)),
            setup,
        );
        assert!(matches!(
            safe_mode(
                SAFE_MODE_AFTER,
                std::slice::from_ref(&feed),
                &memo,
                &key.public,
                &limits(),
                vec![]
            ),
            SafeMode::UpToDate
        ));
        let unreachable = "http://127.0.0.1:9/latest.json";
        assert!(matches!(
            safe_mode(
                SAFE_MODE_AFTER,
                &[unreachable.to_string()],
                &memo,
                &key.public,
                &limits(),
                vec![]
            ),
            SafeMode::Failed(_)
        ));
    }

    /// The counter in the host's folder: two failed starts, then safe mode;
    /// a healthy start or one that ends on purpose does not count.
    #[test]
    fn the_start_counter_lives_in_the_home() {
        let dir = tempfile::tempdir().unwrap();
        let folders = Folders::under(dir.path());
        drop(begin_start(&folders).unwrap()); // crashed
        drop(begin_start(&folders).unwrap()); // crashed
        let third = begin_start(&folders).unwrap();
        assert!(third.needs_safe_mode(SAFE_MODE_AFTER));
        assert_eq!(third.path(), folders.base().join(STARTS_FILE));
        third.healthy().unwrap();
        let fourth = begin_start(&folders).unwrap();
        assert_eq!(fourth.failed_before(), 0);
        fourth.abandon().unwrap();
        assert_eq!(begin_start(&folders).unwrap().failed_before(), 0);
    }

    #[test]
    fn the_failing_start_switch_is_for_test_builds_only() {
        // The variable is not set in this process, so no build fails here.
        assert!(!test_fail_start(0));
    }
}
