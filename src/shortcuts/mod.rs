//! Commands (stable id + menu label), key chords, default bindings and user overrides.

mod doc;
mod keymap;
mod keys;

pub use doc::shortcuts_markdown;
pub use keymap::{Keymap, assign, reset, unusable_reason};
pub use keys::{KeyChord, vk_name};

macro_rules! commands {
    ($( $variant:ident => $id:literal, $label:literal, $keys:literal; )*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Command { $($variant),* }

        impl Command {
            pub const ALL: &'static [Command] = &[$(Command::$variant),*];
            /// Stable id used in settings ("shortcuts") and documentation.
            pub fn id(self) -> &'static str { match self { $(Command::$variant => $id),* } }
            /// Menu label (with `&` access keys).
            pub fn label(self) -> &'static str { match self { $(Command::$variant => $label),* } }
            /// Default shortcut ("" for none).
            pub fn default_keys(self) -> &'static str { match self { $(Command::$variant => $keys),* } }
        }
    };
}

commands! {
    NewTab => "file.new", "&New", "Ctrl+N";
    Open => "file.open", "&Open...", "Ctrl+O";
    Save => "file.save", "&Save", "Ctrl+S";
    SaveAs => "file.save_as", "Save &As...", "Ctrl+Shift+S";
    SaveAll => "file.save_all", "Save A&ll", "Ctrl+Shift+Alt+S";
    Reload => "file.reload", "&Reload from Disk", "";
    CloseTab => "file.close", "&Close Tab", "Ctrl+W";
    CloseOthers => "file.close_others", "Close &Other Tabs", "";
    CloseAll => "file.close_all", "Close All Ta&bs", "";
    ReopenClosed => "file.reopen_closed", "Reopen Closed &Tab", "Ctrl+Shift+T";
    Exit => "file.exit", "E&xit", "Alt+F4";
    NextTab => "tab.next", "Next Tab", "Ctrl+Tab";
    PrevTab => "tab.prev", "Previous Tab", "Ctrl+Shift+Tab";
    CopyPath => "tab.copy_path", "Copy &Path", "";
    OpenFolder => "tab.open_folder", "Open Containing &Folder", "";
    Undo => "edit.undo", "&Undo", "Ctrl+Z";
    Redo => "edit.redo", "&Redo", "Ctrl+Y";
    Cut => "edit.cut", "Cu&t", "Ctrl+X";
    Copy => "edit.copy", "&Copy", "Ctrl+C";
    Paste => "edit.paste", "&Paste", "Ctrl+V";
    SelectAll => "edit.select_all", "Select &All", "Ctrl+A";
    SelectLine => "edit.select_line", "Select &Line", "Ctrl+L";
    DuplicateLine => "edit.duplicate_line", "&Duplicate Line", "Ctrl+Shift+D";
    DeleteLine => "edit.delete_line", "D&elete Line", "Ctrl+Shift+K";
    MoveLineUp => "edit.move_line_up", "Move Line &Up", "Ctrl+Shift+Up";
    MoveLineDown => "edit.move_line_down", "Move Line Do&wn", "Ctrl+Shift+Down";
    JoinLines => "edit.join_lines", "&Join Lines", "Ctrl+J";
    Indent => "edit.indent", "&Indent", "";
    Unindent => "edit.unindent", "U&nindent", "";
    AddCaretAbove => "edit.add_caret_above", "Add Caret Above", "Ctrl+Alt+Up";
    AddCaretBelow => "edit.add_caret_below", "Add Caret Below", "Ctrl+Alt+Down";
    UpperCase => "edit.upper_case", "&UPPER CASE", "Ctrl+Shift+U";
    LowerCase => "edit.lower_case", "&lower case", "Ctrl+U";
    TitleCase => "edit.title_case", "&Title Case", "Alt+U";
    TrimTrailing => "edit.trim_trailing", "&Remove Trailing Whitespace", "";
    TabsToSpaces => "edit.tabs_to_spaces", "Ta&bs to Spaces", "";
    SpacesToTabs => "edit.spaces_to_tabs", "&Spaces to Tabs", "";
    InsertDateTime => "edit.insert_datetime", "Insert Date/&Time", "F5";
    FormatDocument => "edit.format", "&Format Document", "Shift+Alt+F";
    Minify => "edit.minify", "&Minify", "";
    Reindent => "edit.reindent", "&Reindent Lines", "";
    IndentSpaces => "format.indent_spaces", "Indent Using &Spaces", "";
    IndentTabs => "format.indent_tabs", "Indent Using &Tabs", "";
    IndentSize2 => "format.indent_size_2", "Indent Size &2", "";
    IndentSize3 => "format.indent_size_3", "Indent Size &3", "";
    IndentSize4 => "format.indent_size_4", "Indent Size &4", "";
    IndentSize8 => "format.indent_size_8", "Indent Size &8", "";
    IndentDetect => "format.indent_detect", "&Detect Indentation from Content", "";
    IndentDefault => "format.indent_default", "&Use Indentation from Settings", "";
    ConvertJson => "convert.json", "To &JSON", "";
    ConvertYaml => "convert.yaml", "To &YAML", "";
    ConvertXml => "convert.xml", "To &XML", "";
    ConvertCsv => "convert.csv", "To &CSV", "";
    ConvertTsv => "convert.tsv", "To &TSV", "";
    ConvertToml => "convert.toml", "To T&OML", "";
    EolCrlf => "format.eol_crlf", "Windows (CR&LF)", "";
    EolLf => "format.eol_lf", "Unix (&LF)", "";
    EolCr => "format.eol_cr", "Classic Mac (&CR)", "";
    EncUtf8 => "format.utf8", "UTF-&8", "";
    EncUtf8Bom => "format.utf8_bom", "UTF-8 with &BOM", "";
    EncUtf16Le => "format.utf16le", "UTF-16 &LE", "";
    EncUtf16Be => "format.utf16be", "UTF-16 B&E", "";
    EncAnsi => "format.ansi", "&Windows-1252", "";
    ReopenUtf8 => "file.reopen_utf8", "Reopen as UTF-&8", "";
    ReopenUtf16Le => "file.reopen_utf16le", "Reopen as UTF-16 &LE", "";
    ReopenUtf16Be => "file.reopen_utf16be", "Reopen as UTF-16 &BE", "";
    ReopenAnsi => "file.reopen_ansi", "Reopen as &Windows-1252", "";
    Find => "search.find", "&Find...", "Ctrl+F";
    Replace => "search.replace", "&Replace...", "Ctrl+H";
    FindNext => "search.find_next", "Find &Next", "F3";
    FindPrev => "search.find_prev", "Find &Previous", "Shift+F3";
    FindInTabs => "search.find_in_tabs", "Find in &All Tabs...", "Ctrl+Shift+F";
    GoToLine => "search.goto_line", "&Go to Line...", "Ctrl+G";
    WordWrap => "view.word_wrap", "&Word Wrap", "Alt+Z";
    LineNumbers => "view.line_numbers", "&Line Numbers", "";
    HighlightLine => "view.highlight_line", "&Highlight Current Line", "";
    StatusBar => "view.status_bar", "&Status Bar", "";
    ZoomIn => "view.zoom_in", "Zoom &In", "Ctrl+=";
    ZoomOut => "view.zoom_out", "Zoom &Out", "Ctrl+-";
    ZoomReset => "view.zoom_reset", "&Reset Zoom", "Ctrl+0";
    MarkdownPreview => "view.markdown_preview", "&Markdown Preview", "Ctrl+Shift+M";
    ThemeLight => "view.theme_light", "&Light", "";
    ThemeDark => "view.theme_dark", "&Dark", "";
    ThemeSystem => "view.theme_system", "&System", "";
    ChooseFont => "view.font", "&Font...", "";
    Compare => "tools.compare", "&Compare...", "Ctrl+D";
    NextDiff => "tools.next_diff", "&Next Difference", "F8";
    PrevDiff => "tools.prev_diff", "&Previous Difference", "Shift+F8";
    CompareRefresh => "tools.compare_refresh", "&Refresh Comparison", "";
    CompareIgnoreWs => "tools.compare_ignore_ws", "Ignore &Whitespace", "";
    CompareIgnoreCase => "tools.compare_ignore_case", "Ignore &Case", "";
    CloseCompare => "tools.close_compare", "Close Co&mparison", "";
    Settings => "tools.settings", "&Settings", "Ctrl+,";
    ExplorerMenu => "tools.explorer_menu", "\"&Edit with Lightpad\" in Explorer", "";
    ShowShortcuts => "help.shortcuts", "&Keyboard Shortcuts", "F1";
    About => "help.about", "&About Lightpad", "";
}

