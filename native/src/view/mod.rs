//! The window's views and the kit they share.
//!
//! Kit (the shell lane owns these; view lanes ask for changes):
//! `format` (today's words and numbers), `theme` (the palette), `router`
//! (which view shows, Back, Escape, filling), `list` (stable models matched
//! by id), `confirm` (armed actions), `action` (an action button's words),
//! `rows` (app rows, levels and tones), `icons` (app icons), `intent` (what
//! a view asks of Traybay: host commands, opening things, history, the
//! clipboard), `session` (what the window does with what runs it, behind
//! the `Host` trait: the Windows shell, or the web demo's sample host),
//! `gallery` (the widget gallery of debug and test builds).
//!
//! Views (one lane each, one module each): `hub`, `all_apps`, `panel`,
//! `details`, `settings`, `about`, `history`.

/// The product's name as the window shows it: the title bar, the close
/// button's label, the update banner, the settings' words and Traybay's own
/// row. The one place to change it (the owner's rename to Traybay at the
/// native switch is this line); Slint reads it from `Product.name`, which
/// `router::wire` sets on every window. Words that name the old PowerShell
/// tray ("Your PowerShell Traybay ...") are not the product and keep theirs.
pub const PRODUCT: &str = "Traybay";

/// The views' clock: std's in the app. The web demo (`native-web-demo/`)
/// compiles these modules for wasm32, where `std::time::Instant::now`
/// panics, so there it is the browser's (`web_time`, the demo's dependency).
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

// The kit is written ahead of the views that use it: until each view lane
// lands, parts of it have no caller outside the tests.
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod action;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod confirm;
pub mod format;
// Only where build.rs compiled the gallery (`ui/debug.slint`); the web demo
// compiles `ui/main.slint` alone.
#[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
pub mod gallery;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod icons;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod intent;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod list;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod router;
#[allow(dead_code, reason = "the kit for the view lanes")]
pub mod rows;
pub mod session;
pub mod theme;

// The accessibility tree test; needs the gallery's headless windows.
#[cfg(all(test, debug_assertions))]
mod a11y;
pub mod about;
pub mod all_apps;
pub mod details;
pub mod history;
pub mod hub;
pub mod panel;
pub mod settings;
