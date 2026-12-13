#![windows_subsystem = "windows"]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

// The process entry point: covered by scripts\e2e.ps1.
#[cfg_attr(coverage_nightly, coverage(off))]
fn main() {
    std::process::exit(lightpad::run());
}
