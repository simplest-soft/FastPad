//! Nodes of one-line fields, the Markdown preview and the shortcuts editor.

use super::{KEYS, KEYS_CHANGE, KEYS_CLOSE, KEYS_FILTER, KEYS_LIST, KEYS_MESSAGE, KEYS_REMOVE, KEYS_RESET, LINK, MAX_LINKS, PREVIEW, SHORTCUT, colorref};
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
