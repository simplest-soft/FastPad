//! Nodes of the compare view: its buttons and status, both sides as read-only documents, and
//! the list of differences.

use super::{COMPARE, COMPARE_BUTTON, COMPARE_DIFFS, COMPARE_LEFT, COMPARE_RIGHT, COMPARE_STATUS, DIFF, MAX_DIFF_ITEMS};
use crate::a11y::{DocText, Node, ROOT, Role, Snapshot, TextGeom};
use crate::app::App;
use crate::app::compare::{CompareButton as B, CompareState, Row};
use crate::shortcuts::Command;
use crate::ui::gfx::RectF;
use ropey::Rope;
use std::ops::Range;

/// One side of the comparison.
struct SideView<'a> {
    /// 0 = left, 1 = right.
    side: usize,
    title: &'a str,
    rope: &'a Rope,
    lines: &'a [String],
}

impl SideView<'_> {
    fn of(c: &CompareState, side: usize) -> SideView<'_> {
        if side == 0 {
            SideView { side, title: &c.left.title, rope: &c.left_rope, lines: &c.left_lines }
        } else {
            SideView { side, title: &c.right.title, rope: &c.right_rope, lines: &c.right_lines }
        }
    }

    /// The line of this side shown in a row (None opposite a missing line).
    fn line_of(&self, r: &Row) -> Option<usize> {
        if self.side == 0 { r.l } else { r.r }
    }

    /// Char range of the lines of `rows` on this side (the current difference).
    fn selection(&self, c: &CompareState, rows: Range<usize>) -> Option<(usize, usize)> {
        let ls: Vec<usize> = c.rows[rows].iter().filter_map(|r| self.line_of(r)).collect();
        let (a, b) = (*ls.first()?, *ls.last()?);
        Some((self.rope.line_to_char(a), self.rope.line_to_char(b) + self.lines[b].chars().count()))
    }
}

impl App {
    pub(super) fn a11y_compare(&self, s: &mut Snapshot, c: &CompareState) {
        let mut n = Node::new(COMPARE, ROOT, Role::Group, "Compare view", self.geom.content);
        n.help = "F8 and Shift+F8 go to the next and previous difference. Esc closes the comparison.".into();
        s.nodes.push(n);
        self.a11y_compare_buttons(s, c);
        let mut status = Node::new(COMPARE_STATUS, COMPARE, Role::Text, compare_status(c), RectF::default());
        status.focusable = false;
        s.nodes.push(status);
        // The two sides as read-only documents; the current difference is their selection.
        let current = c.current.filter(|&i| i < c.diffs.len()).map(|i| c.diff_rows(i));
        for (side, id) in [(0usize, COMPARE_LEFT), (1, COMPARE_RIGHT)] {
            self.a11y_compare_side(s, c, &SideView::of(c, side), id, current.clone());
        }
        self.a11y_diff_list(s, c);
    }

    fn a11y_compare_buttons(&self, s: &mut Snapshot, c: &CompareState) {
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
    }

    /// A side as a read-only document, with the geometry of the rows on screen.
    fn a11y_compare_side(&self, s: &mut Snapshot, c: &CompareState, sv: &SideView, id: u32, current: Option<Range<usize>>) {
        let pane = c.panes[sv.side];
        let name = format!("{} side: {}", if sv.side == 0 { "Left" } else { "Right" }, sv.title);
        let mut n = Node::new(id, COMPARE, Role::Document, name, pane);
        n.text = Some(s.texts.len());
        s.nodes.push(n);
        let mut lines = Vec::new();
        for &(ri, y) in &c.shown {
            if let Some(li) = c.rows.get(ri).and_then(|r| sv.line_of(r)).filter(|&li| li < sv.lines.len()) {
                lines.push((sv.rope.line_to_char(li), sv.lines[li].chars().count(), y, 1));
            }
        }
        let sel = current.and_then(|rows| sv.selection(c, rows)).unwrap_or((0, 0));
        let m = self.look.fonts.m;
        s.texts.push(DocText {
            rope: sv.rope.clone(),
            selections: vec![sel],
            caret: sel.0,
            read_only: true,
            exact: true,
            geom: TextGeom {
                area: RectF::new(pane.l + c.gutter_w, pane.t, pane.r, pane.b),
                lines,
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

    /// The differences as a list; an item's rectangle covers its rows on screen.
    fn a11y_diff_list(&self, s: &mut Snapshot, c: &CompareState) {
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
}

fn compare_status(c: &CompareState) -> String {
    if c.computing {
        "Comparing...".to_string()
    } else if c.diffs.is_empty() {
        "The documents are identical.".to_string()
    } else {
        format!("{} difference(s)", c.diffs.len())
    }
}
