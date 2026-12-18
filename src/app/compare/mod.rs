//! Compare view: two tabs, files, unsaved documents or selections, side by side with
//! synchronized scrolling, added/deleted/modified colouring and intra-line highlights.

mod view;

use crate::diff::{DiffOptions, Hunk, HunkKind, char_diff};
use crate::ui::gfx::RectF;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

/// Changed character ranges of one line pair (left, right).
pub type CharRanges = (Vec<Range<usize>>, Vec<Range<usize>>);

#[derive(Clone, Debug, Default)]
pub struct Side {
    pub title: String,
    pub doc: Option<u64>,
    /// Char range of the document that is compared (a selection), or None for all.
    pub range: Option<Range<usize>>,
    pub path: Option<std::path::PathBuf>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub l: Option<usize>,
    pub r: Option<usize>,
    pub kind: HunkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareButton {
    IgnoreWs,
    IgnoreCase,
    Prev,
    Next,
    Refresh,
    Close,
}

#[derive(Default)]
pub struct CompareState {
    pub left: Side,
    pub right: Side,
    pub opts: DiffOptions,
    pub gen_: u64,
    pub rows: Vec<Row>,
    /// First row of each difference.
    pub diffs: Vec<usize>,
    pub left_lines: Vec<String>,
    pub right_lines: Vec<String>,
    pub scroll: f64,
    pub scroll_x: f32,
    pub computing: bool,
    pub millis: f64,
    pub char_cache: HashMap<usize, CharRanges>,
    pub hits: Vec<(RectF, CompareButton)>,
    pub current: Option<usize>,
    /// Both texts as ropes (one line per compared line), for screen readers.
    pub left_rope: ropey::Rope,
    pub right_rope: ropey::Rope,
    /// As last painted: the two panes, the gutter width and the text rows shown
    /// (row index, top).
    pub panes: [RectF; 2],
    pub gutter_w: f32,
    pub shown: Vec<(usize, f32)>,
}

impl CompareState {
    pub fn involves(&self, doc: u64) -> bool {
        self.left.doc == Some(doc) || self.right.doc == Some(doc)
    }

    /// Intra-line differences of a modified row (cached).
    pub fn char_ranges(&mut self, row: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        if let Some(c) = self.char_cache.get(&row) {
            return c.clone();
        }
        let r = self.rows[row];
        let res = match (r.kind, r.l, r.r) {
            (HunkKind::Modified, Some(a), Some(b)) => char_diff(&self.left_lines[a], &self.right_lines[b], self.opts),
            _ => (Vec::new(), Vec::new()),
        };
        self.char_cache.insert(row, res.clone());
        res
    }

    /// Rows of difference `i`: from its first row to the next difference or equal row.
    pub fn diff_rows(&self, i: usize) -> Range<usize> {
        let start = self.diffs[i];
        let stop = self.diffs.get(i + 1).copied().unwrap_or(self.rows.len());
        let end = (start..stop).find(|&r| self.rows[r].kind == HunkKind::Equal).unwrap_or(stop);
        start..end
    }

    /// A spoken description of difference `i`, such as "Changed: left lines 3 to 4, right line 3".
    pub fn describe_diff(&self, i: usize) -> String {
        let rows = &self.rows[self.diff_rows(i)];
        let lines = |side: &str, it: &mut dyn Iterator<Item = usize>| -> Option<String> {
            let v: Vec<usize> = it.collect();
            let (a, b) = (*v.first()? + 1, *v.last()? + 1);
            Some(if a == b { format!("{side} line {a}") } else { format!("{side} lines {a} to {b}") })
        };
        let left = lines("left", &mut rows.iter().filter_map(|r| r.l));
        let right = lines("right", &mut rows.iter().filter_map(|r| r.r));
        let kind = match rows.first().map(|r| r.kind) {
            Some(HunkKind::Added) => "Added",
            Some(HunkKind::Deleted) => "Deleted",
            _ => "Changed",
        };
        let parts: Vec<String> = [left, right].into_iter().flatten().collect();
        format!("{kind}: {}", parts.join(", "))
    }
}

/// Aligned rows from hunks.
pub fn rows_from_hunks(hunks: &[Hunk]) -> (Vec<Row>, Vec<usize>) {
    let mut rows = Vec::new();
    let mut diffs = Vec::new();
    for h in hunks {
        if h.kind != HunkKind::Equal {
            diffs.push(rows.len());
        }
        match h.kind {
            HunkKind::Equal => {
                for (a, b) in h.a.clone().zip(h.b.clone()) {
                    rows.push(Row { l: Some(a), r: Some(b), kind: HunkKind::Equal });
                }
            }
            HunkKind::Deleted => {
                for a in h.a.clone() {
                    rows.push(Row { l: Some(a), r: None, kind: HunkKind::Deleted });
                }
            }
            HunkKind::Added => {
                for b in h.b.clone() {
                    rows.push(Row { l: None, r: Some(b), kind: HunkKind::Added });
                }
            }
            HunkKind::Modified => {
                let n = h.a.len().max(h.b.len());
                for k in 0..n {
                    let l = (k < h.a.len()).then(|| h.a.start + k);
                    let r = (k < h.b.len()).then(|| h.b.start + k);
                    rows.push(Row { l, r, kind: HunkKind::Modified });
                }
            }
        }
    }
    (rows, diffs)
}

pub fn side_for_file(p: &Path) -> Result<Side, String> {
    let d = crate::encoding::read_file(p, None).map_err(|e| format!("Cannot open {}: {e}", p.display()))?;
    Ok(Side { title: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), doc: None, range: None, path: Some(p.to_path_buf()), text: d.rope.to_string() })
}
