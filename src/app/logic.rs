//! Pure application logic, extracted from `App` so it can be unit-tested: argument parsing,
//! tab-strip layout, status-bar items, window title, go-to-line parsing, format ranges.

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

/// Horizontal placement of one tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSlot {
    pub x: f32,
    pub w: f32,
}

pub const TAB_MIN_W: f32 = 64.0;
pub const TAB_MAX_W: f32 = 220.0;
pub const TAB_PAD: f32 = 12.0;
pub const TAB_CLOSE_W: f32 = 20.0;
pub const NEW_TAB_W: f32 = 30.0;
/// Room kept at the right end of the tab bar for the Markdown preview toggle.
pub const PREVIEW_BUTTON_W: f32 = 36.0;

/// Lays out tabs given their title widths. Tabs shrink (down to `TAB_MIN_W`) to fit
/// `avail`; beyond that the strip scrolls so the active tab stays visible.
/// Returns slots (x relative to the strip start, after scrolling) and the scroll offset.
pub fn layout_tabs(title_widths: &[f32], avail: f32, active: usize, scroll: f32) -> (Vec<TabSlot>, f32) {
    let natural: Vec<f32> = title_widths.iter().map(|w| (w + 2.0 * TAB_PAD + TAB_CLOSE_W).clamp(TAB_MIN_W, TAB_MAX_W)).collect();
    let total: f32 = natural.iter().sum();
    let room = (avail - NEW_TAB_W).max(TAB_MIN_W);
    let widths: Vec<f32> = if total <= room {
        natural
    } else {
        // Shrink the widest tabs first (water-filling).
        let mut lo = TAB_MIN_W;
        let mut hi = TAB_MAX_W;
        for _ in 0..30 {
            let cap = (lo + hi) / 2.0;
            let s: f32 = natural.iter().map(|w| w.min(cap)).sum();
            if s > room { hi = cap } else { lo = cap }
        }
        let cap = lo.max(TAB_MIN_W);
        natural.iter().map(|w| w.min(cap)).collect()
    };
    let total: f32 = widths.iter().sum();
    let mut scroll = scroll.clamp(0.0, (total - room).max(0.0));
    let start: f32 = widths[..active.min(widths.len())].iter().sum();
    if let Some(w) = widths.get(active) {
        if start < scroll {
            scroll = start;
        } else if start + w > scroll + room {
            scroll = start + w - room;
        }
    }
    let mut x = -scroll;
    let slots = widths
        .iter()
        .map(|&w| {
            let s = TabSlot { x, w };
            x += w;
            s
        })
        .collect();
    (slots, scroll)
}

/// Index of the tab under `x`, if any.
pub fn tab_at(slots: &[TabSlot], x: f32) -> Option<usize> {
    slots.iter().position(|s| x >= s.x && x < s.x + s.w)
}

/// Where a dragged tab should move to, given the pointer x.
pub fn drop_index(slots: &[TabSlot], from: usize, x: f32) -> usize {
    let mut to = from;
    for (i, s) in slots.iter().enumerate() {
        let mid = s.x + s.w / 2.0;
        if i < from && x < mid {
            to = to.min(i);
        }
        if i > from && x > mid {
            to = i;
        }
    }
    to
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Message,
    Position,
    Selection,
    Chars,
    Indent,
    Encoding,
    LineEnding,
    Language,
    Wrap,
    Modified,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusItem {
    pub kind: StatusKind,
    pub text: String,
}

/// Inputs for the status bar.
pub struct StatusInfo<'a> {
    pub line: usize,
    pub col: usize,
    pub sel_chars: usize,
    pub sel_lines: usize,
    pub carets: usize,
    pub total_chars: usize,
    /// (spaces, size)
    pub indent: (bool, usize),
    pub encoding: &'a str,
    pub line_ending: &'a str,
    pub language: &'a str,
    pub wrap: bool,
    pub modified: bool,
    pub message: &'a str,
}

/// Status bar items, left to right (the message first).
pub fn status_items(s: &StatusInfo) -> Vec<StatusItem> {
    let mut v = Vec::new();
    v.push(StatusItem { kind: StatusKind::Message, text: s.message.to_string() });
    v.push(StatusItem { kind: StatusKind::Position, text: format!("Ln {}, Col {}", s.line + 1, s.col + 1) });
    let sel = if s.carets > 1 {
        format!("{} carets", s.carets)
    } else if s.sel_chars > 0 {
        if s.sel_lines > 1 { format!("Sel {} ({} lines)", s.sel_chars, s.sel_lines) } else { format!("Sel {}", s.sel_chars) }
    } else {
        String::new()
    };
    v.push(StatusItem { kind: StatusKind::Selection, text: sel });
    v.push(StatusItem { kind: StatusKind::Chars, text: format!("{} chars", group_thousands(s.total_chars)) });
    let (spaces, size) = s.indent;
    v.push(StatusItem { kind: StatusKind::Indent, text: if spaces { format!("Spaces: {size}") } else { format!("Tab Size: {size}") } });
    v.push(StatusItem { kind: StatusKind::Encoding, text: s.encoding.to_string() });
    v.push(StatusItem { kind: StatusKind::LineEnding, text: s.line_ending.to_string() });
    v.push(StatusItem { kind: StatusKind::Language, text: s.language.to_string() });
    v.push(StatusItem { kind: StatusKind::Wrap, text: if s.wrap { "Wrap".into() } else { "No Wrap".into() } });
    v.push(StatusItem { kind: StatusKind::Modified, text: if s.modified { "Modified".into() } else { "Saved".into() } });
    v
}

