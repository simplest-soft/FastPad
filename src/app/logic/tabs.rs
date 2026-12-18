//! Tab-strip layout: widths, scrolling, hit testing and drag targets.

/// Horizontal placement of one tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSlot {
    pub x: f32,
    pub w: f32,
}

pub const TAB_MIN_W: f32 = 64.0;
pub const TAB_MAX_W: f32 = 220.0;
pub const TAB_PAD: f32 = 12.0;
pub const TAB_CLOSE_W: f32 = 20.0;
pub const NEW_TAB_W: f32 = 30.0;
/// Room kept at the right end of the tab bar for the Markdown preview toggle.
pub const PREVIEW_BUTTON_W: f32 = 36.0;

/// Lays out tabs given their title widths. Tabs shrink (down to `TAB_MIN_W`) to fit
/// `avail`; beyond that the strip scrolls so the active tab stays visible.
/// Returns slots (x relative to the strip start, after scrolling) and the scroll offset.
pub fn layout_tabs(title_widths: &[f32], avail: f32, active: usize, scroll: f32) -> (Vec<TabSlot>, f32) {
    let natural: Vec<f32> = title_widths.iter().map(|w| (w + 2.0 * TAB_PAD + TAB_CLOSE_W).clamp(TAB_MIN_W, TAB_MAX_W)).collect();
    let total: f32 = natural.iter().sum();
    let room = (avail - NEW_TAB_W).max(TAB_MIN_W);
    let widths: Vec<f32> = if total <= room {
        natural
    } else {
        // Shrink the widest tabs first (water-filling).
        let mut lo = TAB_MIN_W;
        let mut hi = TAB_MAX_W;
        for _ in 0..30 {
            let cap = (lo + hi) / 2.0;
            let s: f32 = natural.iter().map(|w| w.min(cap)).sum();
            if s > room { hi = cap } else { lo = cap }
        }
        let cap = lo.max(TAB_MIN_W);
        natural.iter().map(|w| w.min(cap)).collect()
    };
    let total: f32 = widths.iter().sum();
    let mut scroll = scroll.clamp(0.0, (total - room).max(0.0));
    let start: f32 = widths[..active.min(widths.len())].iter().sum();
    if let Some(w) = widths.get(active) {
        if start < scroll {
            scroll = start;
        } else if start + w > scroll + room {
            scroll = start + w - room;
        }
    }
    let mut x = -scroll;
    let slots = widths
        .iter()
        .map(|&w| {
            let s = TabSlot { x, w };
            x += w;
            s
        })
        .collect();
    (slots, scroll)
}

/// Index of the tab under `x`, if any.
pub fn tab_at(slots: &[TabSlot], x: f32) -> Option<usize> {
    slots.iter().position(|s| x >= s.x && x < s.x + s.w)
}

/// Where a dragged tab should move to, given the pointer x.
pub fn drop_index(slots: &[TabSlot], from: usize, x: f32) -> usize {
    let mut to = from;
    for (i, s) in slots.iter().enumerate() {
        let mid = s.x + s.w / 2.0;
        if i < from && x < mid {
            to = to.min(i);
        }
        if i > from && x > mid {
            to = i;
        }
    }
    to
}
