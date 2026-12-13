//! The app's side of accessibility: describes the UI for UI Automation after each paint
//! ([`App::update_a11y`]) and carries out what assistive technology asks for
//! ([`App::run_a11y_actions`]).

use super::find::FindButton;
use super::keys::KeysHit;
use super::logic::StatusKind;
use super::paint::TEXT_PAD;
use super::{App, Focus};
use crate::a11y::{self, Action, DocText, Node, ROOT, Role, Snapshot, TextGeom};
use crate::editor::Selection;
use crate::shortcuts::Command;
use crate::ui::gfx::{self, RectF};

pub const TAB_LIST: u32 = 1;
pub const NEW_TAB: u32 = 2;
pub const PREVIEW_TOGGLE: u32 = 3;
pub const FIND_BAR: u32 = 10;
pub const EDITOR: u32 = 30;
pub const PREVIEW: u32 = 31;
pub const COMPARE: u32 = 32;
pub const COMPARE_STATUS: u32 = 86;
pub const COMPARE_LEFT: u32 = 87;
pub const COMPARE_RIGHT: u32 = 88;
pub const COMPARE_DIFFS: u32 = 89;
const COMPARE_BUTTON: u32 = 80;
const DIFF: u32 = 0x4000_0000;
/// Preview links: `LINK | index of the link's first rectangle`.
pub const LINK: u32 = 0x5000_0000;
/// Links listed for screen readers.
const MAX_LINKS: usize = 2000;
/// Differences listed for screen readers (the rest are reached with F8).
const MAX_DIFF_ITEMS: usize = 5000;
pub const KEYS: u32 = 40;
pub const KEYS_FILTER: u32 = 41;
pub const KEYS_LIST: u32 = 42;
pub const KEYS_CLOSE: u32 = 43;
pub const KEYS_MESSAGE: u32 = 44;
pub const KEYS_CHANGE: u32 = 45;
pub const KEYS_REMOVE: u32 = 46;
pub const KEYS_RESET: u32 = 47;
pub const STATUS: u32 = 60;
pub const STATUS_MESSAGE: u32 = 61;
const STATUS_ITEM: u32 = 70;
const TAB: u32 = 0x1000_0000;
const TAB_CLOSE: u32 = 0x2000_0000;
const SHORTCUT: u32 = 0x3000_0000;
const ID_MASK: u32 = 0x0FFF_FFFF;

/// Node id, name, role and keyboard shortcut of a find-bar control.
pub fn find_control(b: FindButton, replace_open: bool) -> (u32, &'static str, Role, &'static str) {
    match b {
        FindButton::FindField => (11, "Find", Role::Edit, "Ctrl+F"),
        FindButton::ReplaceField => (12, "Replace with", Role::Edit, "Ctrl+H"),
        FindButton::GotoField => (13, "Go to line", Role::Edit, "Ctrl+G"),
        FindButton::Case => (14, "Match case", Role::Toggle, "Alt+C"),
        FindButton::Word => (15, "Whole word", Role::Toggle, "Alt+W"),
        FindButton::Regex => (16, "Regular expression", Role::Toggle, "Alt+R"),
        FindButton::AllTabs => (17, "Search all tabs", Role::Toggle, "Alt+A"),
        FindButton::Prev => (18, "Previous match", Role::Button, "Shift+Enter"),
        FindButton::Next => (19, "Next match", Role::Button, "Enter"),
        FindButton::Close => (20, "Close", Role::Button, "Esc"),
        FindButton::ReplaceOne => (21, "Replace", Role::Button, "Enter"),
        FindButton::ReplaceAll => (22, "Replace all", Role::Button, "Ctrl+Enter"),
        FindButton::ToggleReplace => (23, if replace_open { "Hide replace" } else { "Show replace" }, Role::Toggle, "Ctrl+H"),
    }
}

const FIND_BUTTONS: [FindButton; 13] = [
    FindButton::FindField,
    FindButton::ReplaceField,
    FindButton::GotoField,
    FindButton::Case,
    FindButton::Word,
    FindButton::Regex,
    FindButton::AllTabs,
    FindButton::Prev,
    FindButton::Next,
    FindButton::Close,
    FindButton::ReplaceOne,
    FindButton::ReplaceAll,
    FindButton::ToggleReplace,
];

const STATUS_KINDS: [StatusKind; 10] = [
    StatusKind::Message,
    StatusKind::Position,
    StatusKind::Selection,
    StatusKind::Chars,
    StatusKind::Indent,
    StatusKind::Encoding,
    StatusKind::LineEnding,
    StatusKind::Language,
    StatusKind::Wrap,
    StatusKind::Modified,
];

fn status_help(k: StatusKind) -> &'static str {
    match k {
        StatusKind::Position => "Go to line",
        StatusKind::Indent => "Change indentation",
        StatusKind::Encoding => "Change encoding",
        StatusKind::LineEnding => "Change line endings",
        StatusKind::Language => "Change language",
        StatusKind::Wrap => "Toggle word wrap",
        _ => "",
    }
}

impl App {
    /// Which node has keyboard focus.
    pub fn a11y_focus(&self) -> u32 {
        if self.keys.is_some() {
            return KEYS_FILTER;
        }
        match self.focus {
            Focus::Find => 11,
            Focus::Replace => 12,
            Focus::Goto => 13,
            Focus::FindButton(b) => find_control(b, self.find.replace).0,
            Focus::TabStrip(i) => match self.docs.as_slice().get(i) {
                Some(d) => TAB | (d.id as u32 & ID_MASK),
                None if i == self.docs.len() => NEW_TAB,
                None => PREVIEW_TOGGLE,
            },
            Focus::Status(k) => STATUS_ITEM + STATUS_KINDS.iter().position(|x| *x == k).unwrap_or(0) as u32,
            Focus::CompareRight => COMPARE_RIGHT,
            Focus::CompareButton(b) => COMPARE_BUTTON + super::chrome::COMPARE_ORDER.iter().position(|x| *x == b).unwrap_or(0) as u32,
            Focus::Preview => self.preview.focus_link.map(|i| LINK | self.preview_link_group(i)[0] as u32).unwrap_or(PREVIEW),
            Focus::Editor if self.compare.is_some() => COMPARE_LEFT,
            Focus::Editor => EDITOR,
        }
    }

