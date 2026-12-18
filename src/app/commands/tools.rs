//! Tools and help commands: compare, settings, Explorer menu, shortcuts, about.

use crate::app::App;
use crate::platform::{self, Buttons, Icon};
use crate::shortcuts::Command;

impl App {
    /// Runs a tools command; commands of other areas are ignored.
    pub fn exec_tools(&mut self, c: Command) {
        use Command::*;
        match c {
            Compare => self.compare_prompt(),
            NextDiff => self.compare_nav(true),
            PrevDiff => self.compare_nav(false),
            CompareRefresh => self.compare_refresh(),
            CompareIgnoreWs => self.compare_toggle(true),
            CompareIgnoreCase => self.compare_toggle(false),
            CloseCompare => {
                self.compare = None;
                self.invalidate();
            }
            Settings => self.open_settings(),
            ExplorerMenu => self.toggle_explorer_menu(),
            ShowShortcuts => self.toggle_shortcuts(),
            About => {
                let msg = format!(
                    "Lightpad {}\n\nAn ultra-fast native text editor for Windows.\n\nCopyright © 2026 Simplest Soft.\nLicensed under the GNU Affero General Public License v3.0.\n\nData folder: {}",
                    env!("CARGO_PKG_VERSION"),
                    self.data_dir.display()
                );
                platform::message_box(self.hwnd, &msg, "About Lightpad", Buttons::Ok, Icon::Info);
            }
            _ => {}
        }
    }
}
