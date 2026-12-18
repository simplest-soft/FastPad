//! The UI as it was just painted: focus, every region's nodes, and the editor's text attributes.

use super::{
    COMPARE_BUTTON, COMPARE_LEFT, COMPARE_RIGHT, EDITOR, FIND_BAR, FIND_BUTTONS, ID_MASK, KEYS_FILTER, LINK, NEW_TAB, PREVIEW, PREVIEW_TOGGLE, STATUS, STATUS_ITEM, STATUS_KINDS,
    STATUS_MESSAGE, TAB, TAB_CLOSE, TAB_LIST, colorref, find_control, status_help,
};
use crate::a11y::{DocText, Node, ROOT, Role, Snapshot, TextGeom};
use crate::app::find::FindButton;
use crate::app::logic::StatusKind;
use crate::app::paint::TEXT_PAD;
use crate::app::{App, Focus};
use crate::shortcuts::Command;
use crate::ui::gfx::RectF;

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
            Focus::TabStrip(i) => match self.ws.docs.as_slice().get(i) {
                Some(d) => TAB | (d.id as u32 & ID_MASK),
                None if i == self.ws.docs.len() => NEW_TAB,
                None => PREVIEW_TOGGLE,
            },
            Focus::Status(k) => STATUS_ITEM + STATUS_KINDS.iter().position(|x| *x == k).unwrap_or(0) as u32,
            Focus::CompareRight => COMPARE_RIGHT,
            Focus::CompareButton(b) => COMPARE_BUTTON + crate::app::chrome::COMPARE_ORDER.iter().position(|x| *x == b).unwrap_or(0) as u32,
            Focus::Preview => self.preview.focus_link.map(|i| LINK | self.preview_link_group(i)[0] as u32).unwrap_or(PREVIEW),
            Focus::Editor if self.compare.is_some() => COMPARE_LEFT,
            Focus::Editor => EDITOR,
        }
    }

    /// Describes the UI as it was just painted.
    pub fn a11y_snapshot(&self) -> Snapshot {
        let mut s = Snapshot { scale: self.scale, focus: self.a11y_focus(), ..Default::default() };
        s.nodes.push(Node::new(ROOT, ROOT, Role::Group, "Lightpad", RectF::new(0.0, 0.0, self.client.0, self.client.1)));
        self.a11y_tabs(&mut s);
        if let Some(bar) = self.geom.find_bar {
            self.a11y_find_bar(&mut s, bar);
        }
        if let Some(p) = &self.keys {
            self.a11y_keys(&mut s, p);
        } else if let Some(c) = &self.compare {
            self.a11y_compare(&mut s, c);
        } else {
            self.a11y_editor(&mut s);
            if let Some(r) = self.geom.preview {
                self.a11y_preview(&mut s, r);
            }
        }
        if let Some(r) = self.geom.status {
            self.a11y_status(&mut s, r);
        }
        s
    }

    /// The tab list with a close button per tab, the new-tab button and the preview toggle.
    fn a11y_tabs(&self, s: &mut Snapshot) {
        let g = &self.geom;
        let mut list = Node::new(TAB_LIST, ROOT, Role::TabList, "Open documents", g.tab_bar);
        list.help = "Ctrl+Tab and Ctrl+Shift+Tab switch tabs.".into();
        s.nodes.push(list);
        let active = self.ws.docs.active();
        for (i, d) in self.ws.docs.iter().enumerate() {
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
    }

    /// The find (or go-to-line) bar: every control in its Tab order, and the match counter.
    fn a11y_find_bar(&self, s: &mut Snapshot, bar: RectF) {
        let name = if self.find.goto.is_some() { "Go to line" } else { "Find and replace" };
        s.nodes.push(Node::new(FIND_BAR, ROOT, Role::Group, name, bar));
        for b in FIND_BUTTONS {
            let Some(&(rect, _)) = self.find.hits.iter().find(|(_, h)| *h == b) else { continue };
            let (id, name, role, accel) = find_control(b, self.find.replace);
            let mut n = Node::new(id, FIND_BAR, role, name, rect);
            n.accel = accel.into();
            n.focusable = true;
            self.describe_find_control(s, &mut n, b);
            s.nodes.push(n);
        }
        if self.find.goto.is_none() {
            let mut c = Node::new(24, FIND_BAR, Role::Text, self.match_counter(), RectF::default());
            c.focusable = false;
            s.nodes.push(c);
        }
    }

    /// The value and help of a field (with its text), or the state of a toggle.
    fn describe_find_control(&self, s: &mut Snapshot, n: &mut Node, b: FindButton) {
        match b {
            FindButton::FindField => {
                n.value = self.find.find.text();
                n.help = self.match_counter();
                self.a11y_field(s, n, &self.find.find);
            }
            FindButton::ReplaceField => {
                n.value = self.find.repl.text();
                self.a11y_field(s, n, &self.find.repl);
            }
            FindButton::GotoField => {
                n.value = self.find.goto.as_ref().map(|t| t.text()).unwrap_or_default();
                n.help = "Line, or line:column. Enter to go, Esc to close.".into();
                if let Some(t) = &self.find.goto {
                    self.a11y_field(s, n, t);
                }
            }
            FindButton::Case => n.on = self.find.case,
            FindButton::Word => n.on = self.find.word,
            FindButton::Regex => n.on = self.find.regex,
            FindButton::AllTabs => n.on = self.find.all_tabs,
            FindButton::ToggleReplace => n.on = self.find.replace,
            _ => {}
        }
    }

    /// The editor document node and its text, with the selections (primary first) and the
    /// geometry of the lines on screen.
    fn a11y_editor(&self, s: &mut Snapshot) {
        let (g, d) = (&self.geom, self.doc());
        let e = &d.editor;
        let mut n = Node::new(EDITOR, ROOT, Role::Document, "Text editor", g.editor);
        n.help = d.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| d.title());
        n.text = Some(s.texts.len());
        s.nodes.push(n);
        let primary = e.primary();
        let mut sels: Vec<(usize, usize)> = vec![(primary.start(), primary.end())];
        sels.extend(e.selections().iter().filter(|x| **x != primary).map(|x| (x.start(), x.end())));
        s.texts.push(DocText {
            rope: e.rope.clone(),
            selections: sels,
            caret: primary.head,
            read_only: false,
            geom: self.editor_text_geom(),
            version: e.version,
            exact: true,
            ..self.editor_attrs()
        });
    }

    fn editor_text_geom(&self) -> TextGeom {
        let (g, m) = (&self.geom, self.look.fonts.m);
        let scroll_x = if self.wrap_on() { 0.0 } else { self.doc().view.scroll_x };
        TextGeom {
            area: g.text,
            lines: self.view.placed.iter().map(|p| (p.start_char, p.entry.chars, g.text.t + p.y, p.entry.rows)).collect(),
            x0: g.text.l + TEXT_PAD - scroll_x,
            char_w: m.char_w,
            line_h: m.line_h,
            wrap_cols: self.wrap_on().then(|| ((g.text.w() - 2.0 * TEXT_PAD) / m.char_w).floor().max(1.0) as usize),
            tab_width: self.doc().editor.tab_width,
            ..Default::default()
        }
    }

    /// The status bar items in reading order (left to right); items with a menu or command
    /// are buttons.
    fn a11y_status(&self, s: &mut Snapshot, r: RectF) {
        s.nodes.push(Node::new(STATUS, ROOT, Role::StatusBar, "Status", r));
        let mut items = self.uia.status.clone();
        items.sort_by(|a, b| a.0.l.total_cmp(&b.0.l));
        for (rect, kind, text) in items.into_iter().filter(|(_, _, text)| !text.is_empty()) {
            let k = STATUS_KINDS.iter().position(|x| *x == kind).unwrap_or(0) as u32;
            let id = if kind == StatusKind::Message { STATUS_MESSAGE } else { STATUS_ITEM + k };
            let help = status_help(kind);
            let mut n = Node::new(id, STATUS, if help.is_empty() { Role::Text } else { Role::Button }, text, rect);
            n.help = help.into();
            n.focusable = !n.help.is_empty();
            s.nodes.push(n);
        }
    }

    /// Font and colours of the editor text.
    pub(super) fn editor_attrs(&self) -> DocText {
        DocText {
            font: self.settings.font_family.clone(),
            font_size: f64::from((self.settings.font_size + self.look.zoom).max(4.0) * self.content_scale()),
            fg: colorref(self.look.pal.fg),
            bg: colorref(self.look.pal.bg),
            ..Default::default()
        }
    }
}
