//! UI tests: compare, format, convert, Markdown preview, Explorer menu, menus, misc commands.

use lightpad::app::input::Button;
use lightpad::diff::HunkKind;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};

mod compare;
mod convert_preview;
mod formatting;
mod indentation;
mod status_menus;

fn set_lang(t: &TestApp, l: Lang) {
    t.with(|a| a.set_language(Some(l)));
}
