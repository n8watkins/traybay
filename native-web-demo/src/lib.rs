//! Traybay's real window in the browser, on sample data.
//!
//! The window is the app's own `native/ui/main.slint` (compiled by
//! `build.rs`), and everything that fills it and carries out what it asks is
//! the app's own code, compiled here from `native/src` by path, not copied:
//! the router and every view, the kit, the window's session and its `Host`
//! trait (`view::session`), the command checks (`commands.rs`) and the
//! status report (`report.rs`). The data side is traybay-core itself, built
//! without its host runtime (D60).
//!
//! What this crate adds is what runs the window: `shell` implements
//! `view::session::Host` for a page (no tray, no files, no processes), and
//! `sample` plays the app's own test fixtures with a little drift, carrying
//! out the window's commands on them.
//!
//! The page gets three functions and nothing else (the Slint license allows
//! no Slint API to be exposed, D61): `set_scene`, `reset` and `set_look`.
#![cfg(target_arch = "wasm32")]
// The app's modules are compiled here as they are: what only the Windows
// shell calls (the tray's, the updater's) has no caller in the demo.
#![allow(dead_code)]

/// Slint's generated code for `native/ui/main.slint`, as `crate::ui` in the
/// app.
#[allow(unsafe_code, clippy::all)]
mod ui {
    slint::include_modules!();
}

/// Inter, the golden pictures' font: creating the component registers it.
#[allow(unsafe_code, clippy::all)]
mod test_font {
    include!(concat!(env!("OUT_DIR"), "/test_font.rs"));
}

// The app's own modules.
#[path = "../../native/src/commands.rs"]
mod commands;
#[path = "../../native/src/recent.rs"]
mod recent;
#[path = "../../native/src/report.rs"]
mod report;
#[path = "../../native/src/view/mod.rs"]
mod view;

// What runs the window in a page.
mod sample;
mod shell;

use wasm_bindgen::prelude::*;

/// Starts the window in `<canvas id="canvas">`, on the hub.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    shell::run().map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Shows a scene: the window on one view of one sample, as the build page
/// tells its story. `hub`, `panel` (VoiceDock's panel), `details` (the
/// status details), `history` (VoiceDock's history), `settings`, `about`,
/// `compact` (the hub, one line per app), `warning` (Lead Scraper over its
/// memory warning), `update` (an update to install) and `trouble` (an app
/// that failed). An unknown id shows the hub. The sample starts again, so
/// a scene looks the same every time.
#[wasm_bindgen]
pub fn set_scene(id: &str) {
    shell::with(|s| s.set_scene(id));
}

/// The first scene again, as the page first showed it: the hub, its sample
/// as it was, the look the page last asked for.
#[wasm_bindgen]
pub fn reset() {
    shell::with(|s| s.set_scene("hub"));
}

/// The look: `light`, `dark`, `contrast` (Windows High Contrast, Night
/// sky), or `system` (the browser's light or dark, and its forced colors).
#[wasm_bindgen]
pub fn set_look(look: &str) {
    shell::with(|s| s.set_look(look));
}
