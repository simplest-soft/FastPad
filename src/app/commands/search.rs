//! Search commands: find, replace, find in tabs, go to line.

use crate::app::App;
use crate::shortcuts::Command;

impl App {
    /// Runs a search command; commands of other areas are ignored.
    pub fn exec_search(&mut self, c: Command) {
        use Command::*;
        match c {
            Find | Replace | FindInTabs => self.open_find(c),
            FindNext => self.find_next(true),
            FindPrev => self.find_next(false),
            GoToLine => self.open_goto(),
            _ => {}
        }
    }
}
