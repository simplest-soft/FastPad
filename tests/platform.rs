//! Running external programs (formatters) and small Win32 helpers.

use lightpad::platform::run_process;
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lightpad-platform-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p
}

fn system32(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join(exe)
}

#[test]
fn programs_receive_input_and_return_output() {
    let d = temp_dir("io");
    // A plain exe, run in a working folder.
    let out = run_process(&system32("findstr.exe"), &["^".into()], "a\r\nb\r\n", Some(&d), 10_000).unwrap();
    assert_eq!(out, "a\r\nb\r\n");
    // A .cmd shim runs through cmd.exe; its arguments are quoted when needed.
    let echo = script(&d, "echo args.cmd", "@echo [%~1] [%~2] [%~3]\r\n@findstr \"^\"\r\n");
    let out = run_process(&echo, &["plain".into(), "with space".into(), String::new()], "x\r\n", None, 10_000).unwrap();
    assert_eq!(out, "[plain] [with space] []\r\nx\r\n");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn program_failures_are_reported() {
    let d = temp_dir("fail");
    let e = run_process(&d.join("missing.exe"), &[], "", None, 1000).unwrap_err();
    assert!(e.starts_with("Cannot start missing.exe"), "{e}");

    let bad = script(&d, "bad.cmd", "@echo first problem 1>&2\r\n@echo second problem 1>&2\r\n@exit /b 3\r\n");
    let e = run_process(&bad, &[], "", None, 10_000).unwrap_err();
    assert_eq!(e, "bad.cmd failed (exit code 3):\nfirst problem \nsecond problem ");

    let quiet = script(&d, "quiet.cmd", "@exit /b 4\r\n");
    assert_eq!(run_process(&quiet, &[], "", None, 10_000).unwrap_err(), "quiet.cmd failed (exit code 4).");

    let silent = script(&d, "silent.cmd", "@rem nothing\r\n");
    assert_eq!(run_process(&silent, &[], "input", None, 10_000).unwrap_err(), "silent.cmd produced no output.");
    // No input and no output is fine.
    assert_eq!(run_process(&silent, &[], "", None, 10_000).unwrap(), "");

    std::fs::write(d.join("bytes.bin"), [0x61, 0xFF, 0x62]).unwrap();
    let binary = script(&d, "binary.cmd", "@type \"%~dp0bytes.bin\"\r\n");
    assert_eq!(run_process(&binary, &[], "", None, 10_000).unwrap_err(), "binary.cmd produced output that is not valid UTF-8.");

    let hang = script(&d, "hang.cmd", "@:loop\r\n@goto loop\r\n");
    let t = std::time::Instant::now();
    assert_eq!(run_process(&hang, &[], "", None, 300).unwrap_err(), "hang.cmd did not finish within 0 seconds.");
    assert!(t.elapsed().as_secs() < 5);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn programs_are_found_by_path_with_or_without_pathext() {
    use lightpad::platform::find_in_path;
    let d = temp_dir("find");
    let cmd = script(&d, "tool.cmd", "@echo off\r\n");
    let path = Some(d.clone().into_os_string());
    // Without PATHEXT the default extensions apply.
    assert_eq!(find_in_path("tool", path.clone(), None), Some(cmd.clone()));
    // A name with an extension, and a path given in full.
    assert_eq!(find_in_path("tool.cmd", path.clone(), None), Some(cmd.clone()));
    assert_eq!(find_in_path(cmd.to_str().unwrap(), None, None), Some(cmd.clone()));
    assert_eq!(find_in_path(d.join("tool").to_str().unwrap(), None, None), Some(cmd));
    assert_eq!(find_in_path("missing-tool", path, None), None);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn wide_strings_and_the_exe_path() {
    use lightpad::platform::{exe_path, from_wide, wide_os};
    let w = wide_os(std::ffi::OsStr::new("abc"));
    assert_eq!(w, [97, 98, 99, 0]);
    assert_eq!(from_wide(&w), "abc");
    assert_eq!(exe_path(), std::env::current_exe().unwrap());
}
