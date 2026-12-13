//! Spike: Traybay's real window in the browser.
//!
//! The UI is the native app's own `native/ui/main.slint` (compiled by
//! `build.rs`), and everything that fills it is the native app's own code,
//! included below by path, not copied: the router, every view's `fill` and
//! `wire`, the kit (`format`, `rows`, `confirm`, `icons`, `theme` ...), the
//! command checks (`commands.rs`) and the status report (`report.rs`).
//!
//! What this crate adds is what the Windows shell does around the window
//! (`native/src/shell.rs` and `window.rs`): a `shell` module with the same
//! `with`/`defer` entry points the views call through `view::intent`, a hub
//! that keeps the router and fills the window, and a sample host that plays
//! the fixtures with a little drift instead of supervising real apps.
#![cfg(target_arch = "wasm32")]
#![allow(dead_code, unused_imports, clippy::all)]

/// Slint's generated code for `native/ui/main.slint`, as `crate::ui` in the
/// native app.
#[allow(unsafe_code)]
mod ui {
    slint::include_modules!();
}

/// Inter, the golden tests' font: creating the component registers it.
#[allow(unsafe_code)]
mod test_font {
    include!(concat!(env!("OUT_DIR"), "/test_font.rs"));
}

// The native app's own modules, compiled here as they are.
#[path = "../../native/src/commands.rs"]
mod commands;
#[path = "../../native/src/recent.rs"]
mod recent;
#[path = "../../native/src/report.rs"]
mod report;
#[path = "../../native/src/view/mod.rs"]
mod view;

// What the native shell provides around them, for the browser.
mod sample;

/// `native/src/logs.rs`'s `latest` (which `commands::open_host` asks for):
/// a page has no log folder.
mod logs {
    pub fn latest(_dir: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
}
mod shell;
mod tray;

use wasm_bindgen::prelude::*;

/// Starts the window in `<canvas id="canvas">`.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    // A panic aborts (an "unreachable" in the page); say why first.
    std::panic::set_hook(Box::new(|info| {
        shell::console_error(&format!("traybay demo panicked: {info}"));
    }));
    shell::run().map_err(|e| JsValue::from_str(&e.to_string()))
}

/// The theme: "light", "dark" or "contrast" (High Contrast), as the page asks.
#[wasm_bindgen]
pub fn set_look(look: &str) {
    shell::with(|s| s.set_look(look));
}

/// Opens a view by name ("hub", "all-apps", "panel", "details", "settings",
/// "about", "history"); `app` names the app of a panel or a history.
#[wasm_bindgen]
pub fn go(view: &str, app: &str) {
    shell::with(|s| s.go_named(view, app));
}

/// Back, as the title bar's back button.
#[wasm_bindgen]
pub fn back() {
    shell::with(|s| s.hub.back());
}

/// The window's content height in logical pixels (the page sizes its frame
/// to it, as the Windows shell sizes the window).
#[wasm_bindgen]
pub fn content_height() -> f32 {
    let mut h = 0.0;
    shell::with(|s| h = s.hub.content_height());
    h
}

/// The view showing now, for tests.
#[wasm_bindgen]
pub fn view_name() -> String {
    let mut name = String::new();
    shell::with(|s| name = s.hub.view_name());
    name
}

/// Loads another fixture ("busy", "healthy", "trouble", ...).
#[wasm_bindgen]
pub fn set_fixture(name: &str) {
    shell::with(|s| s.set_fixture(name));
}

/// Design exploration: the look the window draws (0 today's, 1 Refined,
/// 2 Pulse family, 3 Triage).
#[wasm_bindgen]
pub fn set_variant(variant: i32) {
    shell::with(|s| s.set_variant(variant));
}

/// Compact rows on or off, as the Settings switch sets it.
#[wasm_bindgen]
pub fn set_compact(on: bool) {
    shell::with(|s| s.set_compact(on));
}
