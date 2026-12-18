//! The shell (opening documents, revealing files) and external processes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Opens a URL (http, https, mailto only) or a file with the default handler.
pub fn shell_open(target: &str) -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::record_open(target);
        true
    }
    #[cfg(not(feature = "testkit"))]
    {
        use super::wide;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;
        let t = wide(target);
        let op = wide("open");
        let r = unsafe { ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(t.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        r.0 as isize > 32
    }
}

/// Opens Explorer with the file selected.
pub fn reveal_in_explorer(path: &Path) -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::record_open(&format!("explorer:{}", path.display()));
        true
    }
    #[cfg(not(feature = "testkit"))]
    {
        std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn().is_ok()
    }
}

// ------------------------------------------------------------------ external processes

/// Runs a command line with `input` on stdin in `cwd`; returns stdout or an error message.
/// Tests: a queued fake process answer stands in for a program that is not on PATH.
pub fn fake_program_queued() -> bool {
    #[cfg(feature = "testkit")]
    {
        crate::testkit::next_is_process()
    }
    #[cfg(not(feature = "testkit"))]
    {
        false
    }
}

pub fn run_filter(program: &Path, args: &[String], input: &str, cwd: Option<&Path>, timeout_ms: u64) -> Result<String, String> {
    #[cfg(feature = "testkit")]
    {
        let _ = (cwd, timeout_ms);
        crate::testkit::take_process(program, args, input)
    }
    #[cfg(not(feature = "testkit"))]
    {
        run_process(program, args, input, cwd, timeout_ms)
    }
}

/// Real process execution (also used by tests that exercise it directly).
pub fn run_process(program: &Path, args: &[String], input: &str, cwd: Option<&Path>, timeout_ms: u64) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let name = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = program.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut cmd = if ext == "cmd" || ext == "bat" {
        // npm shims: run through cmd.exe.
        let mut c = Command::new("cmd.exe");
        let mut line = format!("\"{}\"", program.display());
        for a in args {
            line.push(' ');
            line.push_str(&quote_arg(a));
        }
        c.arg("/d").arg("/s").arg("/c").raw_arg(format!("\"{line}\""));
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };
    if let Some(d) = cwd
        && d.is_dir()
    {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("Cannot start {name}: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let data = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let rd_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let rd_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = err.read_to_end(&mut v);
        v
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed().as_millis() as u64 > timeout_ms {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name} did not finish within {} seconds.", timeout_ms / 1000));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let _ = writer.join();
    let stdout = rd_out.join().unwrap_or_default();
    let stderr = rd_err.join().unwrap_or_default();
    if !status.success() {
        let msg = String::from_utf8_lossy(&stderr);
        let first: Vec<&str> = msg.lines().filter(|l| !l.trim().is_empty()).take(6).collect();
        let code = status.code().unwrap_or(-1);
        return Err(if first.is_empty() { format!("{name} failed (exit code {code}).") } else { format!("{name} failed (exit code {code}):\n{}", first.join("\n")) });
    }
    if stdout.is_empty() && !input.is_empty() {
        return Err(format!("{name} produced no output."));
    }
    String::from_utf8(stdout).map_err(|_| format!("{name} produced output that is not valid UTF-8."))
}

fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"', '&', '|', '<', '>', '^']) {
        return a.to_string();
    }
    format!("\"{}\"", a.replace('"', "\\\""))
}

/// Finds an executable through PATH and PATHEXT.
pub fn find_in_path(name: &str, path_var: Option<OsString>, pathext: Option<OsString>) -> Option<PathBuf> {
    let p = Path::new(name);
    let exts: Vec<String> = pathext
        .map(|e| e.to_string_lossy().split(';').filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase()).collect())
        .unwrap_or_else(|| vec![".com".into(), ".exe".into(), ".bat".into(), ".cmd".into()]);
    let candidates = |dir: &Path| -> Option<PathBuf> {
        let base = dir.join(name);
        if p.extension().is_some() && base.is_file() {
            return Some(base);
        }
        for e in &exts {
            let c = dir.join(format!("{name}{e}"));
            if c.is_file() {
                return Some(c);
            }
        }
        None
    };
    if p.is_absolute() || name.contains(['\\', '/']) {
        return candidates(p.parent().unwrap_or(Path::new("."))).or_else(|| p.is_file().then(|| p.to_path_buf()));
    }
    let path_var = path_var?;
    std::env::split_paths(&path_var).find_map(|d| candidates(&d))
}
