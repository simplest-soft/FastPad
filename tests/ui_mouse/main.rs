//! Mouse input over every area of the window: tabs, find bar, status bar, gutter, text, scroll
//! bars, preview, comparison; drags, auto-scroll and the wheel.

use lightpad::app::App;
use lightpad::app::compare::CompareButton;
use lightpad::app::find::FindButton;
use lightpad::app::input::{Area, Button};
use lightpad::app::logic::StatusKind;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::gfx::RectF;

mod preview_scroll;
mod status_text;
mod tabs_find;
mod zoom_compare;

fn mid(r: RectF) -> (f32, f32) {
    ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0)
}

fn press(a: &mut App, b: Button, x: f32, y: f32) {
    a.on_mouse_down(b, x, y, false, false, false);
    a.on_mouse_up(b, x, y);
}

/// Lets a second click count as a new single click.
fn forget_click(a: &mut App) {
    a.mouse.last_click = None;
}

trait StepF32 {
    fn step_by_f32(self, s: f32) -> Vec<f32>;
}

impl StepF32 for std::ops::Range<f32> {
    fn step_by_f32(self, s: f32) -> Vec<f32> {
        let mut v = Vec::new();
        let mut x = self.start;
        while x < self.end {
            v.push(x);
            x += s;
        }
        v
    }
}