    /// Describes the UI as it was just painted.
    pub fn a11y_snapshot(&self) -> Snapshot {
        let mut s = Snapshot { scale: self.scale, focus: self.a11y_focus(), ..Default::default() };
        let g = &self.geom;
        s.nodes.push(Node::new(ROOT, ROOT, Role::Group, "Lightpad", RectF::new(0.0, 0.0, self.client.0, self.client.1)));
        // Tabs.
        let mut list = Node::new(TAB_LIST, ROOT, Role::TabList, "Open documents", g.tab_bar);
        list.help = "Ctrl+Tab and Ctrl+Shift+Tab switch tabs.".into();
        s.nodes.push(list);
        let active = self.docs.active();
        for (i, d) in self.docs.iter().enumerate() {
            let id = TAB | (d.id as u32 & ID_MASK);
            let rect = g.tabs.get(i).map(|t| RectF::new(t.x, g.tab_bar.t, t.x + t.w, g.tab_bar.b)).filter(|r| r.r > g.tab_bar.l && r.l < g.tab_bar.r).unwrap_or_default();
            let mut n = Node::new(id, TAB_LIST, Role::TabItem, d.title(), rect);
            n.on = i == active;
            n.modified = d.is_dirty();
            n.help = match &d.path {
                Some(p) => p.display().to_string(),
                None => "Not saved yet".into(),
            };
            s.nodes.push(n);
            let close = g.tab_close.get(i).copied().unwrap_or_default();
            let mut c = Node::new(TAB_CLOSE | (d.id as u32 & ID_MASK), id, Role::Button, format!("Close {}", d.title()), close);
            c.accel = "Ctrl+W".into();
            s.nodes.push(c);
        }
        let mut nt = Node::new(NEW_TAB, ROOT, Role::Button, "New tab", g.new_tab);
        nt.accel = "Ctrl+N".into();
        nt.focusable = true;
        s.nodes.push(nt);
        if let Some(r) = g.preview_button {
            let mut p = Node::new(PREVIEW_TOGGLE, ROOT, Role::Toggle, "Markdown preview", r);
            p.on = self.doc().preview;
            p.accel = self.keymap.display_for(Command::MarkdownPreview);
            p.focusable = true;
            s.nodes.push(p);
        }
        // Find bar.
        if let Some(bar) = g.find_bar {
            let name = if self.find.goto.is_some() { "Go to line" } else { "Find and replace" };
            s.nodes.push(Node::new(FIND_BAR, ROOT, Role::Group, name, bar));
            for b in FIND_BUTTONS {
                let Some(&(rect, _)) = self.find.hits.iter().find(|(_, h)| *h == b) else { continue };
                let (id, name, role, accel) = find_control(b, self.find.replace);
                let mut n = Node::new(id, FIND_BAR, role, name, rect);
                n.accel = accel.into();
                // Every control of the bar is in its Tab order.
                n.focusable = true;
                match b {
                    FindButton::FindField => {
                        n.value = self.find.find.text();
                        n.help = self.match_counter();
                        self.a11y_field(&mut s, &mut n, &self.find.find);
                    }
                    FindButton::ReplaceField => {
                        n.value = self.find.repl.text();
                        self.a11y_field(&mut s, &mut n, &self.find.repl);
                    }
                    FindButton::GotoField => {
                        n.value = self.find.goto.as_ref().map(|t| t.text()).unwrap_or_default();
                        n.help = "Line, or line:column. Enter to go, Esc to close.".into();
                        if let Some(t) = &self.find.goto {
                            self.a11y_field(&mut s, &mut n, t);
                        }
                    }
                    FindButton::Case => n.on = self.find.case,
                    FindButton::Word => n.on = self.find.word,
                    FindButton::Regex => n.on = self.find.regex,
                    FindButton::AllTabs => n.on = self.find.all_tabs,
                    FindButton::ToggleReplace => n.on = self.find.replace,
                    _ => {}
                }
                s.nodes.push(n);
            }
            if self.find.goto.is_none() {
                let mut c = Node::new(24, FIND_BAR, Role::Text, self.match_counter(), RectF::default());
                c.focusable = false;
                s.nodes.push(c);
            }
        }
        // Main content.
        if let Some(p) = &self.keys {
            self.a11y_keys(&mut s, p);
        } else if let Some(c) = &self.compare {
            self.a11y_compare(&mut s, c);
        } else {
            let d = self.doc();
            let e = &d.editor;
            let mut n = Node::new(EDITOR, ROOT, Role::Document, "Text editor", g.editor);
            n.help = d.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| d.title());
            n.text = Some(s.texts.len());
            s.nodes.push(n);
            let primary = e.primary();
            let mut sels: Vec<(usize, usize)> = vec![(primary.start(), primary.end())];
            sels.extend(e.selections().iter().filter(|x| **x != primary).map(|x| (x.start(), x.end())));
            let m = self.fonts.m;
            let scroll_x = if self.wrap_on() { 0.0 } else { d.view.scroll_x };
            let lines = self.view.placed.iter().map(|p| (p.start_char, p.entry.chars, g.text.t + p.y, p.entry.rows)).collect();
            let wrap_cols = self.wrap_on().then(|| ((g.text.w() - 2.0 * TEXT_PAD) / m.char_w).floor().max(1.0) as usize);
            s.texts.push(DocText {
                rope: e.rope.clone(),
                selections: sels,
                caret: primary.head,
                read_only: false,
                geom: TextGeom {
                    area: g.text,
                    lines,
                    x0: g.text.l + TEXT_PAD - scroll_x,
                    char_w: m.char_w,
                    line_h: m.line_h,
                    wrap_cols,
                    tab_width: e.tab_width,
                    ..Default::default()
                },
                version: e.version,
                exact: true,
                ..self.editor_attrs()
            });
            if let Some(r) = g.preview {
                self.a11y_preview(&mut s, r);
            }
        }
        // Status bar.
        if let Some(r) = g.status {
            s.nodes.push(Node::new(STATUS, ROOT, Role::StatusBar, "Status", r));
            // Reading order: left to right.
            let mut items = self.a11y_status.clone();
            items.sort_by(|a, b| a.0.l.total_cmp(&b.0.l));
            for (rect, kind, text) in &items {
                if text.is_empty() {
                    continue;
                }
                let k = STATUS_KINDS.iter().position(|x| x == kind).unwrap_or(0) as u32;
                let id = if *kind == StatusKind::Message { STATUS_MESSAGE } else { STATUS_ITEM + k };
                let help = status_help(*kind);
                let mut n = Node::new(id, STATUS, if help.is_empty() { Role::Text } else { Role::Button }, text.clone(), *rect);
                n.help = help.into();
                n.focusable = !n.help.is_empty();
                s.nodes.push(n);
            }
        }
        s
    }

    /// Font and colours of the editor text.
    fn editor_attrs(&self) -> DocText {
        DocText {
            font: self.settings.font_family.clone(),
            font_size: f64::from((self.settings.font_size + self.zoom).max(4.0) * self.content_scale()),
            fg: colorref(self.pal.fg),
            bg: colorref(self.pal.bg),
            ..Default::default()
        }
    }

    /// Gives a one-line field the text pattern, with the positions it was painted at.
    fn a11y_field(&self, s: &mut Snapshot, n: &mut Node, t: &super::textinput::TextInput) {
        let Some((_, area, xs)) = self.a11y_fields.iter().find(|f| f.0 == n.id) else { return };
        let e = &t.ed;
        let primary = e.primary();
        let mut sels = vec![(primary.start(), primary.end())];
        sels.extend(e.selections().iter().filter(|x| **x != primary).map(|x| (x.start(), x.end())));
        n.text = Some(s.texts.len());
        s.texts.push(DocText {
            rope: e.rope.clone(),
            selections: sels,
            caret: primary.head,
            read_only: false,
            geom: TextGeom {
                area: *area,
                lines: vec![(0, e.rope.len_chars(), area.t, 1)],
                x0: area.l,
                char_w: self.fonts.ui_m.char_w,
                line_h: area.h(),
                xs: Some(xs.clone()),
                ..Default::default()
            },
            version: e.version,
            font: "Segoe UI".into(),
            font_size: f64::from(9.0 * self.ui_scale()),
            fg: colorref(self.pal.fg),
            bg: colorref(self.pal.input_bg),
            exact: false,
        });
    }

    /// The Markdown preview: its text, and its links as hyperlinks.
    fn a11y_preview(&self, s: &mut Snapshot, r: RectF) {
        let mut n = Node::new(PREVIEW, ROOT, Role::Document, "Markdown preview", r);
        n.help = "F6 moves here from the editor. Arrow keys and Page Up/Down scroll, Tab goes to the next link, Enter opens it.".into();
        n.text = Some(s.texts.len());
        s.nodes.push(n);
        let rope = ropey::Rope::from_str(&self.preview.text);
        s.texts.push(DocText {
            rope,
            read_only: true,
            geom: TextGeom { area: r, ..Default::default() },
            version: self.preview.version,
            font: "Segoe UI".into(),
            font_size: f64::from(14.5 * (1.0 + self.zoom / 11.0) * self.content_scale() * 0.75),
            fg: colorref(self.pal.fg),
            bg: colorref(self.pal.bg),
            exact: true,
            ..Default::default()
        });
        let off = RectF::new(r.l, r.t - self.preview.scroll, r.l, r.t - self.preview.scroll);
        for (k, first) in self.preview_link_starts().into_iter().enumerate() {
            if k == MAX_LINKS {
                break;
            }
            let group = self.preview_link_group(first);
            let mut rect = RectF::default();
            for &i in &group {
                let lr = self.preview.links[i].0;
                let lr = RectF::new(lr.l + off.l, lr.t + off.t, lr.r + off.l, lr.b + off.t);
                let lr = RectF::new(lr.l.max(r.l), lr.t.max(r.t), lr.r.min(r.r), lr.b.min(r.b));
                if lr.r > lr.l && lr.b > lr.t {
                    rect = if rect.r > rect.l { RectF::new(rect.l.min(lr.l), rect.t.min(lr.t), rect.r.max(lr.r), rect.b.max(lr.b)) } else { lr };
                }
            }
            let name: String = group.iter().filter_map(|&i| self.preview.link_names.get(i)).map(|t| t.as_str()).collect::<Vec<_>>().join(" ");
            let mut l = Node::new(LINK | first as u32, PREVIEW, Role::Hyperlink, name, rect);
            l.value = self.preview.links[first].1.clone();
            l.help = l.value.clone();
            s.nodes.push(l);
        }
    }

    fn a11y_compare(&self, s: &mut Snapshot, c: &super::compare::CompareState) {
        use super::compare::CompareButton as B;
        let mut n = Node::new(COMPARE, ROOT, Role::Group, "Compare view", self.geom.content);
        n.help = "F8 and Shift+F8 go to the next and previous difference. Esc closes the comparison.".into();
        s.nodes.push(n);
        let buttons = [
            (B::IgnoreWs, "Ignore whitespace", Role::Toggle, c.opts.ignore_whitespace),
            (B::IgnoreCase, "Ignore case", Role::Toggle, c.opts.ignore_case),
            (B::Prev, "Previous difference", Role::Button, false),
            (B::Next, "Next difference", Role::Button, false),
            (B::Refresh, "Refresh", Role::Button, false),
            (B::Close, "Close comparison", Role::Button, false),
        ];
        for (k, (b, name, role, on)) in buttons.into_iter().enumerate() {
            let rect = c.hits.iter().find(|(_, h)| *h == b).map(|(r, _)| *r).unwrap_or_default();
            let mut n = Node::new(COMPARE_BUTTON + k as u32, COMPARE, role, name, rect);
            n.on = on;
            n.focusable = true;
            n.accel = match b {
                B::Next => self.keymap.display_for(Command::NextDiff),
                B::Prev => self.keymap.display_for(Command::PrevDiff),
                B::Close => "Esc".into(),
                _ => String::new(),
            };
            s.nodes.push(n);
        }
        let status = if c.computing {
            "Comparing...".to_string()
        } else if c.diffs.is_empty() {
            "The documents are identical.".to_string()
        } else {
            format!("{} difference(s)", c.diffs.len())
        };
        let mut st = Node::new(COMPARE_STATUS, COMPARE, Role::Text, status, RectF::default());
        st.focusable = false;
        s.nodes.push(st);
        // The two sides as read-only documents; the current difference is their selection.
        let cur = c.current.filter(|&i| i < c.diffs.len()).map(|i| c.diff_rows(i));
        for (side, id) in [(0usize, COMPARE_LEFT), (1, COMPARE_RIGHT)] {
            let (title, rope, lines_of) = if side == 0 { (&c.left.title, &c.left_rope, &c.left_lines) } else { (&c.right.title, &c.right_rope, &c.right_lines) };
            let line_of = |r: &super::compare::Row| if side == 0 { r.l } else { r.r };
            let pane = c.panes[side];
            let mut n = Node::new(id, COMPARE, Role::Document, format!("{} side: {title}", if side == 0 { "Left" } else { "Right" }), pane);
            n.text = Some(s.texts.len());
            s.nodes.push(n);
            let mut geom_lines = Vec::new();
            for &(ri, y) in &c.shown {
                if let Some(li) = c.rows.get(ri).and_then(line_of).filter(|&li| li < lines_of.len()) {
                    geom_lines.push((rope.line_to_char(li), lines_of[li].chars().count(), y, 1));
                }
            }
            let sel = cur
                .clone()
                .and_then(|rows| {
                    let ls: Vec<usize> = c.rows[rows].iter().filter_map(line_of).collect();
                    let (a, b) = (*ls.first()?, *ls.last()?);
                    Some((rope.line_to_char(a), rope.line_to_char(b) + lines_of[b].chars().count()))
                })
                .unwrap_or((0, 0));
            let m = self.fonts.m;
            s.texts.push(DocText {
                rope: rope.clone(),
                selections: vec![sel],
                caret: sel.0,
                read_only: true,
                exact: true,
                geom: TextGeom {
                    area: RectF::new(pane.l + c.gutter_w, pane.t, pane.r, pane.b),
                    lines: geom_lines,
                    x0: pane.l + c.gutter_w - c.scroll_x,
                    char_w: m.char_w,
                    line_h: m.line_h,
                    wrap_cols: None,
                    tab_width: self.settings.tab_width,
                    fixed_tabs: true,
                    xs: None,
                },
                version: c.gen_,
                ..self.editor_attrs()
            });
        }
        // The differences, as a list.
        s.nodes.push(Node::new(COMPARE_DIFFS, COMPARE, Role::List, "Differences", RectF::default()));
        let n = c.diffs.len();
        for i in 0..n.min(MAX_DIFF_ITEMS) {
            let rows = c.diff_rows(i);
            let shown: Vec<f32> = c.shown.iter().filter(|(r, _)| rows.contains(r)).map(|&(_, y)| y).collect();
            let rect = match (shown.first(), shown.last()) {
                (Some(&t), Some(&b)) => RectF::new(c.panes[0].l, t.max(c.panes[0].t), c.panes[1].r, (b + self.fonts.m.line_h).min(c.panes[0].b)),
                _ => RectF::default(),
            };
            let mut it = Node::new(DIFF | i as u32, COMPARE_DIFFS, Role::ListItem, format!("Difference {} of {n}. {}", i + 1, c.describe_diff(i)), rect);
            it.on = c.current == Some(i);
            s.nodes.push(it);
        }
    }

    fn a11y_keys(&self, s: &mut Snapshot, p: &super::keys::KeysPanel) {
        let g = self.geom.content;
        let hit = |h: KeysHit| p.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r).unwrap_or_default();
        s.nodes.push(Node::new(KEYS, ROOT, Role::Group, "Keyboard shortcuts", g));
        let mut f = Node::new(KEYS_FILTER, KEYS, Role::Edit, "Filter shortcuts", hit(KeysHit::Filter));
        f.value = p.filter.text();
        self.a11y_field(s, &mut f, &p.filter);
        f.help = "Type to filter. Up and Down select a command, Enter changes its shortcut, Delete removes it, Esc closes.".into();
        s.nodes.push(f);
        let mut c = Node::new(KEYS_CLOSE, KEYS, Role::Button, "Close", hit(KeysHit::Close));
        c.accel = "Esc".into();
        s.nodes.push(c);
        if let Some((msg, _)) = &p.message {
            s.nodes.push(Node::new(KEYS_MESSAGE, KEYS, Role::Text, msg.clone(), RectF::default()));
        }
        s.nodes.push(Node::new(KEYS_LIST, KEYS, Role::List, "Commands", g));
        for (i, cmd) in p.visible(&self.keymap).into_iter().enumerate() {
            let idx = Command::ALL.iter().position(|c| *c == cmd).unwrap_or(0) as u32;
            let keys = self.keymap.display_for(cmd);
            let name = if p.recording == Some(cmd) {
                format!("{}, press the new shortcut", cmd.plain_label())
            } else if keys.is_empty() {
                format!("{}, no shortcut", cmd.plain_label())
            } else {
                format!("{}, {}", cmd.plain_label(), keys)
            };
            let mut n = Node::new(SHORTCUT | idx, KEYS_LIST, Role::ListItem, name, hit(KeysHit::Row(i)));
            n.on = i == p.selected;
            n.help = cmd.id().into();
            s.nodes.push(n);
            if i == p.selected {
                for (id, label, h) in
                    [(KEYS_CHANGE, "Change shortcut", KeysHit::Change(i)), (KEYS_REMOVE, "Remove shortcut", KeysHit::Remove(i)), (KEYS_RESET, "Reset shortcut", KeysHit::Reset(i))]
                {
                    let r = hit(h);
                    if !r.is_empty() {
                        s.nodes.push(Node::new(id, SHORTCUT | idx, Role::Button, label, r));
                    }
                }
            }
        }
    }

    /// Publishes the UI to UI Automation and raises events for what changed.
    pub fn update_a11y(&mut self) {
        self.sync_system_caret();
        let snap = self.a11y_snapshot();
        let old = {
            let mut sh = a11y::lock(&self.uia);
            sh.hwnd = self.hwnd.0 as isize;
            std::mem::replace(&mut sh.snap, snap.clone())
        };
        a11y::uia::queue(&self.uia, a11y::Event::Changes(a11y::diff(&old, &snap)));
    }

    /// Keeps a hidden Windows caret on the drawn one, so tools that follow the system caret
    /// (Magnifier, older screen readers) know where typing happens.
    pub fn sync_system_caret(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{CreateCaret, SetCaretPos};
        if !self.focused {
            return;
        }
        // The caret of whatever has focus: a field, the focused preview link, or the editor.
        let field = self.keys.is_some() || self.bar_focused();
        let r = if field {
            self.field_caret
        } else if self.focus == Focus::Preview {
            self.preview_focus_rect()
        } else if let Some(r) = self.chrome_focus_rect() {
            // A tab, status item or compare control: a thin caret at its left edge.
            Some(RectF::new(r.l, r.t, r.l + 1.0, r.b))
        } else {
            self.caret_rects.first().copied()
        };
        let Some(r) = r else { return };
        let s = self.scale;
        let px = ((r.l * s).round() as i32, (r.t * s).round() as i32, ((r.w() * s).round() as i32).max(1), ((r.h() * s).round() as i32).max(1));
        if self.sys_caret == Some(px) {
            return;
        }
        unsafe {
            if self.sys_caret.is_none_or(|c| (c.2, c.3) != (px.2, px.3)) {
                let _ = CreateCaret(self.hwnd, None, px.2, px.3);
            }
            let _ = SetCaretPos(px.0, px.1);
        }
        self.sys_caret = Some(px);
    }

    /// The focused preview link on screen (a 1-DIP caret at its start), if any.
    fn preview_focus_rect(&self) -> Option<RectF> {
        let area = self.geom.preview?;
        let (r, _) = self.preview.links.get(self.preview.focus_link?)?;
        let t = area.t - self.preview.scroll + r.t;
        clip(RectF::new(area.l + r.l, t, area.l + r.l + 1.0, t + r.h()), area)
    }

    /// Removes the hidden caret when focus leaves the window.
    pub fn drop_system_caret(&mut self) {
        if self.sys_caret.take().is_some() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyCaret();
            }
        }
    }

    /// Carries out requests from assistive technology (on the UI thread).
    pub fn run_a11y_actions(&mut self) {
        let actions = std::mem::take(&mut a11y::lock(&self.uia).actions);
        for a in actions {
            self.a11y_action(a);
        }
        self.invalidate();
    }

    pub fn a11y_action(&mut self, a: Action) {
        match a {
            Action::Invoke(id) if id & !ID_MASK == TAB => {
                if let Some(i) = self.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.activate(i);
                }
            }
            // Focusing a tab selects it too (tabs follow focus), and puts the focus on the strip.
            Action::Focus(id) if id & !ID_MASK == TAB => {
                if let Some(i) = self.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.activate(i);
                    self.focus = Focus::TabStrip(i);
                }
            }
            Action::Focus(NEW_TAB) => self.focus = Focus::TabStrip(self.docs.len()),
            Action::Focus(PREVIEW_TOGGLE) if self.geom.preview_button.is_some() => self.focus = Focus::TabStrip(self.docs.len() + 1),
            Action::Focus(id) if (STATUS_ITEM..STATUS_ITEM + STATUS_KINDS.len() as u32).contains(&id) => {
                let k = STATUS_KINDS[(id - STATUS_ITEM) as usize];
                if self.status_targets().contains(&k) {
                    self.focus = Focus::Status(k);
                }
            }
            Action::Focus(COMPARE_RIGHT) if self.compare.is_some() => self.focus = Focus::CompareRight,
            Action::Focus(id @ COMPARE_BUTTON..=85) if self.compare.is_some() => {
                self.focus = Focus::CompareButton(super::chrome::COMPARE_ORDER[(id - COMPARE_BUTTON) as usize]);
            }
            Action::Invoke(id) if id & !ID_MASK == TAB_CLOSE => {
                if let Some(i) = self.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.close_tab(i);
                }
            }
            Action::Invoke(id) if id & !ID_MASK == SHORTCUT => {
                if let Some(p) = &self.keys
                    && let Some(i) = p.visible(&self.keymap).iter().position(|c| Command::ALL.iter().position(|x| x == c) == Some((id & ID_MASK) as usize))
                {
                    self.keys_mouse_down(KeysHit::Row(i), false);
                }
            }
            Action::Invoke(id) if id & !ID_MASK == DIFF => self.compare_goto((id & ID_MASK) as usize),
            Action::Invoke(id) if id & !ID_MASK == LINK => self.open_preview_link((id & ID_MASK) as usize),
            Action::Focus(id) if id & !ID_MASK == LINK => self.preview_focus_link((id & ID_MASK) as usize),
            Action::Focus(PREVIEW) if self.geom.preview.is_some() => {
                self.focus = Focus::Preview;
                self.preview.focus_link = None;
                self.invalidate();
            }
            Action::Invoke(id @ COMPARE_BUTTON..=85) => {
                let b = super::chrome::COMPARE_ORDER[(id - COMPARE_BUTTON) as usize];
                if self.compare.is_some() {
                    self.compare_button(b);
                }
            }
            Action::ScrollTo(PREVIEW, pos) => self.preview_scroll_to(pos),
            Action::ScrollTo(id @ (COMPARE_LEFT | COMPARE_RIGHT), pos) => {
                let visible = self.compare_visible_rows() as f64;
                if let Some(c) = &mut self.compare {
                    let rope = if id == COMPARE_LEFT { &c.left_rope } else { &c.right_rope };
                    let line = rope.char_to_line(pos.min(rope.len_chars()));
                    let row = c.rows.iter().position(|r| if id == COMPARE_LEFT { r.l } else { r.r } == Some(line));
                    if let Some(row) = row
                        && !c.shown.iter().any(|&(r, _)| r == row)
                    {
                        c.scroll = (row as f64 - visible / 3.0).max(0.0);
                    }
                }
            }
            Action::Invoke(NEW_TAB) => self.exec(Command::NewTab),
            Action::Invoke(PREVIEW_TOGGLE) => self.toggle_preview(),
            Action::Invoke(KEYS_CLOSE) => self.close_shortcuts(),
            Action::Invoke(id @ (KEYS_CHANGE | KEYS_REMOVE | KEYS_RESET)) => {
                if let Some(i) = self.keys.as_ref().map(|p| p.selected) {
                    let hit = match id {
                        KEYS_CHANGE => KeysHit::Change(i),
                        KEYS_REMOVE => KeysHit::Remove(i),
                        _ => KeysHit::Reset(i),
                    };
                    self.keys_mouse_down(hit, false);
                }
            }
            Action::Invoke(id) if (STATUS_ITEM..STATUS_ITEM + STATUS_KINDS.len() as u32).contains(&id) => {
                let k = STATUS_KINDS[(id - STATUS_ITEM) as usize];
                if !status_help(k).is_empty() {
                    self.status_click(k);
                }
            }
            // Clients may focus a control before using it: focusing a field moves the keyboard
            // focus there, focusing a button does nothing (it is not a press).
            Action::Invoke(id) if (11..=23).contains(&id) => {
                if let Some(b) = FIND_BUTTONS.iter().copied().find(|b| find_control(*b, self.find.replace).0 == id) {
                    self.find_button(b);
                }
            }
            Action::Focus(id @ 11..=23) => {
                // Focus only: a button is not pressed.
                if let Some(b) = FIND_BUTTONS.iter().copied().find(|b| find_control(*b, self.find.replace).0 == id)
                    && self.bar_tab_order().contains(&b)
                {
                    self.focus_bar_control(b);
                }
            }
            Action::Focus(EDITOR | COMPARE_LEFT) => {
                self.focus = Focus::Editor;
            }
            Action::SetValue(id, v) => match id {
                11 => {
                    self.find.find.set_text(&v);
                    self.find.matches_valid = false;
                    self.incremental_find();
                }
                12 => self.find.repl.set_text(&v),
                13 => {
                    if let Some(t) = &mut self.find.goto {
                        t.set_text(&v);
                    }
                }
                KEYS_FILTER => {
                    if let Some(p) = &mut self.keys {
                        p.filter.set_text(&v);
                        p.selected = 0;
                        p.scroll = 0;
                    }
                }
                _ => {}
            },
            // The editor is only shown (and only in the tree) outside the shortcuts editor and
            // the compare view.
            Action::Select(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => {
                let len = self.doc().editor.len_chars();
                self.doc_mut().editor.set_selections(vec![Selection { anchor: a.min(len), head: b.min(len) }]);
                self.focus = Focus::Editor;
                self.ensure_caret_visible();
            }
            Action::ScrollTo(EDITOR, pos) if self.keys.is_none() && self.compare.is_none() => {
                let line = self.doc().editor.rope.char_to_line(pos.min(self.doc().editor.len_chars()));
                if !self.view.placed.iter().any(|p| p.line == line) {
                    self.doc_mut().view.scroll_line = line.saturating_sub(3) as f64;
                }
            }
            _ => {}
        }
    }
}

