//! Edit commands: undo/redo, clipboard, selections, line operations, case, whitespace, formatting.

use crate::app::{App, logic, work};
use crate::editor::ops::CaseKind;
use crate::platform::{self};
use crate::shortcuts::Command;

impl App {
    /// Runs a edit command; commands of other areas are ignored.
    pub fn exec_edit(&mut self, c: Command) {
        use Command::*;
        match c {
            Undo => {
                if self.doc_mut().editor.undo() {
                    self.after_edit();
                }
            }
            Redo => {
                if self.doc_mut().editor.redo() {
                    self.after_edit();
                }
            }
            Cut | Copy => self.copy(c == Cut),
            Paste => self.paste(),
            SelectAll => {
                self.doc_mut().editor.select_all();
                self.after_move();
            }
            SelectLine => {
                self.doc_mut().editor.select_line();
                self.after_move();
            }
            DuplicateLine => self.edit_op(|e| e.duplicate_lines()),
            DeleteLine => self.edit_op(|e| e.delete_lines()),
            MoveLineUp => self.edit_op(|e| e.move_lines(-1)),
            MoveLineDown => self.edit_op(|e| e.move_lines(1)),
            JoinLines => self.edit_op(|e| e.join_lines()),
            Indent => self.edit_op(|e| e.indent_lines()),
            Unindent => self.edit_op(|e| e.unindent_lines()),
            AddCaretAbove => {
                self.doc_mut().editor.add_caret_vertical(-1);
                self.after_move();
            }
            AddCaretBelow => {
                self.doc_mut().editor.add_caret_vertical(1);
                self.after_move();
            }
            UpperCase => self.edit_op(|e| e.convert_case(CaseKind::Upper)),
            LowerCase => self.edit_op(|e| e.convert_case(CaseKind::Lower)),
            TitleCase => self.edit_op(|e| e.convert_case(CaseKind::Title)),
            TrimTrailing => self.edit_op(|e| e.trim_trailing_whitespace()),
            TabsToSpaces => self.edit_op(|e| e.tabs_to_spaces()),
            SpacesToTabs => self.edit_op(|e| e.spaces_to_tabs()),
            InsertDateTime => self.insert_date_time(),
            FormatDocument => self.start_format(work::FormatKind::Format),
            Minify => self.start_format(work::FormatKind::Minify),
            Reindent => self.start_format(work::FormatKind::Reindent),
            _ => {}
        }
    }

    /// F5 inserts the date and time; in the compare view it refreshes the comparison.
    fn insert_date_time(&mut self) {
        if self.compare.is_some() {
            self.compare_refresh();
            return;
        }
        let t = logic::datetime_text(platform::local_time());
        self.edit_op(move |e| e.insert(&t));
    }
}
