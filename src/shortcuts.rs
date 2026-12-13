//! Commands (stable id + menu label), key chords, default bindings and user overrides.

use std::collections::BTreeMap;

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

impl Command {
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

/// A key combination: modifiers plus a Windows virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub vk: u16,
}

const NAMED_KEYS: &[(&str, u16)] = &[
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Escape", 0x1B),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("=", 0xBB),
    ("-", 0xBD),
    (",", 0xBC),
    (".", 0xBE),
    ("/", 0xBF),
    (";", 0xBA),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
    ("Pause", 0x13),
    ("NumMultiply", 0x6A),
    ("NumAdd", 0x6B),
    ("NumSubtract", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDivide", 0x6F),
];

const ALIASES: &[(&str, u16)] =
    &[("esc", 0x1B), ("return", 0x0D), ("del", 0x2E), ("ins", 0x2D), ("pgup", 0x21), ("pgdn", 0x22), ("plus", 0xBB), ("minus", 0xBD), ("comma", 0xBC), ("period", 0xBE)];

pub fn vk_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => NAMED_KEYS.iter().find(|(_, v)| *v == vk).map(|(n, _)| n.to_string()).unwrap_or_else(|| format!("VK{vk:02X}")),
    }
}

fn parse_key(name: &str) -> Option<u16> {
    let n = name.trim();
    if n.len() == 1 {
        let c = n.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u16);
        }
        if c == '+' {
            return Some(0xBB);
        }
    }
    if let Some(num) = n.strip_prefix(['F', 'f'])
        && let Ok(k) = num.parse::<u16>()
        && (1..=24).contains(&k)
    {
        return Some(0x6F + k);
    }
    if let Some(num) = n.strip_prefix("Num")
        && let Ok(k) = num.parse::<u16>()
        && k <= 9
    {
        return Some(0x60 + k);
    }
    let lower = n.to_ascii_lowercase();
    NAMED_KEYS.iter().find(|(k, _)| k.to_ascii_lowercase() == lower).or_else(|| ALIASES.iter().find(|(k, _)| *k == lower)).map(|(_, v)| *v)
}

impl KeyChord {
    pub fn new(ctrl: bool, shift: bool, alt: bool, vk: u16) -> Self {
        KeyChord { ctrl, shift, alt, vk }
    }

    /// Parses "Ctrl+Shift+T", "Alt+F4", "Ctrl+=", "Ctrl++".
    pub fn parse(s: &str) -> Option<KeyChord> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (mods, key) = if let Some(stripped) = s.strip_suffix("++") {
            (stripped, "+")
        } else {
            match s.rfind('+') {
                Some(i) => (&s[..i], &s[i + 1..]),
                None => ("", s),
            }
        };
        let mut c = KeyChord::new(false, false, false, parse_key(key)?);
        for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" => c.alt = true,
                _ => return None,
            }
        }
        Some(c)
    }

    pub fn display(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        s.push_str(&vk_name(self.vk));
        s
    }
}

/// Active key bindings.
#[derive(Clone, Debug)]
pub struct Keymap {
    bindings: BTreeMap<KeyChord, Command>,
    by_command: BTreeMap<Command, KeyChord>,
}

impl Keymap {
    /// Builds the keymap from defaults plus `overrides` (command id -> chord; "" unbinds).
    /// Returns the keymap and human-readable errors (unknown ids, bad chords, conflicts).
    pub fn build(overrides: &BTreeMap<String, String>) -> (Keymap, Vec<String>) {
        let mut errors = Vec::new();
        let mut assigned: BTreeMap<Command, Option<KeyChord>> = BTreeMap::new();
        for &c in Command::ALL {
            assigned.insert(c, KeyChord::parse(c.default_keys()));
        }
        for (id, keys) in overrides {
            let Some(cmd) = Command::from_id(id) else {
                errors.push(format!("shortcuts: unknown command \"{id}\""));
                continue;
            };
            if keys.trim().is_empty() {
                assigned.insert(cmd, None);
                continue;
            }
            match KeyChord::parse(keys) {
                Some(k) => {
                    // An override takes the chord from any default binding.
                    for (other, ok) in assigned.iter_mut() {
                        if *other != cmd && *ok == Some(k) && !overrides.contains_key(other.id()) {
                            *ok = None;
                        }
                    }
                    assigned.insert(cmd, Some(k));
                }
                None => errors.push(format!("shortcuts: \"{id}\": cannot parse \"{keys}\"")),
            }
        }
        let mut bindings = BTreeMap::new();
        let mut by_command = BTreeMap::new();
        for (cmd, k) in assigned {
            let Some(k) = k else { continue };
            if let Some(prev) = bindings.get(&k) {
                errors.push(format!("shortcuts: {} is assigned to both \"{}\" and \"{}\"", k.display(), Command::id(*prev), cmd.id()));
                continue;
            }
            bindings.insert(k, cmd);
            by_command.insert(cmd, k);
        }
        (Keymap { bindings, by_command }, errors)
    }

