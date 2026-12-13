//! Accessibility: what Lightpad exposes to screen readers and other assistive technology
//! through Microsoft UI Automation (UIA).
//!
//! Lightpad draws its own UI, so Windows cannot see its controls. After each paint the app
//! describes them in a [`Snapshot`]: a tree of [`Node`]s (tabs, find bar, editor, status bar...)
//! with names, roles, states and positions, plus the text of the editor and the preview.
//! The UIA providers in [`uia`] answer clients from that snapshot on UIA's own threads, and
//! queue what clients ask for ([`Action`]) for the UI thread, which is woken with
//! [`WM_APP_A11Y`].

pub mod text;
// UIA constants keep their Windows names (matched in patterns).
#[allow(non_upper_case_globals)]
pub mod uia;

use crate::ui::gfx::RectF;
use ropey::Rope;
use std::sync::{Arc, Mutex};

/// Posted to the window when UIA clients have queued actions.
pub const WM_APP_A11Y: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 40;

/// Sent (with a timeout) from UIA threads to ask the UI thread for exact text positions. The
/// question is in [`Shared::query`] under the token in WPARAM (never a pointer: other processes
/// can send this message too).
pub const WM_APP_A11Y_QUERY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 41;

/// A question only the UI thread can answer exactly (it has the text layouts).
#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    /// Rectangles (client DIPs) of characters `a..b` of a document node.
    Rects(u32, usize, usize),
    /// The character at a client point (DIPs) of a document node.
    Point(u32, f32, f32),
    /// Text colour runs (syntax colours) of characters `a..b` of a document node.
    Runs(u32, usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Rects(Vec<RectF>),
    Pos(usize),
    /// (start, end, COLORREF), in order, covering the range asked for.
    Runs(Vec<(usize, usize, u32)>),
}

/// Node id of the window itself (the tree's root).
pub const ROOT: u32 = 0;

/// The role of a node, mapped to a UIA control type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A container (find bar, shortcuts editor).
    Group,
    /// The tab strip.
    TabList,
    TabItem,
    Button,
    /// A two-state button (find options, preview).
    Toggle,
    /// A one-line text field.
    Edit,
    /// Read-only text (status bar items).
    Text,
    /// Multi-line text with the text pattern (editor, preview).
    Document,
    /// A link (Markdown preview).
    Hyperlink,
    StatusBar,
    List,
    ListItem,
}

/// One element of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Stable while the element exists; unique in the snapshot.
    pub id: u32,
    pub parent: u32,
    pub role: Role,
    pub name: String,
    /// Field text (Edit), or extra text read after the name.
    pub value: String,
    /// Keyboard shortcut, as Windows shows it ("Alt+C").
    pub accel: String,
    /// Extra description (UIA HelpText).
    pub help: String,
    /// Client area position in DIPs.
    pub rect: RectF,
    /// Toggled (Toggle), selected (TabItem, ListItem).
    pub on: bool,
    /// Unsaved changes (TabItem).
    pub modified: bool,
    pub focusable: bool,
    /// Index into [`Snapshot::texts`] (Document).
    pub text: Option<usize>,
}

impl Node {
    pub fn new(id: u32, parent: u32, role: Role, name: impl Into<String>, rect: RectF) -> Node {
        Node {
            id,
            parent,
            role,
            name: name.into(),
            value: String::new(),
            accel: String::new(),
            help: String::new(),
            rect,
            on: false,
            modified: false,
            focusable: matches!(role, Role::Edit | Role::Document | Role::TabItem | Role::ListItem | Role::Hyperlink),
            text: None,
        }
    }
}

/// Visible geometry of a document, to place text ranges on screen. Positions are
/// approximate for proportional glyphs (wide characters, emoji): the editor is monospaced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextGeom {
    /// The text area (client DIPs).
    pub area: RectF,
    /// Visible lines: first character, characters, top (client DIPs), rows when wrapped.
    pub lines: Vec<(usize, usize, f32, u32)>,
    /// Left of column 0.
    pub x0: f32,
    pub char_w: f32,
    pub line_h: f32,
    /// Columns per row when lines wrap.
    pub wrap_cols: Option<usize>,
    pub tab_width: usize,
    /// A tab is always `tab_width` columns (compare view), not up to the next tab stop.
    pub fixed_tabs: bool,
    /// Exact left edges of every character boundary of a one-line text (fields), used instead
    /// of the monospaced grid.
    pub xs: Option<Vec<f32>>,
}