/// The part of the app a command belongs to: the prefix of its id ("file.new" is in `File`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandArea {
    File,
    Tab,
    Edit,
    Format,
    Convert,
    Search,
    View,
    Tools,
    Help,
}

const AREAS: &[(&str, CommandArea)] = &[
    ("file.", CommandArea::File),
    ("tab.", CommandArea::Tab),
    ("edit.", CommandArea::Edit),
    ("format.", CommandArea::Format),
    ("convert.", CommandArea::Convert),
    ("search.", CommandArea::Search),
    ("view.", CommandArea::View),
    ("tools.", CommandArea::Tools),
    ("help.", CommandArea::Help),
];

impl Command {
    /// The area of the command, from its id prefix.
    pub fn area(self) -> CommandArea {
        AREAS.iter().find(|(prefix, _)| self.id().starts_with(prefix)).map(|&(_, area)| area).expect("every command id starts with an area")
    }

    pub fn from_id(id: &str) -> Option<Command> {
        Command::ALL.iter().copied().find(|c| c.id() == id)
    }

    /// Menu label without `&` access keys.
    pub fn plain_label(self) -> String {
        self.label().replace('&', "")
    }

    /// Numeric id used for menu items (stable within a build).
    pub fn menu_id(self) -> u16 {
        1000 + Command::ALL.iter().position(|c| *c == self).unwrap() as u16
    }

    pub fn from_menu_id(id: u16) -> Option<Command> {
        id.checked_sub(1000).and_then(|i| Command::ALL.get(i as usize)).copied()
    }
}
