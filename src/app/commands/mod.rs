//! Running menu and keyboard commands: what every command does first, then the handler of
//! the command's area.

mod edit;
mod file;
mod format;
mod search;
mod tools;
mod view;

use super::App;
use crate::shortcuts::{Command, CommandArea};

impl App {
    pub fn exec(&mut self, c: Command) {
        use Command::*;
        if self.ws.docs.is_empty() {
            self.new_tab();
        }
        let a = self.ws.docs.active();
        self.ensure_loaded(a);
        // Any other command closes the shortcuts editor (F1 toggles it).
        if self.keys.is_some() && c != ShowShortcuts {
            self.close_shortcuts();
        }
        // Editing commands seal typing groups and reset vertical goals.
        self.goal_cols = None;
        match c.area() {
            CommandArea::File | CommandArea::Tab => self.exec_file(c),
            CommandArea::Edit => self.exec_edit(c),
            CommandArea::Format | CommandArea::Convert => self.exec_format(c),
            CommandArea::Search => self.exec_search(c),
            CommandArea::View => self.exec_view(c),
            CommandArea::Tools | CommandArea::Help => self.exec_tools(c),
        }
    }
}
