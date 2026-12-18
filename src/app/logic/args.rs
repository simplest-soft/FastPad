//! Command-line arguments, the instance key, paths sent to a running instance, command lines.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    pub files: Vec<PathBuf>,
    pub bench_startup: Option<PathBuf>,
    pub bench_interaction: Option<PathBuf>,
    pub dump_session: Option<PathBuf>,
    /// Ignore the single-instance check (benchmarks, tests).
    pub new_instance: bool,
    pub errors: Vec<String>,
}

/// Parses command-line arguments (without the program name). Relative paths are resolved
/// against `cwd`.
pub fn parse_args(args: &[String], cwd: &Path) -> Args {
    let mut a = Args::default();
    let mut it = args.iter().peekable();
    let abs = |p: &str| -> PathBuf {
        let pb = PathBuf::from(p.trim_matches('"'));
        if pb.is_absolute() { pb } else { cwd.join(pb) }
    };
    let mut only_files = false;
    while let Some(arg) = it.next() {
        if only_files || !arg.starts_with("--") {
            if !arg.is_empty() {
                a.files.push(abs(arg));
            }
            continue;
        }
        let mut take = |name: &str| -> Option<PathBuf> {
            match it.next() {
                Some(v) => Some(abs(v)),
                None => {
                    a.errors.push(format!("{name} needs an output file"));
                    None
                }
            }
        };
        match arg.as_str() {
            "--" => only_files = true,
            "--bench-startup" => {
                a.bench_startup = take("--bench-startup");
                a.new_instance = true;
            }
            "--bench-interaction" => {
                a.bench_interaction = take("--bench-interaction");
                a.new_instance = true;
            }
            "--dump-session" => a.dump_session = take("--dump-session"),
            "--new-instance" => a.new_instance = true,
            other => a.errors.push(format!("Unknown option {other}")),
        }
    }
    a
}

/// Identifies the instance that owns a data folder: copies with different data folders (an
/// installed and a portable copy, tests, benchmarks) never forward files to each other.
/// FNV-1a over the case-folded path, which is stable across runs and builds.
pub fn instance_key(data_dir: &Path) -> u64 {
    let s = data_dir.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase().replace('/', "\\");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // Never zero: GetPropW returns 0 for "no property".
    h.max(1)
}

/// Encodes file paths for WM_COPYDATA (UTF-16, NUL separated).
pub fn encode_paths(paths: &[PathBuf]) -> Vec<u16> {
    let mut v = Vec::new();
    for p in paths {
        v.extend(p.to_string_lossy().encode_utf16());
        v.push(0);
    }
    v
}

pub fn decode_paths(data: &[u16]) -> Vec<PathBuf> {
    data.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| PathBuf::from(String::from_utf16_lossy(s))).collect()
}

/// Splits a "program arg arg" command line (with double quotes) into parts.
pub fn split_command(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    let mut has = false;
    for c in cmd.chars() {
        match c {
            '"' => {
                in_q = !in_q;
                has = true;
            }
            ' ' | '\t' if !in_q => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            _ => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}
