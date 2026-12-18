//! Myers diff (linear-space, minimal for normal inputs), line hunks and intra-line char diff.

use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    pub ignore_whitespace: bool,
    pub ignore_case: bool,
}

/// A run of matching elements: `a[a..a+len] == b[b..b+len]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub a: usize,
    pub b: usize,
    pub len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkKind {
    Equal,
    /// Lines only on the left.
    Deleted,
    /// Lines only on the right.
    Added,
    /// Lines replaced (shown as modified, with char highlights).
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub kind: HunkKind,
    pub a: Range<usize>,
    pub b: Range<usize>,
}

/// Search effort above which the diff stops being strictly minimal (keeps huge, very different
/// inputs fast). Normal inputs never reach it.
const HEURISTIC_D: usize = 4096;

/// Matching runs between `a` and `b`, in order.
pub fn diff_slices<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Match> {
    let mut out = Vec::new();
    let big = a.len() + b.len() > 50_000;
    rec(a, b, 0, 0, &mut out, if big { HEURISTIC_D } else { usize::MAX });
    // Merge adjacent runs.
    let mut merged: Vec<Match> = Vec::with_capacity(out.len());
    for m in out.into_iter().filter(|m| m.len > 0) {
        if let Some(l) = merged.last_mut()
            && l.a + l.len == m.a
            && l.b + l.len == m.b
        {
            l.len += m.len;
            continue;
        }
        merged.push(m);
    }
    merged
}

fn rec<T: PartialEq>(a: &[T], b: &[T], ao: usize, bo: usize, out: &mut Vec<Match>, limit: usize) {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if p > 0 {
        out.push(Match { a: ao, b: bo, len: p });
    }
    let (a, b, ao, bo) = (&a[p..], &b[p..], ao + p, bo + p);
    let s = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let (a2, b2) = (&a[..a.len() - s], &b[..b.len() - s]);
    if !a2.is_empty() && !b2.is_empty() {
        let (x, y, u, v) = middle_snake(a2, b2, limit);
        rec(&a2[..x], &b2[..y], ao, bo, out, limit);
        if u > x {
            out.push(Match { a: ao + x, b: bo + y, len: u - x });
        }
        rec(&a2[u..], &b2[v..], ao + u, bo + v, out, limit);
    }
    if s > 0 {
        out.push(Match { a: ao + a2.len(), b: bo + b2.len(), len: s });
    }
}

/// Finds the middle snake of an optimal path: returns (x, y, u, v), the snake from (x, y) to
/// (u, v). Both inputs are non-empty and share no common prefix or suffix.
fn middle_snake<T: PartialEq>(a: &[T], b: &[T], limit: usize) -> (usize, usize, usize, usize) {
    let mut s = SnakeSearch::new(a, b);
    // Myers: the paths always meet by d = max, so the loop always returns.
    let mut d = 0isize;
    loop {
        if let Some(snake) = s.forward(d) {
            return snake;
        }
        if let Some(snake) = s.backward(d) {
            return snake;
        }
        // Give up minimality: split at the furthest forward point.
        if d as usize >= limit
            && let Some((x, y)) = furthest_forward(&s.vf, d, s.off, s.n, s.m)
        {
            return (x, y, x, y);
        }
        debug_assert!(d <= s.max, "middle snake not found");
        d += 1;
    }
}

/// Myers' search from both ends: `vf[k]` / `vb[k]` hold the furthest x reached on diagonal k
/// forward and backward (on the reversed sequences).
struct SnakeSearch<'a, T> {
    a: &'a [T],
    b: &'a [T],
    n: isize,
    m: isize,
    delta: isize,
    odd: bool,
    max: isize,
    off: isize,
    vf: Vec<isize>,
    vb: Vec<isize>,
}

impl<'a, T: PartialEq> SnakeSearch<'a, T> {
    fn new(a: &'a [T], b: &'a [T]) -> Self {
        let (n, m) = (a.len() as isize, b.len() as isize);
        let delta = n - m;
        let max = (n + m + 1) / 2;
        let size = (2 * max + 3) as usize;
        SnakeSearch { a, b, n, m, delta, odd: delta & 1 != 0, max, off: max + 1, vf: vec![0; size], vb: vec![0; size] }
    }

    #[inline]
    fn ix(&self, k: isize) -> usize {
        (k + self.off) as usize
    }

    /// The x a d-path reaches on diagonal k before following its snake.
    #[inline]
    fn start_x(&self, v: &[isize], k: isize, d: isize) -> isize {
        if k == -d || (k != d && v[self.ix(k - 1)] < v[self.ix(k + 1)]) { v[self.ix(k + 1)] } else { v[self.ix(k - 1)] + 1 }
    }

    /// Extends the forward d-paths; with an odd delta, the snake where they overlap a backward
    /// path.
    fn forward(&mut self, d: isize) -> Option<(usize, usize, usize, usize)> {
        let (n, m) = (self.n, self.m);
        let mut k = -d;
        while k <= d {
            let mut x = self.start_x(&self.vf, k, d);
            let mut y = x - k;
            let (x0, y0) = (x, y);
            while x < n && y < m && self.a[x as usize] == self.b[y as usize] {
                x += 1;
                y += 1;
            }
            let i = self.ix(k);
            self.vf[i] = x;
            let kr = self.delta - k;
            if self.odd && kr > -d && kr < d && x + self.vb[self.ix(kr)] >= n {
                return Some((x0 as usize, y0 as usize, x as usize, y as usize));
            }
            k += 2;
        }
        None
    }