    pub fn lookup(&self, k: KeyChord) -> Option<Command> {
        self.bindings.get(&k).copied()
    }

    pub fn chord_for(&self, c: Command) -> Option<KeyChord> {
        self.by_command.get(&c).copied()
    }

    pub fn display_for(&self, c: Command) -> String {
        self.chord_for(c).map(|k| k.display()).unwrap_or_default()
    }

    /// Whether `c`'s shortcut differs from its default.
    pub fn is_changed(&self, c: Command) -> bool {
        self.chord_for(c) != KeyChord::parse(c.default_keys())
    }

    /// (command, shortcut) for every command, in declaration order.
    pub fn table(&self) -> Vec<(Command, String)> {
        Command::ALL.iter().map(|&c| (c, self.display_for(c))).collect()
    }
}

/// Why `k` cannot be a shortcut, if it cannot: shortcuts need Ctrl or Alt (plain and Shift
/// keys type text and move the caret), except the function keys; and the key must have a name
/// that settings.json can hold.
pub fn unusable_reason(k: KeyChord) -> Option<&'static str> {
    let f_key = (0x70..=0x87).contains(&k.vk);
    if !(k.ctrl || k.alt || f_key) {
        return Some("A shortcut needs Ctrl or Alt, or a function key (F1 to F24).");
    }
    if KeyChord::parse(&k.display()) != Some(k) {
        return Some("This key cannot be used in a shortcut.");
    }
    None
}

/// Overrides after giving `cmd` the shortcut `chord` (`None` removes its shortcut). A command
/// that held the chord loses it; it is returned so the change can be reported. Overrides equal
/// to the default are dropped, so settings.json lists only real changes.
pub fn assign(overrides: &BTreeMap<String, String>, cmd: Command, chord: Option<KeyChord>) -> (BTreeMap<String, String>, Option<Command>) {
    let (km, _) = Keymap::build(overrides);
    let mut out = overrides.clone();
    let taken = chord.and_then(|k| km.lookup(k)).filter(|&o| o != cmd);
    if let Some(o) = taken {
        set_override(&mut out, o, None);
    }
    set_override(&mut out, cmd, chord);
    (out, taken)
}

/// Overrides after putting `cmd` back to its default shortcut (taking it from any command that
/// was given that chord).
pub fn reset(overrides: &BTreeMap<String, String>, cmd: Command) -> (BTreeMap<String, String>, Option<Command>) {
    assign(overrides, cmd, KeyChord::parse(cmd.default_keys()))
}

fn set_override(out: &mut BTreeMap<String, String>, cmd: Command, chord: Option<KeyChord>) {
    if chord == KeyChord::parse(cmd.default_keys()) {
        out.remove(cmd.id());
    } else {
        out.insert(cmd.id().to_string(), chord.map(|k| k.display()).unwrap_or_default());
    }
}

/// Markdown table of all commands and their default shortcuts (docs\SHORTCUTS.md).
pub fn shortcuts_markdown() -> String {
    let (km, _) = Keymap::build(&BTreeMap::new());
    let mut s = String::from(
        "# Keyboard shortcuts\n\n<!-- Generated by `cargo run --example shortcuts_doc`. Do not edit. -->\n\n\
         Override any binding in `settings.json` under `\"shortcuts\"` with the command id, for example\n\
         `\"shortcuts\": { \"edit.duplicate_line\": \"Ctrl+Alt+D\" }`. An empty string removes a binding.\n\n\
         | Command | Id | Default shortcut |\n|---|---|---|\n",
    );
    for (c, k) in km.table() {
        let k = if k.is_empty() { String::new() } else { format!("`{k}`") };
        s.push_str(&format!("| {} | `{}` | {} |\n", c.plain_label(), c.id(), k));
    }
    s.push_str(
        "\nAlso available: Tab / Shift+Tab (indent / unindent selected lines), Ctrl+Click (add a caret), \
         Ctrl+Backspace / Ctrl+Delete (delete word), Ctrl+Wheel (zoom), \
         middle-click on a tab (close it), F5 inside a comparison (refresh).\n",
    );
    s
}