/// A colour as a Windows COLORREF (0x00BBGGRR), as UI Automation reports colours.
fn colorref(c: crate::ui::gfx::Color) -> u32 {
    u32::from(c.r) | u32::from(c.g) << 8 | u32::from(c.b) << 16
}

/// Exact text positions, answered on the UI thread from the DirectWrite layouts that were
/// painted.
impl App {
    pub fn a11y_query(&mut self, q: &a11y::Query) -> Option<a11y::Answer> {
        use a11y::{Answer, Query};
        match *q {
            Query::Rects(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => Some(Answer::Rects(self.editor_rects(a, b))),
            Query::Point(EDITOR, x, y) if self.keys.is_none() && self.compare.is_none() => Some(Answer::Pos(self.pos_at_point(x, y))),
            Query::Rects(PREVIEW, a, b) if self.geom.preview.is_some() => Some(Answer::Rects(self.preview_rects(a, b))),
            Query::Runs(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => self.editor_runs(a, b).map(Answer::Runs),
            Query::Point(id @ (COMPARE_LEFT | COMPARE_RIGHT), x, y) if self.compare.is_some() => self.compare_pos(id == COMPARE_RIGHT, x, y).map(Answer::Pos),
            Query::Point(PREVIEW, x, y) => self.preview_pos(x, y).map(Answer::Pos),
            Query::Rects(id @ (COMPARE_LEFT | COMPARE_RIGHT), a, b) if self.compare.is_some() => Some(Answer::Rects(self.compare_rects(id == COMPARE_RIGHT, a, b))),
            _ => None,
        }
    }

    /// Rectangles of characters `a..b` of the editor, one per row of each line on screen.
    fn editor_rects(&self, a: usize, b: usize) -> Vec<RectF> {
        let g = self.geom.text;
        let m = self.fonts.m;
        let sx = if self.wrap_on() { 0.0 } else { self.doc().view.scroll_x };
        let wrap_cols = crate::ui::editor_view::long_cols(self.wrap_width(), &m);
        let x0 = g.l + TEXT_PAD - sx;
        let mut out = Vec::new();
        for p in &self.view.placed {
            let e = &p.entry;
            let (ls, le) = (p.start_char, p.start_char + e.chars);
            // The range touches this line (its line break included).
            if b < ls || a > le || (b == ls && a < b) {
                continue;
            }
            let (s, t) = (a.max(ls) - ls, b.min(le) - ls);
            let top = g.t + p.y;
            let mut rects = Vec::new();
            match (&e.layout, e.long) {
                (Some(l), false) => {
                    let (u0, u1) = (e.to_u16(s), e.to_u16(t));
                    if u1 > u0 {
                        rects.extend(gfx::range_rects(l, u0, u1 - u0).into_iter().map(|r| RectF::new(x0 + r.l, top + r.t, x0 + r.r, top + r.b)));
                    }
                }
                _ if t > s => {
                    // Long lines are drawn on the monospace grid.
                    let c = wrap_cols.unwrap_or(usize::MAX);
                    let mut k = s;
                    while k < t {
                        let row = k / c.max(1);
                        let end = t.min((row + 1).saturating_mul(c));
                        let (xa, xb) = ((k - row * c) as f32 * m.char_w, (end - row * c) as f32 * m.char_w);
                        let y = top + row as f32 * m.line_h;
                        rects.push(RectF::new(x0 + xa, y, x0 + xb, y + m.line_h));
                        k = end;
                    }
                }
                _ => {}
            }
            if rects.is_empty() {
                // Empty range or line break only: a thin rectangle at the position.
                let (x, y, h) = crate::ui::editor_view::entry_caret(e, s, &m, wrap_cols, top);
                rects.push(RectF::new(x0 + x, y, x0 + x + 1.0, y + h));
            }
            out.extend(rects.into_iter().filter_map(|r| clip(r, g)));
        }
        out
    }

    /// Syntax colour runs of the editor's characters `a..b` (at most 2000 lines are coloured;
    /// the rest of a longer range is reported in the default colour). `None` while the
    /// highlighter has not reached the range yet.
    fn editor_runs(&mut self, a: usize, b: usize) -> Option<Vec<(usize, usize, u32)>> {
        let fg = colorref(self.pal.fg);
        let id = self.doc().id;
        let rope = self.doc().editor.rope.clone();
        let (a, b) = (a.min(rope.len_chars()), b.min(rope.len_chars()));
        let mut colours: Vec<u32> = Vec::new();
        let la = rope.char_to_line(a);
        let lb = rope.char_to_line(b).min(la + 2000);
        let hl = if self.settings.syntax_highlighting { self.hl.get_mut(&id) } else { None };
        if let Some(h) = hl.filter(|h| h.lang != crate::syntax::Lang::Plain) {
            if !h.catch_up(&rope, la, 2 * 1024 * 1024) {
                return None;
            }
            let st = h.state_at(&rope, la)?;
            let lines: Vec<String> = (la..=lb).map(|i| rope.line(i).to_string().trim_end_matches(['\r', '\n']).to_string()).collect();
            let refs: Vec<&str> = lines.iter().map(|x| x.as_str()).collect();
            let spans = h.highlight_lines(&refs, st);
            for (i, line) in lines.iter().enumerate() {
                let mut per = vec![fg; line.chars().count()];
                let byte_to_char = |bpos: u32| line[..(bpos as usize).min(line.len())].chars().count();
                for sp in spans.get(i).map(|v| v.as_slice()).unwrap_or_default() {
                    if sp.tok == crate::syntax::Tok::Normal {
                        continue;
                    }
                    let c = colorref(self.pal.tokens[sp.tok as usize]);
                    for x in per.iter_mut().take(byte_to_char(sp.end)).skip(byte_to_char(sp.start)) {
                        *x = c;
                    }
                }
                let n = per.len();
                colours.extend(per);
                // The line break.
                colours.extend(std::iter::repeat_n(fg, rope.line(la + i).len_chars() - n));
            }
        }
        // Runs over a..b, characters past the coloured lines in the default colour.
        let base = rope.line_to_char(la);
        let colour_at = |p: usize| colours.get(p - base).copied().unwrap_or(fg);
        let mut runs: Vec<(usize, usize, u32)> = Vec::new();
        for p in a..b {
            let c = colour_at(p);
            match runs.last_mut() {
                Some(r) if r.2 == c && r.1 == p => r.1 = p + 1,
                _ => runs.push((p, p + 1, c)),
            }
            if p - a > 1_000_000 {
                // Very large ranges: the rest in one run of the default colour.
                runs.push((p + 1, b, fg));
                break;
            }
        }
        Some(runs)
    }

    /// The character of a compare side at a client point (rows on screen).
    fn compare_pos(&self, right: bool, x: f32, y: f32) -> Option<usize> {
        let c = self.compare.as_ref()?;
        let m = self.fonts.m;
        let (rope, lines, pane) = if right { (&c.right_rope, &c.right_lines, c.panes[1]) } else { (&c.left_rope, &c.left_lines, c.panes[0]) };
        let x0 = pane.l + c.gutter_w - c.scroll_x;
        // The nearest row with a line of this side.
        let rows: Vec<(usize, f32)> = c.shown.iter().filter_map(|&(ri, ty)| c.rows.get(ri).and_then(|r| if right { r.r } else { r.l }).map(|li| (li, ty))).collect();
        let &(li, _) = rows.iter().find(|&&(_, ty)| y < ty + m.line_h).or(rows.last())?;
        let text = lines.get(li)?;
        let expanded: String = text.chars().map(|ch| if ch == '\t' { " ".repeat(self.settings.tab_width) } else { ch.to_string() }).collect();
        let l = self.dw.layout_str(&expanded, &self.fonts.editor, 100_000.0, 100.0).ok()?;
        let (u, _) = gfx::hit_point(&l, x - x0, m.line_h / 2.0);
        let mut acc = 0u32;
        let mut col = text.chars().count();
        for (k, ch) in text.chars().enumerate() {
            if acc >= u {
                col = k;
                break;
            }
            acc += if ch == '\t' { self.settings.tab_width as u32 } else { ch.len_utf16() as u32 };
        }
        Some(rope.line_to_char(li) + col)
    }

    /// Text items of the preview that hold characters `a..b`, with the layout's position.
    fn preview_rects(&self, a: usize, b: usize) -> Vec<RectF> {
        let Some(area) = self.geom.preview else { return Vec::new() };
        let p = &self.preview;
        let mut out = Vec::new();
        for &(start, n, item) in &p.text_items {
            if b < start || a > start + n || (b == start && a < start) {
                continue;
            }
            let Some(super::preview::PItem::Text { x, y, layout, .. }) = p.items.get(item) else { continue };
            let units: Vec<u32> = utf16_offsets(p.text.chars().skip(start).take(n));
            let (s, t) = (a.max(start) - start, b.min(start + n) - start);
            let (ox, oy) = (area.l + x, area.t - p.scroll + y);
            let rects = if t > s {
                gfx::range_rects(layout, units[s], units[t] - units[s])
            } else {
                let (cx, cy, h) = gfx::hit_position(layout, units[s], false);
                vec![RectF::new(cx, cy, cx + 1.0, cy + h)]
            };
            out.extend(rects.into_iter().filter_map(|r| clip(RectF::new(ox + r.l, oy + r.t, ox + r.r, oy + r.b), area)));
        }
        out
    }

    /// The preview character at a client point.
    fn preview_pos(&self, x: f32, y: f32) -> Option<usize> {
        let area = self.geom.preview?;
        let p = &self.preview;
        let mut best = None;
        for &(start, n, item) in &p.text_items {
            let Some(super::preview::PItem::Text { x: lx, y: ly, layout, .. }) = p.items.get(item) else { continue };
            let (ox, oy) = (area.l + lx, area.t - p.scroll + ly);
            let h = gfx::layout_metrics(layout).height;
            if y < oy {
                break;
            }
            let (u, _) = gfx::hit_point(layout, x - ox, (y - oy).min(h - 1.0));
            let units = utf16_offsets(p.text.chars().skip(start).take(n));
            best = Some(start + units.iter().position(|&v| v >= u).unwrap_or(n));
            if y < oy + h {
                break;
            }
        }
        best
    }

    /// Rectangles of characters `a..b` of one side of the comparison (rows on screen).
    fn compare_rects(&self, right: bool, a: usize, b: usize) -> Vec<RectF> {
        let Some(c) = &self.compare else { return Vec::new() };
        let m = self.fonts.m;
        let (rope, lines, pane) = if right { (&c.right_rope, &c.right_lines, c.panes[1]) } else { (&c.left_rope, &c.left_lines, c.panes[0]) };
        let area = RectF::new(pane.l + c.gutter_w, pane.t, pane.r, pane.b);
        let x0 = pane.l + c.gutter_w - c.scroll_x;
        let mut out = Vec::new();
        for &(ri, y) in &c.shown {
            let Some(li) = c.rows.get(ri).and_then(|r| if right { r.r } else { r.l }) else { continue };
            let Some(text) = lines.get(li) else { continue };
            let ls = rope.line_to_char(li);
            let n = text.chars().count();
            if b < ls || a > ls + n || (b == ls && a < ls) {
                continue;
            }
            let (s, t) = (a.max(ls) - ls, b.min(ls + n) - ls);
            let expanded: String = text.chars().map(|ch| if ch == '\t' { " ".repeat(self.settings.tab_width) } else { ch.to_string() }).collect();
            // Character k of the line starts at this UTF-16 offset of the expanded text.
            let mut units = vec![0u32];
            for ch in text.chars() {
                let w = if ch == '\t' { self.settings.tab_width as u32 } else { ch.len_utf16() as u32 };
                units.push(units.last().unwrap() + w);
            }
            let Ok(l) = self.dw.layout_str(&expanded, &self.fonts.editor, 100_000.0, 100.0) else { continue };
            let rects = if t > s {
                gfx::range_rects(&l, units[s], units[t] - units[s])
            } else {
                let (cx, _, _) = gfx::hit_position(&l, units[s], false);
                vec![RectF::new(cx, 0.0, cx + 1.0, m.line_h)]
            };
            out.extend(rects.into_iter().filter_map(|r| clip(RectF::new(x0 + r.l, y, x0 + r.r, y + m.line_h), area)));
        }
        out
    }
}

/// UTF-16 offset of each character boundary.
fn utf16_offsets(chars: impl Iterator<Item = char>) -> Vec<u32> {
    let mut v = vec![0u32];
    for ch in chars {
        v.push(v.last().unwrap() + ch.len_utf16() as u32);
    }
    v
}

/// The part of `r` inside `area`, if any.
fn clip(r: RectF, area: RectF) -> Option<RectF> {
    let c = RectF::new(r.l.max(area.l), r.t.max(area.t), r.r.min(area.r), r.b.min(area.b));
    (c.r > c.l && c.b > c.t).then_some(c)
}
