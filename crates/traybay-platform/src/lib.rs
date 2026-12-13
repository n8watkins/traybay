//! Traybay's OS layer: everything that differs between Windows, macOS and
//! Linux sits behind the plain functions and types here, so `traybay-core`
//! stays free of OS calls and is tested with data. On a target that is
//! neither Windows nor Unix (the web demo's wasm32) it builds too, and
//! starting or stopping a process says it is not supported (D60).
//!
//! - [`process`]: one snapshot of every process per pass (pid, parent,
//!   creation time, CPU time, memory), the executable path and command line.
//! - [`memory`]: free and total physical memory.
//! - [`container`]: the Job Object every app the host starts runs in
//!   (Windows); elsewhere containment is not available yet.
//! - [`spawn`]: starting a program inside its container, with no window.
//! - [`signal`]: a polite close request and a force stop.
//! - [`gpu`]: per-process GPU memory and engine use (Windows counters).
//! - [`autostart`]: start at sign-in (the Run key, an XDG autostart entry or
//!   a LaunchAgent).
//! - [`folders`]: a folder only the current user can read.
//! - [`toast`]: a desktop notification (Windows).
//! - [`theme`]: whether the taskbar is light or dark, and when it changes.
//! - [`window`]: the tray window's native style (no Alt-Tab entry, rounded corners),
//!   showing and placing it, and the monitors.
//! - [`single`]: one running copy, and requests from a later copy.
//! - [`contrast`]: whether High Contrast is on, and its system colours.
//! - [`locale`]: the user's clock (12 or 24 hours, AM and PM).
//! - [`clipboard`]: plain text on the clipboard (Windows).
//! - [`recycle`]: a folder to the Recycle Bin (Windows).

pub mod autostart;
pub mod clipboard;
pub mod container;
pub mod contrast;
pub mod folders;
pub mod gpu;
pub mod install;
pub mod locale;
pub mod memory;
pub mod process;
pub mod recycle;
pub mod session;
pub mod signal;
pub mod single;
pub mod spawn;
pub mod theme;
pub mod toast;
pub mod window;

#[cfg(windows)]
mod win;
