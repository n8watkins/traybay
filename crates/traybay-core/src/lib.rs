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
//! Until R2 it also hosts contract 2 apps through the bridge in [`legacy`],
//! and moves the files of an install from before the rename to Traybay's
//! folders once
//! ([`migrate`]).

pub mod alerts;
pub mod demand;
pub mod discovery;
pub mod folders;
pub mod history;
pub mod host;
pub mod lease;
pub mod legacy;
pub mod logging;
pub mod migrate;
pub mod model;
pub mod pins;
pub mod placement;
pub mod pressure;
pub mod resolve;
pub mod settings;
pub mod status_io;
pub mod supervisor;
pub mod tooltip;
pub mod update;
pub mod util;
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
