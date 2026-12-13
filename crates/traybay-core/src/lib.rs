//! Traybay's host logic, with no window and no Tauri: a plain library that
//! the tray app drives and that is tested with data and with the conformance
//! kit's fake module.
//!
//! The [`host::Host`] owns every app the modules folder describes. It reads
//! manifests ([`discovery`]), keeps the user's intent ([`settings`]), starts
//! and stops apps only through what their manifest declares
//! ([`supervisor`]), reads their status ([`status_io`]), verifies which
//! processes they own ([`verify`]), writes the host lease ([`lease`]) and
//! publishes one [`model::HostSnapshot`] for the tray and the window to show.
//!
//! Until R3 it also moves the files of an install from before the rename to
//! Traybay's folders once, then removes the old data folder ([`migrate`]).
//!
//! The host runtime is the default feature `host`. Without it the crate is
//! what a window reads and sends, with no OS calls and no network: the
//! snapshot ([`model`]), the user's [`settings`], the [`command::Command`]s,
//! [`alerts`], [`history`], [`pins`], [`update`] offers and the [`folders`]'
//! layout. That half builds for wasm32, for the web demo.

pub mod alerts;
pub mod command;
pub mod folders;
pub mod history;
pub mod model;
pub mod pins;
pub mod placement;
pub mod pressure;
pub mod settings;
pub mod tooltip;
pub mod update;
pub mod util;

#[cfg(feature = "host")]
pub mod app_log;
#[cfg(feature = "host")]
pub mod control;
#[cfg(feature = "host")]
pub mod demand;
#[cfg(feature = "host")]
pub mod discovery;
#[cfg(feature = "host")]
pub mod host;
#[cfg(feature = "host")]
pub mod lease;
#[cfg(feature = "host")]
pub mod logging;
#[cfg(feature = "host")]
pub mod migrate;
#[cfg(feature = "host")]
pub mod resolve;
#[cfg(feature = "host")]
pub mod status_io;
#[cfg(feature = "host")]
pub mod supervisor;
#[cfg(feature = "host")]
pub mod verify;

/// The product's name as the host words it in its tooltip, notices, refusals
/// and log lines: the one place to change it.
pub const PRODUCT_NAME: &str = "Traybay";

/// This host's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    /// The window titles, the tray texts and the exe's version details all
    /// read this name (`native/build.rs` parses it from this file). A change
    /// must go together with the title table in
    /// `native/tests/e2e/native-e2e.ps1`, which spells the name out.
    #[test]
    fn the_product_name_is_today_s() {
        assert_eq!(super::PRODUCT_NAME, "Traybay");
    }
}
