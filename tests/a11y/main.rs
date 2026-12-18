//! Accessibility: colour contrast, text units for UI Automation, the UIA tree and its
//! patterns, keyboard access, and Windows accessibility settings.

use lightpad::a11y::text::{self, Unit};
use lightpad::a11y::uia;
use lightpad::a11y::{self as ax, DocText, Node, ROOT, Role, Snapshot, TextGeom};
use lightpad::app::logic;
use lightpad::syntax::{Span, TOK_COUNT, Tok};
use lightpad::ui::gfx::{Color, RectF, contrast_ratio, rgb};
use lightpad::ui::theme::Palette;
use ropey::Rope;
use windows::Win32::UI::Accessibility::*;

mod contrast;
mod snapshot;
mod text_units;

#[cfg(feature = "testkit")]
mod ui;
