//! traybay-platform's `locale` and `contrast`, compiled from the same files
//! (their non-Windows branches: a 12-hour clock, no High Contrast).
#![allow(dead_code, unused_imports, clippy::all)]

#[path = "../../../../crates/traybay-platform/src/contrast.rs"]
pub mod contrast;
#[path = "../../../../crates/traybay-platform/src/locale.rs"]
pub mod locale;
