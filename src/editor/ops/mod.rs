//! Editing operations: newline/indent, deletion, line operations, case and whitespace.

mod clipboard;
mod lines;
mod transform;
mod typing;

pub use clipboard::split_lines;
pub use transform::convert_case_str;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseKind {
    Upper,
    Lower,
    Title,
}
