# Lightpad user guide

Lightpad is a fast plain-text and code editor for Windows. This guide covers everyday use.
For every keyboard shortcut see [SHORTCUTS.md](SHORTCUTS.md), or press F1 to see, change, remove
or reset shortcuts inside Lightpad.

## Starting

- From the Start menu, from "Edit with Lightpad" in File Explorer, or from a terminal:
  ```
  lightpad file1.txt file2.md      open files
  lightpad --new-instance          always open a separate window
  lightpad --dump-session out.json write the saved session as JSON (useful for bug reports)
  ```
- Only one window runs per data folder. Starting Lightpad again (or using "Edit with Light
  Text") opens the files as tabs in the window that is already running.
- Drag files onto the window to open them.

## Your work is always kept

Lightpad saves its state continuously, so you never have to answer "Save changes?" when
closing the window:

- Closing the window keeps every tab, **including unsaved text**, the caret, the selection and
  the scroll position. The next start shows everything exactly as you left it.
- If Windows or Lightpad crashes, the same happens: edits are written to a recovery journal
  within about a second (`autosave_interval_ms`), in the background.
- Closed tabs can be reopened with Ctrl+Shift+T (the last 50 by default, `closed_tab_history`).
- Files you have open are never changed on disk unless you save them. A tab whose file changed
  on disk while you were away reloads automatically if it had no unsaved edits; otherwise you
  are asked.

Set `"restore_session": "ask"` or `"never"` in the settings if you prefer to start empty.

## Tabs

- Ctrl+N new tab, Ctrl+W close, Ctrl+Tab / Ctrl+Shift+Tab switch.
- Drag tabs to reorder them; middle-click closes. Right-click a tab for Copy Path, Open
  Containing Folder and Close Others.
- Tabs with unsaved changes show a filled dot where the close button is (the button appears
  when you point at the tab). Closing such a tab asks whether to save it: Yes saves, No
  closes without saving (the text can still be brought back with Ctrl+Shift+T), Cancel keeps
  the tab open. Closing the window never asks: every tab is kept for next time.

## Editing

- **Multiple carets:** Ctrl+click adds or removes a caret; Ctrl+Alt+Up/Down adds one on the line
  above or below. Escape goes back to one caret.
- **Column selection:** hold Alt and drag. Typing then edits every line.
- Line operations: duplicate, delete, move up/down, join, remove trailing whitespace, change
  case, insert date/time, indent/unindent with Tab / Shift+Tab.
- Auto-indent keeps the indentation of the previous line (`auto_indent`).
- Tabs or spaces: `insert_spaces` and `tab_width`. Edit > Tabs to Spaces / Spaces to Tabs
  converts existing text.
- Unicode, emoji and IME input (Chinese, Japanese, Korean) are supported.

## Find and replace

- Ctrl+F find, Ctrl+H replace, F3 / Shift+F3 next and previous.
- Options: match case, whole word, regular expression. Regular expressions use the Rust `regex`
  syntax; in the replacement, `$1` or `${name}` insert groups.
- Searches in large files run in the background; the editor stays responsive.
- Ctrl+Shift+F finds in all open tabs and lists the results; click one to jump to it.
- Ctrl+G goes to a line (`line` or `line:column`).

## Compare

Tools > Compare (Ctrl+D) compares the current tab with another tab or a file. Differences are
shown side by side with changed characters highlighted; F8 / Shift+F8 move between them.
Options ignore whitespace or case.

## Syntax highlighting

23 languages: C, C++, C#, Java, Kotlin, Go, Rust, JavaScript, TypeScript, Python, PowerShell,
Batch, Shell, SQL, JSON, XML, HTML, CSS, YAML, TOML, INI, Markdown, CSV/TSV. The language is
picked from the file name or content; click the language in the status bar to change it.

## Formatting and conversion

- Edit > Format Document (Shift+Alt+F): JSON (comments kept), XML/HTML, YAML, and reindenting
  of brace languages and Python. Minify is available for JSON, XML and HTML.
- **Indentation** (tabs or spaces, and the size) is chosen per tab: click the indentation item
  in the status bar ("Spaces: 4") or use Edit > Indentation. Format Document, Reindent, the
  Tab key, auto-indent and the width of tab characters follow it, and it is remembered with
  the tab. "Detect Indentation from Content" picks what the text already uses; "Use
  Indentation from Settings" goes back to `insert_spaces` and `tab_width`. YAML is formatted
  with two spaces unless the tab has its own choice (YAML cannot use tabs).
- External formatters can be configured per language in the settings:
  ```json
  "formatters": { "python": "black -q -", "rust": "rustfmt --edition 2024" }
  ```
  The text is sent on standard input and the result read from standard output; `{file}` in
  the command is replaced by the file name.
- Convert: JSON, YAML, XML, CSV, TSV and TOML convert into each other. The result opens in a new
  tab, and anything that could not be represented exactly (for example `null` in TOML) is
  listed in a message.

## Markdown preview

Ctrl+Shift+M, or the preview button at the right end of the tab bar (shown for Markdown
documents), shows a live preview next to the document. Drag the divider to resize it
(`markdown_preview_width`). Clicking a link opens it in your browser; this is the only time
Lightpad uses the network.

## Encodings and line endings

- Files are detected as UTF-8 (with or without BOM), UTF-16 LE/BE or Windows-1252.
- The status bar shows the encoding and line ending; click them to change. "Reopen as..."
  reinterprets the file if the detection was wrong.
- Saving in Windows-1252 warns about characters that cannot be represented.
- New documents use `default_encoding` and `default_line_ending`.

## Large files

Files of hundreds of megabytes open in well under a second. Above `large_file_warning_mb`
(512 MB by default) you are asked first. Syntax highlighting and word wrap work on what is
visible, so scrolling stays fast.

## Settings

Tools > Settings (Ctrl+,) opens `settings.json` as a tab. It is JSON with comments; saving it
applies the changes immediately. Invalid values are reported and ignored. Unknown settings are
ignored without a message box: in the editor they get a wavy underline, hovering one shows
a tooltip saying so, and saving lists them in the status bar. Choosing a theme in the View menu
saves it to `theme`, so it is kept the next time Lightpad starts.

| Setting | Default | Values |
|---|---|---|
| `theme` | `"system"` | `"light"`, `"dark"`, `"system"` |
| `font_family` | `"Cascadia Mono"` | any installed font (falls back to Consolas) |
| `font_size` | `11` | 6 to 72 |
| `tab_width` | `4` | 1 to 16 |
| `insert_spaces` | `true` | |
| `word_wrap` | `false` | |
| `line_numbers` | `true` | |
| `highlight_current_line` | `true` | |
| `auto_indent` | `true` | |
| `show_status_bar` | `true` | |
| `default_encoding` | `"UTF-8"` | `"UTF-8"`, `"UTF-8 BOM"`, `"UTF-16 LE"`, `"UTF-16 BE"`, `"Windows-1252"` |
| `default_line_ending` | `"CRLF"` | `"CRLF"`, `"LF"`, `"CR"` |
| `autosave_interval_ms` | `1000` | 200 to 60000 |
| `restore_session` | `"always"` | `"always"`, `"ask"`, `"never"` |
| `remember_closed_tabs` | `true` | |
| `closed_tab_history` | `50` | 0 to 1000 |
| `startup_new_tab` | `true` | open an empty tab when nothing is restored |
| `large_file_warning_mb` | `512` | |
| `caret_blink` | `true` | |
| `follow_text_size` | `true` | Make the editor and preview text larger with Windows' Text size setting |
| `renderer` | `"gdi"` | `"gdi"` (fastest start), `"direct2d"`, or `"auto"` (the default, currently GDI) |
| `syntax_highlighting` | `true` | |
| `markdown_preview_width` | `0.5` | 0.15 to 0.85 |
| `formatters` | `{}` | language id to command |
| `shortcuts` | `{}` | command id to key; written by the F1 shortcuts editor, see [SHORTCUTS.md](SHORTCUTS.md) |

## Accessibility

- **Screen readers.** Lightpad describes its window to Narrator, NVDA and other tools through
  Microsoft UI Automation: the tabs, the find bar and its options, the editor text (read by
  character, word and line, with the caret, selection, font and syntax colours), the Markdown preview
  and its links, the compare view (both sides and a list of the differences), the keyboard
  shortcuts editor and the status bar. Status messages such as "Replaced 3 occurrence(s)." are
  announced.
- **Keyboard.** Everything can be done from the keyboard; see [SHORTCUTS.md](SHORTCUTS.md). In
  addition:
  - **F6** (or **Shift+F6**) moves between the editor, the open find or go-to bar, the
    Markdown preview, the tab strip and the status bar. In the tab strip and the status bar,
    the arrow keys move between items, **Enter** or **Space** activates one, **Delete** closes
    the focused tab and **Esc** returns to the editor.
  - In the compare view, **Tab** moves between the two sides and the toolbar buttons.
  - In the find bar, **Tab** and **Shift+Tab** go through the fields and every button;
    **Space** or **Enter** presses the button with the focus ring.
  - In the preview, the arrow keys, **Page Up**/**Page Down** and **Ctrl+Home**/**Ctrl+End**
    scroll, **Tab** moves between links, **Enter** opens one and **Esc** returns to the editor.
  - **Shift+F10** or the **Menu** key opens the editor's context menu at the caret.
- **Contrast themes.** When a Windows contrast theme is on (Settings > Accessibility > Contrast
  themes), Lightpad uses its colours instead of its own theme and drops syntax colours.
- **Text size.** Lightpad follows Settings > Accessibility > Text size, including the editor and
  preview text (set `follow_text_size` to `false` to keep the editor at `font_size`). The editor
  and preview also have their own zoom (Ctrl+=, Ctrl+-, Ctrl+0).
- **Selections** are outlined (in grey while the editor does not have focus), so they stay
  visible against the page.
- **Text cursor.** Lightpad follows the text cursor thickness and blinking settings
  (Settings > Accessibility > Text cursor); Magnifier can follow the caret, also in the find
  fields.

## Where data is kept

- Settings, session and recovery data: `%APPDATA%\Lightpad`.
- Portable mode: put an empty file named `portable` (or a `data` folder) next to
  `lightpad.exe`, and everything is kept in that `data` folder instead.
- `LIGHTPAD_DATA_DIR` overrides both (each data folder gets its own window).

## Explorer menu

The MSI and `install.ps1` (unless `-NoExplorerMenu`) add "Edit with Lightpad" for all files under your
user account (no administrator rights). On Windows 11 it appears under "Show more options"; the
MSIX package adds it to the compact menu. Tools > Explorer Menu turns it on or off.

## Uninstall

Use Settings > Apps > Installed apps. The portable version: run `uninstall.ps1` from its folder.
Uninstalling removes the Start menu and desktop shortcuts too (the MSI lets you leave out the
desktop shortcut under "Desktop shortcut" when installing).
Your data folder is kept; delete `%APPDATA%\Lightpad` to remove it too.