    /// Extends the backward d-paths; with an even delta, the snake where they overlap a
    /// forward path (in forward coordinates).
    fn backward(&mut self, d: isize) -> Option<(usize, usize, usize, usize)> {
        let (n, m) = (self.n, self.m);
        let mut k = -d;
        while k <= d {
            let mut x = self.start_x(&self.vb, k, d);
            let mut y = x - k;
            let (x0, y0) = (x, y);
            while x < n && y < m && self.a[(n - 1 - x) as usize] == self.b[(m - 1 - y) as usize] {
                x += 1;
                y += 1;
            }
            let i = self.ix(k);
            self.vb[i] = x;
            let kf = self.delta - k;
            if !self.odd && kf >= -d && kf <= d && x + self.vf[self.ix(kf)] >= n {
                return Some(((n - x) as usize, (m - y) as usize, (n - x0) as usize, (m - y0) as usize));
            }
            k += 2;
        }
        None
    }
}

/// The furthest point the forward search reached (not the end), if it left the start.
fn furthest_forward(vf: &[isize], d: isize, off: isize, n: isize, m: isize) -> Option<(usize, usize)> {
    let mut best = (0isize, 0isize);
    let mut k = -d;
    while k <= d {
        let x = vf[(k + off) as usize].min(n);
        let y = (x - k).clamp(0, m);
        if x + y > best.0 + best.1 && !(x == n && y == m) {
            best = (x, y);
        }
        k += 2;
    }
    (best.0 + best.1 > 0).then_some((best.0 as usize, best.1 as usize))
}

/// Number of inserted + deleted elements implied by `matches`.
pub fn edit_distance(a_len: usize, b_len: usize, matches: &[Match]) -> usize {
    let common: usize = matches.iter().map(|m| m.len).sum();
    a_len + b_len - 2 * common
}

fn normalize(line: &str, o: DiffOptions) -> String {
    let mut s: String = if o.ignore_whitespace { line.chars().filter(|c| !c.is_whitespace()).collect() } else { line.to_string() };
    if o.ignore_case {
        s = s.to_lowercase();
    }
    s
}

/// Interns lines to integers so comparisons are cheap.
fn intern<'a>(lines: &[&'a str], map: &mut HashMap<std::borrow::Cow<'a, str>, u32>, o: DiffOptions) -> Vec<u32> {
    lines
        .iter()
        .map(|l| {
            let key: std::borrow::Cow<'a, str> = if o.ignore_whitespace || o.ignore_case { normalize(l, o).into() } else { (*l).into() };
            let n = map.len() as u32;
            *map.entry(key).or_insert(n)
        })
        .collect()
}

/// Line diff as hunks covering both inputs completely.
pub fn diff_lines(a: &[&str], b: &[&str], o: DiffOptions) -> Vec<Hunk> {
    let mut map = HashMap::new();
    let ia = intern(a, &mut map, o);
    let ib = intern(b, &mut map, o);
    let matches = diff_slices(&ia, &ib);
    hunks_from_matches(&matches, a.len(), b.len())
}

pub fn hunks_from_matches(matches: &[Match], a_len: usize, b_len: usize) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let (mut ai, mut bi) = (0, 0);
    let push_gap = |hunks: &mut Vec<Hunk>, a: Range<usize>, b: Range<usize>| {
        let kind = match (a.is_empty(), b.is_empty()) {
            (true, true) => return,
            (false, true) => HunkKind::Deleted,
            (true, false) => HunkKind::Added,
            (false, false) => HunkKind::Modified,
        };
        hunks.push(Hunk { kind, a, b });
    };
    for m in matches {
        push_gap(&mut hunks, ai..m.a, bi..m.b);
        hunks.push(Hunk { kind: HunkKind::Equal, a: m.a..m.a + m.len, b: m.b..m.b + m.len });
        ai = m.a + m.len;
        bi = m.b + m.len;
    }
    push_gap(&mut hunks, ai..a_len, bi..b_len);
    hunks
}

/// Char ranges (in chars) that differ between two lines: (ranges in a, ranges in b).
pub fn char_diff(a: &str, b: &str, o: DiffOptions) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let fold = |s: &str| -> Vec<char> { if o.ignore_case { s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect() } else { s.chars().collect() } };
    let ca = fold(a);
    let cb = fold(b);
    if ca.len() * cb.len() > 50_000_000 {
        return (std::iter::once(0..ca.len()).collect(), std::iter::once(0..cb.len()).collect());
    }
    let matches = diff_slices(&ca, &cb);
    let (mut ra, mut rb) = (Vec::new(), Vec::new());
    let (mut ai, mut bi) = (0, 0);
    for m in matches.iter().chain(std::iter::once(&Match { a: ca.len(), b: cb.len(), len: 0 })) {
        if m.a > ai {
            ra.push(ai..m.a);
        }
        if m.b > bi {
            rb.push(bi..m.b);
        }
        ai = m.a + m.len;
        bi = m.b + m.len;
    }
    if o.ignore_whitespace {
        ra.retain(|r| !ca[r.clone()].iter().all(|c| c.is_whitespace()));
        rb.retain(|r| !cb[r.clone()].iter().all(|c| c.is_whitespace()));
    }
    (ra, rb)
}
