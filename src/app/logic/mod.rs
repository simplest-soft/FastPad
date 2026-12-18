//! Pure application logic, extracted from `App` so it can be unit-tested: argument parsing,
//! tab-strip layout, status-bar items, window title, go-to-line parsing, format ranges.

mod args;
mod status;
mod tabs;
mod text;

pub use args::{Args, decode_paths, encode_paths, instance_key, parse_args, split_command};
pub use status::{StatusInfo, StatusItem, StatusKind, status_items};
pub use tabs::{NEW_TAB_W, PREVIEW_BUTTON_W, TAB_CLOSE_W, TAB_MAX_W, TAB_MIN_W, TAB_PAD, TabSlot, drop_index, layout_tabs, tab_at};
pub use text::{changed_lines, datetime_text, detect_indent, format_range, group_thousands, next_untitled, overlay_selected, parse_goto, remap_caret, window_title};
