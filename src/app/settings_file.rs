//! settings.json opened in the editor: unknown keys are underlined, and hovering one shows a
//! tooltip saying that Lightpad ignores it.

use super::App;
use super::paint::outline;
use crate::document::canonical_key;
use crate::ui::gfx::RectF;
use std::path::PathBuf;
use std::rc::Rc;

/// An underlined range of the document: char start, char end, tooltip text.
pub type Mark = (usize, usize, String);

/// Unknown keys of the active document, computed again when it changes.
#[derive(Default)]
pub struct Marks {
    key: Option<(u64, u64, Option<PathBuf>)>,
    marks: Rc<Vec<Mark>>,
}

/// Larger documents are not scanned (settings files are small).
const MAX_BYTES: usize = 1 << 20;

/// The tooltip text for an unknown key.
pub fn unknown_message(name: &str) -> String {
    format!("Unknown setting \"{name}\": Lightpad ignores it")
}

impl App {
    /// Whether the active document is the settings file.
    pub fn editing_settings(&self) -> bool {
        self.doc().path.as_deref().is_some_and(|p| canonical_key(p) == canonical_key(&self.settings_path))
    }

    /// The unknown keys to underline in the active document (none unless it is settings.json).
    pub fn settings_marks(&mut self) -> Rc<Vec<Mark>> {
        let d = self.doc();
        let key = (d.id, d.editor.version, d.path.clone());
        if self.settings_marks.key.as_ref() == Some(&key) {
            return self.settings_marks.marks.clone();
        }
        let rope = &d.editor.rope;
        let marks: Vec<Mark> = if rope.len_bytes() <= MAX_BYTES && self.editing_settings() {
            let text = rope.to_string();
            crate::config::unknown_keys(&text).into_iter().map(|(a, b, name)| (rope.byte_to_char(a), rope.byte_to_char(b), unknown_message(&name))).collect()
        } else {
            Vec::new()
        };
        self.settings_marks = Marks { key: Some(key), marks: Rc::new(marks) };
        self.settings_marks.marks.clone()
    }

    /// Shows or hides the tooltip for the mouse at (x, y); `over_text` is false outside the
    /// text area.
    pub fn update_hover_tip(&mut self, x: f32, y: f32, over_text: bool) {
        let tip = if over_text && self.compare.is_none() && self.keys.is_none() {
            let marks = self.settings_marks();
            if marks.is_empty() {
                None
            } else {
                let pos = self.pos_at_point(x, y);
                marks.iter().find(|m| m.0 <= pos && pos < m.1).map(|m| m.2.clone())
            }
        } else {
            None
        };
        let same = match (&tip, &self.hover_tip) {
            (None, None) => true,
            (Some(t), Some((old, ..))) => t == old,
            _ => false,
        };
        if !same {
            self.hover_tip = tip.map(|t| (t, x, y));
            // The tooltip covers editor rows: draw them all again.
            self.row_memo = None;
            self.invalidate();
        }
    }

    /// Hides the tooltip (mouse left, key pressed, scrolled).
    pub fn clear_hover_tip(&mut self) {
        if self.hover_tip.take().is_some() {
            self.row_memo = None;
            self.invalidate();
        }
    }

    /// Where the tooltip is drawn: below the mouse, kept inside the window.
    pub fn hover_tip_rect(&mut self) -> Option<RectF> {
        let (text, x, y) = self.hover_tip.clone()?;
        let ui = self.look.fonts.ui.clone();
        let w = self.text_width(&text, &ui) + 16.0;
        let h = self.look.fonts.ui_m.line_h + 10.0;
        let (cw, ch) = self.client;
        let l = x.min(cw - w).max(0.0);
        let t = if y + 20.0 + h <= ch { y + 20.0 } else { (y - 8.0 - h).max(0.0) };
        Some(RectF::xywh(l.round(), t.round(), w.ceil(), h.ceil()))
    }

    /// Paints the tooltip over everything else.
    pub(super) fn paint_hover_tip(&mut self) {
        let Some(r) = self.hover_tip_rect() else { return };
        let Some((text, ..)) = self.hover_tip.clone() else { return };
        self.surface.fill(r, self.look.pal.input_bg);
        outline(&mut self.surface, r, 1.0, self.look.pal.input_border);
        let ui = self.look.fonts.ui.clone();
        self.text_at(&text, &ui, r.l + 8.0, r.t + 5.0, r.w(), self.look.pal.fg);
    }
}
