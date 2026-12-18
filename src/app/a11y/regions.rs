//! Nodes of one-line fields, the Markdown preview, the comparison and the shortcuts editor.

use super::{
    COMPARE, COMPARE_BUTTON, COMPARE_DIFFS, COMPARE_LEFT, COMPARE_RIGHT, COMPARE_STATUS, DIFF, KEYS, KEYS_CHANGE, KEYS_CLOSE, KEYS_FILTER, KEYS_LIST, KEYS_MESSAGE, KEYS_REMOVE,
    KEYS_RESET, LINK, MAX_DIFF_ITEMS, MAX_LINKS, PREVIEW, SHORTCUT, colorref,
};
use crate::a11y::{DocText, Node, ROOT, Role, Snapshot, TextGeom};
use crate::app::App;
use crate::app::keys::KeysHit;
use crate::shortcuts::Command;
use crate::ui::gfx::RectF;

impl App {
    /// Gives a one-line field the text pattern, with the positions it was painted at.
    pub(super) fn a11y_field(&self, s: &mut Snapshot, n: &mut Node, t: &crate::app::textinput::TextInput) {
        let Some((_, area, xs)) = self.uia.fields.iter().find(|f| f.0 == n.id) else { return };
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
                char_w: self.look.fonts.ui_m.char_w,
                line_h: area.h(),
                xs: Some(xs.clone()),
                ..Default::default()
            },
            version: e.version,
            font: "Segoe UI".into(),
            font_size: f64::from(9.0 * self.ui_scale()),
            fg: colorref(self.look.pal.fg),
            bg: colorref(self.look.pal.input_bg),
            exact: false,
        });
    }

    /// The Markdown preview: its text, and its links as hyperlinks.
    pub(super) fn a11y_preview(&self, s: &mut Snapshot, r: RectF) {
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
            font_size: f64::from(14.5 * (1.0 + self.look.zoom / 11.0) * self.content_scale() * 0.75),
            fg: colorref(self.look.pal.fg),
            bg: colorref(self.look.pal.bg),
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

    pub(super) fn a11y_compare(&self, s: &mut Snapshot, c: &crate::app::compare::CompareState) {
        use crate::app::compare::CompareButton as B;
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
            let line_of = |r: &crate::app::compare::Row| if side == 0 { r.l } else { r.r };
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
            let m = self.look.fonts.m;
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
                (Some(&t), Some(&b)) => RectF::new(c.panes[0].l, t.max(c.panes[0].t), c.panes[1].r, (b + self.look.fonts.m.line_h).min(c.panes[0].b)),
                _ => RectF::default(),
            };
            let mut it = Node::new(DIFF | i as u32, COMPARE_DIFFS, Role::ListItem, format!("Difference {} of {n}. {}", i + 1, c.describe_diff(i)), rect);
            it.on = c.current == Some(i);
            s.nodes.push(it);
        }
    }

    pub(super) fn a11y_keys(&self, s: &mut Snapshot, p: &crate::app::keys::KeysPanel) {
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
}