impl TextGeom {
    /// Rectangles (client DIPs) covering `[a, b)` on visible lines, clipped to the area.
    pub fn rects(&self, rope: &Rope, a: usize, b: usize) -> Vec<RectF> {
        let mut out = Vec::new();
        for &(start, chars, top, rows) in &self.lines {
            let end = start + chars;
            let (s, e) = if a == b {
                if a < start || a > end {
                    continue;
                }
                (a, a)
            } else {
                if b <= start || a > end {
                    continue;
                }
                (a.max(start), b.min(end))
            };
            if let Some(xs) = &self.xs {
                let x = |c: usize| xs[c.min(xs.len().saturating_sub(1))];
                let (l, r) = (x(s - start), x(e - start));
                let r = if r - l < 1.0 { l + 1.0 } else { r };
                let rect = RectF::new(l.max(self.area.l), top.max(self.area.t), r.min(self.area.r), (top + self.line_h).min(self.area.b));
                if rect.r > rect.l && rect.b > rect.t {
                    out.push(rect);
                }
                continue;
            }
            let cols = self.cols(rope, start, chars);
            let (c0, c1) = (cols[s - start], cols[e - start]);
            let cut = self.wrap_cols.unwrap_or(usize::MAX).max(1);
            let last_row = rows.max(1) as usize - 1;
            let r0 = (c0 / cut).min(last_row);
            let r1 = (c1.saturating_sub(usize::from(c1 > c0)) / cut).min(last_row).max(r0);
            for row in r0..=r1 {
                let from = if row == r0 { c0.saturating_sub(row * cut) } else { 0 };
                let to = if row == r1 { c1.saturating_sub(row * cut) } else { cut };
                let l = self.x0 + from as f32 * self.char_w;
                let w = (to.saturating_sub(from) as f32 * self.char_w).max(1.0);
                let t = top + row as f32 * self.line_h;
                let r = RectF::new(l.max(self.area.l), t.max(self.area.t), (l + w).min(self.area.r), (t + self.line_h).min(self.area.b));
                if r.r > r.l && r.b > r.t {
                    out.push(r);
                }
            }
        }
        out
    }

    /// Display column of each character boundary of a line (tabs expanded).
    fn cols(&self, rope: &Rope, start: usize, chars: usize) -> Vec<usize> {
        let mut v = Vec::with_capacity(chars + 1);
        let mut c = 0;
        v.push(0);
        for ch in rope.slice(start..(start + chars).min(rope.len_chars())).chars() {
            let tw = self.tab_width.max(1);
            c += match ch {
                '\t' if self.fixed_tabs => tw,
                '\t' => tw - c % tw,
                _ => 1,
            };
            v.push(c);
        }
        while v.len() < chars + 1 {
            v.push(c);
        }
        v
    }

    /// The character nearest to a client point, if it is on a visible line.
    pub fn pos_at(&self, rope: &Rope, x: f32, y: f32) -> Option<usize> {
        let &(start, chars, top, _) = self.lines.iter().find(|&&(_, _, top, rows)| y >= top && y < top + rows.max(1) as f32 * self.line_h)?;
        if let Some(xs) = &self.xs {
            let i = xs.iter().position(|&b| b >= x).unwrap_or(xs.len().saturating_sub(1));
            // The nearer boundary.
            let i = if i > 0 && x - xs[i - 1] < xs[i] - x { i - 1 } else { i };
            return Some(start + i.min(chars));
        }
        let row = ((y - top) / self.line_h) as usize;
        let target = row * self.wrap_cols.unwrap_or(0) + ((x - self.x0) / self.char_w).round().max(0.0) as usize;
        let cols = self.cols(rope, start, chars);
        Some(start + cols.iter().position(|&c| c >= target).unwrap_or(chars))
    }
}

/// Text exposed with the text pattern.
#[derive(Clone, Debug, Default)]
pub struct DocText {
    pub rope: Rope,
    /// Selections as (start, end) character ranges; the first is the primary one.
    pub selections: Vec<(usize, usize)>,
    /// Caret (primary selection head).
    pub caret: usize,
    pub read_only: bool,
    pub geom: TextGeom,
    /// Changes with every edit (for text-changed events).
    pub version: u64,
    /// Text attributes (the same for the whole text).
    pub font: String,
    /// In points.
    pub font_size: f64,
    /// COLORREF values.
    pub fg: u32,
    pub bg: u32,
    /// The UI thread can give exact positions ([`Query`]).
    pub exact: bool,
}

