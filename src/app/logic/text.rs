//! Text helpers: indentation detection, selection overlay, titles, go-to-line, ranges, dates.

use std::path::Path;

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