/// The indentation a text uses: (spaces, size), from its indented lines (`None` when no
/// line is indented). Tabs win when more lines start with a tab; the size of space
/// indentation is the most common step between the indents of consecutive lines.
pub fn detect_indent<'a>(lines: impl Iterator<Item = &'a str>, tab_size: usize) -> Option<(bool, usize)> {
    let (mut tab_lines, mut space_lines) = (0usize, 0usize);
    let mut steps = [0usize; 9];
    let mut prev = 0usize;
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tab_lines += 1;
            continue;
        }
        let n = line.len() - line.trim_start_matches(' ').len();
        if n > 0 {
            space_lines += 1;
        }
        let step = n.abs_diff(prev);
        if (1..=8).contains(&step) {
            steps[step] += 1;
        }
        prev = n;
    }
    if tab_lines == 0 && space_lines == 0 {
        return None;
    }
    if tab_lines > space_lines {
        return Some((false, tab_size));
    }
    // Ties go to the larger step (2 + 4 alternating is 4-space code with 2-space continuations
    // less often than the reverse), except a single space, which is rarely an indent.
    let best = (2..=8).max_by_key(|&k| steps[k]).filter(|&k| steps[k] > 0).unwrap_or(if steps[1] > 0 { 1 } else { tab_size });
    Some((true, best))
}

/// Recolours the `selected` byte ranges (sorted, not overlapping) of a line's syntax `spans`
/// with `Tok::Selected`, so selected text keeps its contrast on the selection background.
pub fn overlay_selected(spans: &[crate::syntax::Span], selected: &[(u32, u32)]) -> Vec<crate::syntax::Span> {
    use crate::syntax::{Span, Tok};
    let mut out = Vec::new();
    for s in spans {
        let mut start = s.start;
        for &(a, b) in selected.iter().filter(|&&(a, b)| a < b && a < s.end && b > s.start) {
            if a > start {
                out.push(Span { start, end: a, tok: s.tok });
            }
            start = start.max(b);
        }
        if start < s.end {
            out.push(Span { start, end: s.end, tok: s.tok });
        }
    }
    out.extend(selected.iter().filter(|(a, b)| a < b).map(|&(a, b)| Span { start: a, end: b, tok: Tok::Selected }));
    out.sort_by_key(|s| s.start);
    out
}

pub fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Window title: "● name - path - Lightpad".
pub fn window_title(title: &str, path: Option<&Path>, dirty: bool) -> String {
    let mark = if dirty { "● " } else { "" };
    match path.and_then(|p| p.parent()) {
        Some(dir) if !dir.as_os_str().is_empty() => format!("{mark}{title} - {} - Lightpad", dir.display()),
        _ => format!("{mark}{title} - Lightpad"),
    }
}

/// Parses "line", "line:col" or "line,col" (1-based) into 0-based (line, col).
pub fn parse_goto(s: &str) -> Option<(usize, Option<usize>)> {
    let s = s.trim();
    let (l, c) = match s.split_once([':', ',']) {
        Some((l, c)) => (l.trim(), Some(c.trim())),
        None => (s, None),
    };
    let line: usize = l.parse().ok()?;
    let col = match c {
        Some(c) if !c.is_empty() => Some(c.parse::<usize>().ok()?.max(1) - 1),
        _ => None,
    };
    Some((line.max(1) - 1, col))
}

/// Char range to format: the selected whole lines, or everything.
pub fn format_range(
    sel: Option<(usize, usize)>,
    line_start: &dyn Fn(usize) -> usize,
    line_of: &dyn Fn(usize) -> usize,
    len: usize,
    line_full_end: &dyn Fn(usize) -> usize,
) -> (usize, usize) {
    match sel {
        Some((a, b)) if b > a => {
            let l0 = line_of(a);
            let mut l1 = line_of(b);
            if l1 > l0 && b == line_start(l1) {
                l1 -= 1;
            }
            (line_start(l0), line_full_end(l1))
        }
        _ => (0, len),
    }
}

/// Minimal line-level replacement: given old and new text, returns (start line, end line
/// exclusive in old, replacement lines) covering only lines that changed.
pub fn changed_lines<'a>(old: &[&str], new: &'a [&'a str]) -> Option<(usize, usize, &'a [&'a str])> {
    let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if pre == old.len() && pre == new.len() {
        return None;
    }
    let max_suf = old.len().min(new.len()) - pre;
    let suf = old.iter().rev().zip(new.iter().rev()).take(max_suf).take_while(|(a, b)| a == b).count();
    Some((pre, old.len() - suf, &new[pre..new.len() - suf]))
}

/// Maps a caret (line, column) through a line-level replacement.
pub fn remap_caret(line: usize, col: usize, start: usize, old_end: usize, new_len: usize) -> (usize, usize) {
    if line < start {
        (line, col)
    } else if line >= old_end {
        (line + new_len - (old_end - start), col)
    } else {
        // Inside the changed block: keep the relative line, clamp to the new block.
        let rel = (line - start).min(new_len.saturating_sub(1));
        (start + rel, col)
    }
}

/// Date/time text inserted by F5 (like Notepad: "h:mm AM/PM M/D/YYYY" in ISO style here).
pub fn datetime_text(t: (u16, u16, u16, u16, u16, u16)) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.0, t.1, t.2, t.3, t.4, t.5)
}

/// Untitled number for a new tab: the smallest positive number not in use.
pub fn next_untitled(used: &[u32]) -> u32 {
    (1..).find(|n| !used.contains(n)).unwrap()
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