/// Everything UIA clients can see, rebuilt after each paint.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub nodes: Vec<Node>,
    pub texts: Vec<DocText>,
    /// The node with keyboard focus (when the window has focus).
    pub focus: u32,
    /// Device pixels per DIP.
    pub scale: f32,
}

impl Snapshot {
    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn children(&self, id: u32) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(move |n| n.parent == id && n.id != ROOT)
    }

    /// The next or previous sibling of `id`.
    pub fn sibling(&self, id: u32, next: bool) -> Option<u32> {
        let parent = self.node(id)?.parent;
        let sibs: Vec<u32> = self.children(parent).map(|n| n.id).collect();
        let i = sibs.iter().position(|&s| s == id)?;
        if next { sibs.get(i + 1).copied() } else { i.checked_sub(1).map(|j| sibs[j]) }
    }

    /// The deepest node containing a client point (DIPs).
    pub fn hit(&self, x: f32, y: f32) -> u32 {
        let mut at = ROOT;
        'down: loop {
            for n in self.children(at) {
                if n.rect.contains(x, y) {
                    at = n.id;
                    continue 'down;
                }
            }
            return at;
        }
    }

    pub fn text_of(&self, id: u32) -> Option<&DocText> {
        self.node(id).and_then(|n| n.text).and_then(|i| self.texts.get(i))
    }
}

/// A request from a UIA client, carried out on the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Click a button, flip a toggle, select a tab or list item.
    Invoke(u32),
    /// Give keyboard focus to a node.
    Focus(u32),
    /// Replace a field's text.
    SetValue(u32, String),
    /// Select a character range in a document (start, end).
    Select(u32, usize, usize),
    /// Scroll a document to show a character.
    ScrollTo(u32, usize),
}

/// Something to tell UIA clients, raised from [`WM_APP_A11Y`] (never while the app state is
/// borrowed: raising events can dispatch window messages).
#[derive(Debug, PartialEq)]
pub enum Event {
    Changes(Changes),
    Announce(String),
}

/// State shared between the UI thread and UIA's threads.
#[derive(Default)]
pub struct Shared {
    pub snap: Snapshot,
    pub actions: Vec<Action>,
    pub events: Vec<Event>,
    /// A [`WM_APP_A11Y`] is on its way.
    pub posted: bool,
    /// The window (as an integer: HWND is not `Send`); 0 once it is gone.
    pub hwnd: isize,
    /// The pending [`Query`] and its token, then its answer.
    pub query: Option<(usize, Query)>,
    pub answer: Option<(usize, Answer)>,
}

/// Answers the pending query with token `token` (on the UI thread).
pub fn answer_query(shared: &SharedRef, token: usize, f: impl FnOnce(&Query) -> Option<Answer>) {
    let q = {
        let mut s = lock(shared);
        match s.query.take() {
            Some((t, q)) if t == token => q,
            other => {
                s.query = other;
                return;
            }
        }
    };
    if let Some(a) = f(&q) {
        lock(shared).answer = Some((token, a));
    }
}

pub type SharedRef = Arc<Mutex<Shared>>;

/// Locks the shared state, recovering from a poisoned lock (a panic elsewhere must not stop
/// screen readers).
pub fn lock(s: &SharedRef) -> std::sync::MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// What changed between two snapshots, for UIA events.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub focus: Option<u32>,
    /// Documents whose text changed.
    pub text: Vec<u32>,
    /// Documents whose selection or caret moved.
    pub selection: Vec<u32>,
    /// Children added or removed (structure).
    pub structure: bool,
    /// Nodes whose name, value or state changed.
    pub props: Vec<u32>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        *self == Changes::default()
    }
}

/// Compares snapshots.
pub fn diff(old: &Snapshot, new: &Snapshot) -> Changes {
    let mut c = Changes::default();
    if old.focus != new.focus {
        c.focus = Some(new.focus);
    }
    let ids = |s: &Snapshot| s.nodes.iter().map(|n| (n.id, n.parent)).collect::<Vec<_>>();
    c.structure = ids(old) != ids(new);
    for n in &new.nodes {
        let Some(o) = old.node(n.id) else { continue };
        if o.name != n.name || o.value != n.value || o.on != n.on || o.modified != n.modified {
            c.props.push(n.id);
        }
        if let (Some(a), Some(b)) = (old.text_of(n.id), new.text_of(n.id)) {
            if a.version != b.version {
                c.text.push(n.id);
            }
            if a.selections != b.selections || a.caret != b.caret {
                c.selection.push(n.id);
            }
        }
    }
    c
}
