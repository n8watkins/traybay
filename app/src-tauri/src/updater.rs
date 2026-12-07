//! Installing an update, on a click (plan section 10). The host finds that
//! one exists; this downloads it from the channel's feed, and Tauri's updater
//! verifies its signature against the public key in tauri.conf.json before
//! anything runs. On Windows the NSIS installer then replaces N8 Tray in place
//! and starts it again; elsewhere N8 Tray restarts itself.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;
use tracing::info;
use traybay_core::host::Command;
use traybay_core::settings::Channel;
use traybay_core::update::{self, Install};

use crate::state::AppState;

/// One install at a time.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Starts installing the available update, unless one is being installed.
pub fn install(app: &AppHandle) {
    start(app, false);
}

/// Test builds only (`--install-update`): installs the update if the feed has
/// a newer one. When the running version is already the feed's (the copy that
/// restarts after the update gets the same arguments) it logs and does
/// nothing, instead of reporting a failure.
#[cfg(feature = "e2e")]
pub fn install_if_newer(app: &AppHandle) {
    start(app, true);
}

fn start(app: &AppHandle, quiet_if_current: bool) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let channel = match app
        .state::<AppState>()
        .latest()
        .map(|s| s.update.channel.clone())
        .as_deref()
    {
        Some("beta") => Channel::Beta,
        _ => Channel::Stable,
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        report(&app, Install::Downloading(None));
        if let Err(e) = run(&app, update::feed_urls(channel), quiet_if_current).await {
            report(&app, Install::Failed(e));
        }
        // Reached only on a failure or a no-op: a real install restarts.
        RUNNING.store(false, Ordering::SeqCst);
    });
}

fn report(app: &AppHandle, install: Install) {
    app.state::<AppState>()
        .send(Command::UpdateInstall(install));
}

/// `feeds` in the order they are read: the plugin tries the next when one
/// cannot be reached or answers with an error (`update::default_feed_urls`).
async fn run(app: &AppHandle, feeds: Vec<String>, quiet_if_current: bool) -> Result<(), String> {
    let urls = feeds
        .iter()
        .map(|feed| {
            feed.parse()
                .map_err(|e| format!("the update feed {feed} is not a URL: {e}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let feed = feeds.join(", then ");
    let before_exit = app.clone();
    // Feeds and downloads must be HTTPS; only the end-to-end test's build
    // allows plain HTTP (dangerousInsecureTransportProtocol in its --config).
    let updater = app
        .updater_builder()
        .endpoints(urls)
        .map_err(|e| e.to_string())?
        // The installer replaces N8 Tray's files: stop the host first, so
        // the lock and the lease are released (apps keep running).
        .on_before_exit(move || {
            info!("Closing for the update's installer");
            crate::state::shutdown(&before_exit);
        })
        .build()
        .map_err(|e| e.to_string())?;
    let Some(found) = updater.check().await.map_err(|e| e.to_string())? else {
        if quiet_if_current {
            info!(
                "No newer N8 Tray than {} in {feed}; nothing to install",
                traybay_core::VERSION
            );
            // Back from the Downloading state reported at the start.
            report(app, Install::Idle);
            return Ok(());
        }
        return Err("the feed has no newer version for this computer".into());
    };
    info!("Installing N8 Tray {} from {feed}", found.version);

    let progress = app.clone();
    let mut done: u64 = 0;
    let mut shown: Option<u8> = None;
    let installing = app.clone();
    found
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let percent = update::percent(done, total);
                if percent != shown {
                    shown = percent;
                    report(&progress, Install::Downloading(percent));
                }
            },
            move || report(&installing, Install::Installing),
        )
        .await
        .map_err(|e| e.to_string())?;

    // Windows exits inside download_and_install (the installer restarts N8
    // Tray); macOS and Linux replaced the app in place and restart here.
    info!("Update installed; restarting");
    crate::state::shutdown(app);
    app.restart();
}
