//! Lightpad: an ultra-fast native Windows text editor.
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

pub mod a11y;
pub mod app;
pub mod config;
pub mod convert;
pub mod diff;
pub mod document;
pub mod editor;
pub mod encoding;
pub mod format;
pub mod markdown;
pub mod platform;
pub mod recovery;
pub mod search;
pub mod session;
pub mod shortcuts;
pub mod storage;
pub mod syntax;
pub mod tabs;
#[cfg(feature = "testkit")]
pub mod testkit;
pub mod ui;
pub mod window;

/// Entry point used by `main.rs`: returns the process exit code.
#[cfg_attr(coverage_nightly, coverage(off))]
pub fn run() -> i32 {
    window::run()
}
