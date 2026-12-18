//! The status bar: the message on the left, the document's state on the right.

use crate::app::App;
use crate::app::logic::{self, StatusInfo, StatusItem, StatusKind};
use crate::ui::gfx::RectF;

/// A right-aligned item laid out at `x`.
struct PlacedItem {
    kind: StatusKind,
    text: String,
    x: f32,
}

impl App {
    pub(super) fn paint_status(&mut self, r: RectF) {
        self.surface.fill(r, self.look.pal.status_bg);
        self.surface.fill(RectF::new(r.l, r.t, r.r, r.t + 1.0), self.look.pal.border);
        let (items, message) = self.status_bar_items();
        let (right, message_r) = self.place_right_status_items(&items[1..], r);
        self.paint_status_message(&items[0].text, &message, r, message_r);
        self.geom.status_hits = self.paint_right_status_items(right, r);
    }

    /// The items to show (the message first) and the message itself.
    fn status_bar_items(&self) -> (Vec<StatusItem>, String) {
        let d = self.doc();
        let e = &d.editor;
        let p = e.primary();
        let message = if self.status_msg.is_empty() && !d.loaded { "Loading...".to_string() } else { self.status_msg.clone() };
        let info = StatusInfo {
            line: e.line_of(p.head),
            col: crate::editor::movement::display_col(&e.rope, p.head, e.tab_width),
            sel_chars: e.selections().iter().map(|s| s.len()).sum(),
            sel_lines: if p.is_empty() { 0 } else { e.line_of(p.end()) - e.line_of(p.start()) + 1 },
            carets: e.selections().len(),
            total_chars: e.len_chars(),
            indent: (e.insert_spaces, e.tab_width),
            encoding: d.encoding.name(),
            line_ending: d.line_ending.name(),
            language: self.current_lang().name(),
            wrap: d.word_wrap,
            modified: d.is_dirty(),
            message: &message,
        };
        (logic::status_items(&info), message)
    }

    /// Lays out the non-empty items right to left from the right edge. Returns them (right
    /// to left) and the left edge of the leftmost one.
    fn place_right_status_items(&mut self, items: &[StatusItem], r: RectF) -> (Vec<PlacedItem>, f32) {
        let ui = self.look.fonts.ui.clone();
        let mut x = r.r - 10.0;
        let mut placed = Vec::new();
        for it in items.iter().rev().filter(|it| !it.text.is_empty()) {
            x -= self.text_width(&it.text, &ui) + 16.0;
            placed.push(PlacedItem { kind: it.kind, text: it.text.clone(), x });
        }
        (placed, x)
    }

    /// The message, in the error colour when something failed; it gets the room the other
    /// items leave.
    fn paint_status_message(&mut self, text: &str, message: &str, r: RectF, right_l: f32) {
        let ui = self.look.fonts.ui.clone();
        let w = (right_l - 20.0).max(0.0);
        self.uia.status = vec![(RectF::new(r.l, r.t, r.l + 10.0 + w, r.b), StatusKind::Message, text.to_string())];
        let failed = message.starts_with("Cannot") || message.contains("failed");
        let color = if failed { self.look.pal.error } else { self.look.pal.status_fg };
        self.text_at(text, &ui, r.l + 10.0, self.status_text_top(r), w, color);
    }

    /// The right-aligned items; returns the hits of those that open a menu or run a command.
    fn paint_right_status_items(&mut self, items: Vec<PlacedItem>, r: RectF) -> Vec<(RectF, StatusKind)> {
        let ui = self.look.fonts.ui.clone();
        let ty = self.status_text_top(r);
        let mut hits = Vec::new();
        for PlacedItem { kind, text, x } in items {
            let w = self.text_width(&text, &ui) + 16.0;
            let hr = RectF::new(x, r.t + 1.0, x + w, r.b);
            self.uia.status.push((hr, kind, text.clone()));
            let clickable = is_clickable(kind);
            if clickable && self.mouse.hover_status == Some(kind) {
                self.surface.fill(hr, self.look.pal.status_hover);
            }
            self.text_at(&text, &ui, x + 8.0, ty, w, self.look.pal.status_fg);
            if clickable {
                hits.push((hr, kind));
            }
        }
        hits
    }

    fn status_text_top(&self, r: RectF) -> f32 {
        r.t + (r.h() - self.look.fonts.ui_m.line_h) / 2.0
    }
}

/// Items that open a menu or run a command when clicked.
fn is_clickable(kind: StatusKind) -> bool {
    matches!(kind, StatusKind::Indent | StatusKind::Encoding | StatusKind::LineEnding | StatusKind::Language | StatusKind::Wrap | StatusKind::Position)
}
