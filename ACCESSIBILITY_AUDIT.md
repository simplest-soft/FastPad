# Lightpad accessibility audit

Date: 13 December 2026. Version audited: 1.0.0 (not yet released).

This document records an accessibility review of Lightpad, the changes made as a result, how
they were verified, and what remains. It is an engineering audit, **not a certification**: no
claim of conformance with WCAG 2.2, Section 508, EN 301 549 or Microsoft's accessibility
requirements is made. Several checks that matter for such a claim (listed in sections 8 and 10)
have **not** been performed yet.

## 1. Executive summary

Lightpad draws its own interface (tabs, editor, find bar, status bar, Markdown preview,
shortcuts editor, compare view) with DirectWrite, inside one Win32 window. Before this audit
the application exposed **nothing** of that interface to assistive technology: there was no
UI Automation (UIA) or MSAA support, so a screen reader saw an empty window. It also ignored
Windows contrast themes, the Text size setting and the text cursor settings, had no keyboard
way to open the context menu, and several colour pairs were below WCAG contrast minimums.

Implemented in this pass:

- A UI Automation provider for the whole window: tabs, the editor (text pattern, read by
  character, word, line and document, with caret and selections), the find and go-to bar
  (fields, toggles, buttons), the Markdown preview text, the keyboard shortcuts editor and the
  status bar, with focus, selection, text, property and structure events and announced status
  messages.
- Windows contrast themes: the palette is built from the system colours, and follows changes.
- Text size (Settings > Accessibility > Text size) for the application's own chrome.
- Text cursor thickness and blinking settings, and a hidden system caret for Magnifier.
- Contrast fixes in the light and dark themes; selected text drawn in one high-contrast colour;
  find matches outlined; toggled buttons marked by shape as well as colour.
- F6 between the editor and the find bar; Shift+F10 and the Menu key for the context menu.

Second pass (same day), closing most of the limitations found in the first pass:

- The compare view exposes both sides as read-only documents (the current difference is their
  selection), its toolbar as buttons and toggles, and the differences as a list ("Difference 2
  of 5. Changed: left lines 3 to 4, right line 3") that can be selected to go to one.
- Text attributes: font name, size, text and background colour, read-only, and the
  `FindAttribute` search.
- Text rectangles and hit testing come from the DirectWrite layouts on the UI thread (wide
  characters, tabs, wrapped lines), for the editor, the preview, the compare view and the fields.
- The Markdown preview takes keyboard focus (F6), scrolls with the keyboard, walks its links
  with Tab and opens them with Enter; links are Hyperlink elements with Invoke and their address.
- Selections are outlined while the editor has focus; tab close targets are 24 × 24 DIP.
- The find and go-to bars have a Tab order through every field and button, with a focus ring;
  Space and Enter press the focused button.
- The hidden system caret follows the find-field caret and the focused preview link.
- Find, replace, go-to and filter fields have the Text pattern (caret, selection, positions).
- The editor and preview fonts follow the Windows text size (setting `follow_text_size`).

Third pass, closing the limitations left by the second:

- F6 also reaches the tab strip and the status bar: arrow keys, Tab, Home and End move a focus
  ring over the tabs, New tab and the preview toggle (Enter or Space activates, Delete closes a
  tab), and over the clickable status items (Enter opens their menu).
- In the compare view, Tab moves between the left side, the right side and every toolbar button
  (with focus rings); UIA focus follows; hit testing on the sides uses the text layout.
- Syntax colours are reported per run: the text colour of a range is its colour (or "mixed"),
  and `FindAttribute` finds runs of a colour forwards or backwards.
- An unfocused selection is outlined too (grey, at least 3:1).
- `ScrollIntoView` on a preview range scrolls the preview.

Verified with automated tests: 36 tests in `tests/a11y.rs` (contrast of every palette pair, text
units, the UIA tree and patterns called in-process) plus the updated find-bar test, and 24
end-to-end checks in which an out-of-process UIA client (the .NET `System.Windows.Automation`
API, which uses the same UIA core as screen readers) reads and drives the real executable.
**Manual testing with Narrator, NVDA, JAWS, Accessibility Insights, Magnifier and contrast
themes has not been done** (section 10 says how).

## 2. Framework and architecture

| Part | Technology | Accessible before? |
|---|---|---|
| Main window, editor, tabs, find bar, status bar, preview, shortcuts editor, compare view | Custom drawing with DirectWrite into a GDI DIB or Direct2D, raw Win32 messages (Rust, windows-rs 0.62) | No: no `WM_GETOBJECT` handling |
| Menu bar and popup menus | Native Win32 menus | Yes (system) |
| Message boxes, open/save dialogs, font dialog | Native Win32 / common dialogs | Yes (system) |
| Title bar, window frame | Native | Yes (system) |

Design of the fix (no new dependencies; only two more windows-rs features,
`Win32_UI_Accessibility` and `Win32_System_Variant`):

- `src/a11y/mod.rs`: after each paint the app describes its UI as a `Snapshot`: a tree of nodes
  (role, name, value, shortcut, help text, state, position) plus the text of the editor and the
  preview (a rope clone, O(1)). It is shared with UIA under a mutex.
- `src/a11y/uia.rs`: free-threaded UIA providers (`IRawElementProviderSimple`, `Fragment`,
  `FragmentRoot`, Invoke, Toggle, Value, SelectionItem, Selection, Text and Text2 patterns,
  `ITextRangeProvider`). UIA calls them on its own threads; they read the snapshot, and requests
  that change the app (press, toggle, set value, select text, focus, scroll) are queued and
  carried out on the UI thread (`WM_APP_A11Y`).
- `src/a11y/text.rs`: character, word, line and document boundaries in a rope (pure, unit-tested).
- `src/app/a11y.rs`: builds the snapshot from the app state and carries out queued requests.
  It also answers position questions (`WM_APP_A11Y_QUERY`, sent by UIA threads with a 300 ms
  timeout) from the DirectWrite layouts that were painted. The question is passed in the shared
  state under a token, never as a pointer, because other processes can send the same message.
  When the UI thread is busy, the snapshot's monospace estimate is used instead.
- `src/window.rs`: answers `WM_GETOBJECT` from a thread-local copy of the shared state, so UIA
  gets an answer even while a modal dialog holds the app state; raises queued events outside the
  app state borrow; disconnects providers on `WM_DESTROY`.

## 3. Problems identified

Severity: **Critical** blocks a group of users entirely; **High** makes a main task very hard;
**Medium** causes real difficulty; **Low** is minor.

| # | Problem | Area / criterion | Severity |
|---|---|---|---|
| P1 | No UIA/MSAA provider: screen readers announce an empty window; the editor text, tabs, find bar and status bar are invisible to them | Screen readers; WCAG 4.1.2, 1.3.1 | Critical |
| P2 | Text editing area not exposed: no caret, selection or text to read | Screen readers; WCAG 4.1.2 | Critical |
| P3 | Status messages (find results, "Replaced N occurrence(s).", save results) not announced | WCAG 4.1.3 | High |
| P4 | Windows contrast themes ignored: fixed colours and syntax colours stay | High contrast; WCAG 1.4.3/1.4.11 support | High |
| P5 | Text size setting ignored: tab bar, find bar, status bar and shortcuts editor stay at 12 px text | Text scaling; WCAG 1.4.4 support | Medium |
| P6 | Text cursor settings ignored: fixed 2 px caret, blinking even when Windows turns blinking off | Text cursor; WCAG 2.3.3 (AAA, motion), Microsoft guidance | Medium |
| P7 | No system caret: Magnifier and older tools cannot follow typing | Magnifier | Medium |
| P8 | Context menu only by mouse: no Shift+F10 / Menu key | Keyboard; WCAG 2.1.1 | Medium |
| P9 | No F6 to move between the editor and the find bar | Keyboard conventions | Low |
| P10 | Selected text keeps its syntax colour on the selection background: many pairs below 4.5:1 (light: Type 3.02, Number 3.03, Escape 2.99; dark: Keyword 2.88, Comment 2.55, Escape 2.40) | WCAG 1.4.3 | High |
| P11 | Text below 4.5:1: light gutter numbers 2.81, muted text on chrome 4.47, Type/Number/Escape on the current line 4.23/4.25/4.18; dark gutter 3.63, muted on fields 3.92, text on current find match 3.14, text on changed characters (compare) 4.21, Comment/Escape on the current line 4.16/3.92 | WCAG 1.4.3 | Medium |
| P12 | Control boundaries below 3:1: light field border 1.98 (1.74 on the bar), scroll thumb 1.67, quote bar 1.54; dark field border 1.60/2.22, scroll thumb 1.88, quote bar 2.24 | WCAG 1.4.11 | Medium |
| P13 | Find matches shown only by a fill colour (1.26:1 light, 1.57:1 dark against the text background) | WCAG 1.4.1, 1.4.11 | Medium |
| P14 | Toggled find options (match case, whole word...) shown only by colour; focused field only by a 1 px border colour change | WCAG 1.4.1, 2.4.7 | Low |

Remaining from the first pass and fixed in the second:

| # | Problem | Area / criterion | Severity |
|---|---|---|---|
| P17 | Compare view exposed only as a group: neither text nor the differences were readable | WCAG 1.3.1, 4.1.2 | High |
| P18 | Text attributes reported as not supported | Screen readers (formatting) | Low |
| P19 | Text rectangles from a monospace grid: wrong for wide characters and wrapped lines | Magnifier, screen reader highlight | Medium |
| P20 | Markdown preview links mouse-only; preview never focusable; its text had no positions | WCAG 2.1.1, 4.1.2 | High |
| P21 | Selection background 1.52:1 (light) and 1.96:1 (dark) against the page | WCAG 1.4.11 | Medium |
| P22 | Tab close buttons 18 × 18 DIP | WCAG 2.5.8 | Low |
| P23 | Find-bar buttons not reachable with Tab; no focus indicator on buttons | WCAG 2.1.1, 2.4.3, 2.4.7 | Medium |
| P24 | System caret did not follow the caret in the find fields | Magnifier | Medium |
| P25 | Fields exposed Value only: caret and selection in a field not reported | Screen readers | Medium |
| P26 | The editor font ignored the Windows text size | WCAG 1.4.4 support | Low |

Remaining from the second pass and fixed in the third:

| # | Problem | Area / criterion | Severity |
|---|---|---|---|
| P27 | Tabs, New tab, the preview toggle and status items not reachable by Tab or F6 | WCAG 2.1.1, 2.4.3 | Medium |
| P28 | Compare view: toolbar not in a Tab order, right side never had keyboard focus, hit testing estimated | WCAG 2.4.3, 4.1.2 | Medium |
| P29 | Text colour reported as one value for syntax-coloured text | Screen readers (formatting) | Low |
| P30 | An unfocused selection had no outline | WCAG 1.4.11 | Low |
| P31 | `ScrollIntoView` on preview text did nothing | Screen readers, Magnifier | Low |

Found during verification (fixed): **P15**: a UIA client that focuses a control before pressing
it (what the UIA client library does for `Toggle`) toggled it twice; **P16**: raising UIA events
while the app state was borrowed could dispatch other window messages re-entrantly, which made
the broken-settings warning disappear on a machine where a UIA client is listening.

## 4. Fixes implemented

| # | Fix |
|---|---|
| P1, P2 | UIA provider tree (section 2). Window root (name and type from the window itself) → "Open documents" (Tab) with one TabItem per document (name = title, ItemStatus "Modified" when unsaved, help = path, SelectionItem; child "Close <title>" button) → "New tab" button → "Markdown preview" toggle → "Find and replace" / "Go to line" group (Edit fields "Find", "Replace with", "Go to line" with Value; toggles "Match case" Alt+C, "Whole word" Alt+W, "Regular expression" Alt+R, "Search all tabs" Alt+A, "Show/Hide replace"; buttons "Previous match", "Next match", "Replace", "Replace all", "Close"; the match counter as text) → "Text editor" (Document; Text and Text2 patterns: document range, selections including multiple carets, caret range, visible range, range from point, move/expand by character, word, line, paragraph, document, find text, bounding rectangles, select, scroll into view) → "Markdown preview" (read-only Document with the rendered text in reading order) → "Keyboard shortcuts" group (filter Edit, "Commands" list of ListItems "Save, Ctrl+S" with SelectionItem, Change/Remove/Reset buttons, Close) → "Compare view" group → "Status" bar (items as Text; clickable ones as Buttons with help "Change encoding", "Go to line"...). Keyboard focus is reported for the editor, the bar fields and the shortcuts filter. Events: focus changed, text changed, text selection changed, selection item selected, toggle state / value / name changed, structure changed. |
| P3 | Status messages are raised as UIA notifications (`NotificationProcessing_MostRecent`). |
| P4 | `Palette::high_contrast` built from `GetSysColor` (Window, WindowText, Highlight, HighlightText, ButtonFace, ButtonText, GrayText, HotLight): no syntax colours, links in the hyperlink colour, selections in the highlight colours. Detected with `SPI_GETHIGHCONTRAST`; re-read on `WM_SETTINGCHANGE`, `WM_SYSCOLORCHANGE` and `WM_THEMECHANGED`. |
| P5 | `TextScaleFactor` (100–225 %) scales the UI font and the heights of the tab bar, find bar, status bar and the shortcuts editor rows; find-bar controls are laid out from the scaled sizes. Re-read on `WM_SETTINGCHANGE`. |
| P6 | Caret width from `SPI_GETCARETWIDTH` (editor and fields); blinking interval from `GetCaretBlinkTime`, and no blinking when Windows turns it off. Blinking still stops after 10 s of inactivity, as before. |
| P7 | A hidden Win32 caret (`CreateCaret` / `SetCaretPos`) follows the editor's primary caret while the window has focus. |
| P8 | Shift+F10 and the Menu key open the editor's context menu at the caret. |
| P9 | F6 / Shift+F6 move between the editor and the open find or go-to bar. |
| P10 | Selected text is drawn in a single selection foreground (`selection_fg`, through a new `Tok::Selected` span): light 13.8:1 on the selection, dark 8.5:1. |
| P11 | Colours adjusted, keeping each theme's look: light gutter 4.74, muted on chrome 5.04, Type/Number/Escape on the current line 4.84/4.90/5.26; dark gutter 4.96, muted on fields 4.80, text on current match 4.67, text on changed characters 5.10, Comment/Escape on the current line 4.95/4.92. |
| P12 | Light field border 3.45 (3.03 on the bar), scroll thumb 3.03, quote bar 3.03; dark field border 3.20 (4.44 on the bar), scroll thumb 3.27, quote bar 3.27. |
| P13 | Find matches get a 1 px outline (light 4.69:1, dark 7.44:1 against the text background). |
| P14 | Toggled buttons show a bar under the label; the focused field has a 2 px accent border. |
| P15 | Focusing a button through UIA no longer presses it; regression test added. |
| P16 | UIA events are queued and raised from their own window message, outside the app state borrow; the settings warning is retried if the app is busy. |
| P17 | "Compare view" group → toggles "Ignore whitespace", "Ignore case"; buttons "Previous difference" (Shift+F8), "Next difference" (F8), "Refresh", "Close comparison" (Esc); a text with the summary ("3 difference(s)", "The documents are identical."); "Left side: <title>" and "Right side: <title>" read-only Documents with the compared text, the current difference as their selection, exact rectangles of the rows on screen, and ScrollIntoView; "Differences" list of up to 5000 ListItems ("Difference i of n. Added/Deleted/Changed: left lines a to b, right line c"), the current one selected, Select/Invoke to go to it. The status announcement on F8 now includes the description. Keyboard focus is reported on the left side. |
| P18 | `GetAttributeValue`: FontName, FontSize (points, including zoom), ForegroundColor, BackgroundColor, IsReadOnly, IsItalic/IsHidden/IsSubscript/IsSuperscript (false); others return the "not supported" value. `FindAttribute` returns the whole range when the value matches (strings case-insensitively), otherwise nothing. |
| P19 | Rectangles and `RangeFromPoint` are answered on the UI thread from the painted DirectWrite layouts (editor, preview, compare sides; very long lines use the grid they are drawn on). Fields record the exact x of every character boundary when painted. |
| P20 | The preview is focusable: F6 / Shift+F6 cycle editor, find bar and preview; in the preview Up/Down, Page Up/Down, Ctrl+Home/End scroll, Tab/Shift+Tab move between links (scrolled into view, outlined), Enter opens the focused link, Esc returns to the editor; a 2 DIP accent border shows the focused pane. Links are Hyperlink children of the preview (name = link text, value = address, Invoke opens it, SetFocus focuses it). |
| P21 | A 1 device-pixel outline in `selection_border` around the selection while the editor has focus (light 6.14:1, dark 5.65:1 against the page; at least 3:1 on the current line too, tested). Rows whose neighbours' selection changes are redrawn so the outline stays continuous. |
| P22 | The close target is 24 × 24 DIP around the 18 × 18 drawn button (look unchanged). |
| P23 | Tab / Shift+Tab move through Find, Replace with, then Match case, Whole word, Regular expression, All tabs, Previous, Next, Replace, Replace all, Show/Hide replace, Close (go-to bar: field, Close); Space or Enter press the focused button; a 2 DIP accent ring marks it; UIA `SetFocus` focuses a button without pressing it. Editing keys never reach the editor from a focused button. Previously Tab only switched between the two fields. |
| P24 | The system caret is placed at the caret of the focused field (find, replace, go to line, shortcut filter), or at the focused preview link. |
| P25 | Edit fields also support the Text pattern (document range, caret and selections, positions). |
| P26 | The editor and preview font sizes are multiplied by the Windows text size (new setting `follow_text_size`, default `true`; `false` restores the previous behaviour). |
| P27 | F6 / Shift+F6 cycle editor (or comparison) → find or go-to bar → preview → tab strip (the active tab) → status bar (first clickable item). In the tab strip, Left/Right/Up/Down, Tab/Shift+Tab, Home/End move over the tabs, New tab and the preview toggle; Enter or Space activates; Delete closes the focused tab; Esc returns to the editor. In the status bar, the same keys move over Position, Indentation, Encoding, Line endings, Language and Wrap; Enter or Space opens the item's menu or toggles. A 2 DIP accent ring marks the item; the system caret is placed on it; UIA focus is reported, and UIA `SetFocus` moves there (on a tab it also selects it). Typing and editing keys do nothing there; commands still work. |
| P28 | Tab / Shift+Tab: left side → right side → Ignore whitespace → Ignore case → Previous → Next → Refresh → Close; Space or Enter press a button; Esc goes back to the left side, a second Esc closes the comparison. The focused side or button has a focus ring; UIA focus is reported on it and `SetFocus` moves there. `RangeFromPoint` on a side is answered from the text layout. |
| P29 | `GetAttributeValue(ForegroundColor)` asks the UI thread for the syntax colour runs of the range (up to 2000 lines are coloured per request): one colour → that colour, several → the "mixed" value. `FindAttribute(ForegroundColor)` returns the first (or, backwards, the last) run of that colour. |
| P30 | The unfocused selection has a grey outline (`selection_border_inactive`: light 4.54:1, dark 4.83:1 against the page; tested at least 3:1 on the current line too). |
| P31 | `ScrollIntoView` on a preview range scrolls the preview so the block holding it is on screen. |

## 5. Files modified

New: `src/a11y/mod.rs`, `src/a11y/text.rs`, `src/a11y/uia.rs`, `src/app/a11y.rs`,
`tests/a11y.rs`, `ACCESSIBILITY_AUDIT.md`.

Second pass: `src/a11y/*` (queries, attributes, Hyperlink role, field text), `src/app/a11y.rs`,
`src/app/compare.rs` (difference descriptions, `compare_goto`, painted geometry),
`src/app/preview.rs` (focus, keys, links), `src/app/find.rs` (Tab order), `src/app/input.rs`,
`src/app/paint.rs` (selection outline, focus rings, field positions, close targets),
`src/app/mod.rs` (`Focus::Preview`, `Focus::FindButton`), `src/ui/theme.rs`
(`selection_border`), `src/config.rs` (`follow_text_size`), `src/window.rs`,
`tests/a11y.rs`, `tests/ui_find.rs`, `scripts/e2e.ps1`, and the documentation.

Third pass: new `src/app/chrome.rs` (tab strip, status bar and compare focus); `src/app/a11y.rs`
(focus mapping, colour runs, compare hit testing, preview scrolling), `src/a11y/mod.rs` and
`src/a11y/uia.rs` (colour runs), `src/app/mod.rs` (`Focus::TabStrip`, `Focus::Status`,
`Focus::CompareRight`, `Focus::CompareButton`), `src/app/input.rs`, `src/app/paint.rs`,
`src/app/preview.rs`, `src/ui/theme.rs` (`selection_border_inactive`), `tests/a11y.rs`,
`scripts/e2e.ps1`.

Changed: `Cargo.toml` (two windows-rs features), `src/lib.rs`, `src/window.rs`,
`src/platform.rs` (accessibility settings, system colours), `src/ui/theme.rs` (contrast,
`selection_fg`, `find_border`, contrast-theme palette), `src/ui/gfx.rs` (WCAG luminance and
contrast ratio), `src/syntax/mod.rs` (`Tok::Selected`), `src/app/mod.rs`, `src/app/paint.rs`,
`src/app/input.rs`, `src/app/keys.rs`, `src/app/logic.rs` (`overlay_selected`),
`src/app/preview.rs` (plain text of the preview), `scripts/e2e.ps1` (UIA step),
`README.md`, `docs/USER_GUIDE.md`, `docs/DEVELOPMENT.md`.

## 6. Accessibility improvements by area

- **Screen readers:** from nothing to a named, typed tree with the patterns screen readers use
  for editors, tabs, toggles, buttons, fields and lists; editor text navigation by unit; status
  announcements.
- **Keyboard:** F6 region cycling (editor, find bar, preview, tab strip, status bar), Tab order
  with focus rings in the find and go-to bars and the compare view, arrow keys in the tab strip
  and status bar, preview links by keyboard, keyboard context menu; existing coverage
  (every command has a shortcut or menu entry; Alt+C/W/R/A, Enter, Shift+Enter, Esc in the find
  bar; F1 shortcuts editor fully keyboard-driven; F8/Shift+F8 in the compare view) unchanged.
- **Vision:** contrast minimums met for the pairs listed in `tests/a11y.rs`; contrast themes;
  text size; caret thickness; information not conveyed by colour alone for matches and toggles.
- **Magnifier:** system caret (editor, fields, preview links), UIA caret range and text
  rectangles from the real text layouts.
- **Motion:** caret blinking follows the Windows setting; there are no other animations.

## 7. Testing methodology

1. Code inspection of every drawn component and every input path (`src/app/input.rs`,
   `src/app/find.rs`, `src/app/keys.rs`, `src/window.rs`).
2. Contrast computed with the WCAG 2.2 relative luminance formula for every foreground /
   background pair the painter uses (`contrast_ratio` in `src/ui/gfx.rs`), enforced by tests.
3. In-process tests (`tests/a11y.rs`, `testkit` feature) that call the UIA provider interfaces
   directly: tree navigation, properties, patterns, actions and their effect on the app, text
   ranges, settings changes.
4. Out-of-process end-to-end test (`scripts/e2e.ps1`, step 8): the release executable is
   started and inspected with `System.Windows.Automation` (UIAutomationClient), i.e. through the
   Windows UIA core with cross-process marshalling, as Narrator and other clients do.
5. Regression: all existing test suites, clippy with `-D warnings`, formatting, and the full
   end-to-end script.

## 8. Test results

Automated, executed on Windows 11 (build 26300), 13 December 2026, after the third pass:

| Command | Result |
|---|---|
| `cargo fmt --check` | passed |
| `cargo clippy --release --all-targets -- -D warnings` | passed |
| `cargo clippy --release --all-targets --features lightpad/testkit -- -D warnings` | passed |
| `cargo test --release` | 182 passed, 0 failed (includes 10 accessibility tests) |
| `cargo test --release --features testkit -- --test-threads=1` | 333 passed, 0 failed (includes 36 in `tests/a11y.rs`) |
| `cargo test --release -p lightpad_shell` | 5 passed, 0 failed |
| `cargo run --release --example shortcuts_doc -- --check` | up to date |
| `scripts\e2e.ps1` | 54 passed, 0 failed (two consecutive runs), including 24 UI Automation checks |
| `scripts\coverage.ps1` | gates passed: 97.10 % of lines overall (gate 97 %); core modules 100 %, including `src\app\logic.rs`, `src\config.rs` and `src\syntax\`. Accessibility files: `a11y\mod.rs` 96.2 %, `a11y\text.rs` 96.8 %, `a11y\uia.rs` 95.3 %, `app\a11y.rs` 96.0 %, `app\chrome.rs` 95.1 % |

The second-pass tests cover: the compare view tree, its text, selection, toolbar actions,
difference list and scrolling; text attributes and `FindAttribute`; rectangles of a wide (CJK)
character, a tab and wrapped long lines through the UIA interfaces, hit testing inside a wide
character, the busy-thread fallback and the query token check; the Text pattern of the find and
filter fields with exact positions; the system caret on the field caret; Tab order, Space/Enter,
the focus ring pixels and `SetFocus` on bar buttons; preview focus, keyboard scrolling, link
Tab order, Enter and UIA Invoke (recorded, no browser is opened), F6 cycling, typing ignored in
the preview; the selection outline pixels with and without focus; 24 × 24 close targets; the
editor font with and without `follow_text_size`.

The third-pass tests cover: F6 through every region; the tab strip (arrows, Tab, Home/End,
Enter/Space, Delete, New tab, preview toggle, focus ring pixels, system caret, typing ignored,
UIA focus both ways, focus kept valid when tabs close); the status bar (arrows, wrap-around,
Enter toggling word wrap, UIA focus); the compare view Tab order, focus ring, Space on a toggle,
Esc, UIA focus on the right side and a button, and hit testing on a side; syntax colour runs
(single colour, mixed, `FindAttribute` both ways, no match, wrong type, busy fallback,
highlighting off); preview scrolling from `ScrollIntoView`; the unfocused selection outline.

What the UI Automation end-to-end step verified on the real executable: the editor is found
by name, has control type Document and keyboard focus; its full text is read through the text
pattern; a text range moves by line; the selection and screen rectangles are returned; the tab
list (control type Tab) and the selected tab item are found; the status bar is found; the Find
field takes a value; the Match case toggle changes state (accelerator Alt+C); invoking
"Next match" selects the match, visible through the text pattern's selection; the app then
exits cleanly. Added in the second pass: the editor's font name attribute is read; the Find field
has the text pattern; in a Markdown tab with the preview open, a link is found as a Hyperlink
with its address (it is not invoked, to keep the browser closed). Added in the third pass: the
New tab button is keyboard focusable and takes the keyboard focus through UIA.

**Not performed** (no claim is made about them):

- Narrator, NVDA or JAWS listening tests (what is spoken, verbosity, scan mode, braille).
- Accessibility Insights for Windows (FastPass / automated checks and the assessment).
- Inspect.exe review of the tree.
- Windows contrast themes switched on for real (the palette mapping is unit-tested only).
- Text size set to 150–225 % for real (the scaling is tested by setting the value in-process).
- Magnifier following the caret, and caret thickness set in Settings.
- Speech recognition / Voice Access, and touch.
- Several monitors with different DPI while a screen reader runs.

## 9. Remaining limitations

| Limitation | Impact | Recommended next step |
|---|---|---|
| The tests above are automated only: no screen reader, Accessibility Insights, Magnifier, real contrast theme or real text-size run has been done (section 10) | Behaviour with real assistive technology is unconfirmed | Run section 10 and record the results here |
| Text attributes report colours, not the syntax kind (keyword, comment...); there is no spell checker, so no misspelling attribute | Screen reader users hear colours, not what they mean | Expose the token kind as a custom text attribute if a screen reader asks for one |
| The compare sides and the preview are read-only and cannot be selected or caret-browsed (their text pattern reports no selection support) | Reading is by the screen reader's own review cursor | None planned; this matches read-only documents elsewhere in Windows |
| Exact positions and colour runs need the UI thread to answer within 300 ms; while it is busy (a modal dialog open, a long operation) the monospace estimate and the default colour are used | Rectangles and colours can be approximate during long operations | None planned |
| Size limits: 5000 differences and 2000 preview links are listed; colour runs cover 2000 lines per request; field positions cover 2000 characters | Very large comparisons or documents are partly listed | None planned |
| `follow_text_size` is on by default: with Windows text size above 100 % the editor text is larger than before this change | Users who chose `font_size` at 100 % see larger text; `"follow_text_size": false` restores it | None |
| Tab and pane separators are 1.28–1.39:1 | Decorative; the tab under the pointer and the active tab have their own colour | None required by WCAG 1.4.11 (not needed to identify the controls) |
| Notifications and events are only raised while a UIA client listens, and the tree is rebuilt on paint | Nothing for users; a client connecting mid-session gets the current tree | None |

## 10. Manual testing instructions

Use a build of the current tree (`cargo build --release`, then `target\release\lightpad.exe`)
with a temporary data folder (`set LIGHTPAD_DATA_DIR=%TEMP%\lp-a11y`).

**Narrator** (Ctrl+Win+Enter):
1. Start Lightpad: Narrator should say the window title, then "Text editor, document".
2. Type a line; read it with Caps Lock+arrow keys (character, word with Ctrl, line).
3. Select a word with Shift+Ctrl+Right: the selection is spoken.
4. Ctrl+F, type a word: "Find, edit" then the text. Press Alt+C: "Match case" state is spoken
   (or check with Caps Lock+F1 on the control). Press Enter: the match is selected and spoken.
5. Ctrl+H, type a replacement, Ctrl+Enter: "Replaced N occurrence(s)." is announced.
6. F6 moves between the editor and the find bar; Esc closes it. In the bar, Tab goes through
   the fields and then every button ("Match case, toggle button, off"...); Space presses one.
7. Ctrl+Tab between two tabs: the tab names are spoken; an unsaved tab says "Modified".
8. F1: "Filter shortcuts, edit"; Down arrow: the selected command and its shortcut are spoken.
9. Shift+F10 in the editor: the context menu opens at the caret and is read.
10. Scan mode (Caps Lock+Space) over the window: tabs, buttons and the status bar are listed.
11. Open a `.md` file, Ctrl+Shift+M, F6: "Markdown preview, document". Tab: the first link is
    spoken as a link with its text; Enter opens it; Esc returns to the editor.
12. Open two tabs that differ, Ctrl+D, choose the other tab: the left side is read as a
    document; F8 announces "Difference 1 of n. Changed: ..."; Tab moves to the right side and
    then each toolbar button; the "Differences" list can be browsed with object navigation.
13. F6 from the editor until the tab strip: "<title>, tab item, selected"; Right arrow moves to
    the next tab; Enter switches to it. F6 again: the status bar's first item ("Ln 1, Col 1,
    button"); Enter opens Go to line.
14. In a code file, ask the screen reader for formatting (NVDA: NVDA+F): keywords and comments
    report their own colour.

**NVDA / JAWS:** repeat steps 1–9; check that the editor is treated as an editable document and
that typing echoes.

**Accessibility Insights for Windows:** run FastPass on the main window, with the find bar open
and with the F1 shortcuts editor open; record and triage every failure.

**Contrast themes:** Settings > Accessibility > Contrast themes, apply each theme while
Lightpad is open: all colours must switch at once, text must be in the theme's text colour, the
selection in the highlight colours, links in the hyperlink colour. Switch back to None.

**Text size:** Settings > Accessibility > Text size at 150 % and 225 %: the tab bar, find bar
(including the replace row), status bar and F1 editor must grow without clipping text, and the
editor and preview text grow by the same factor.

**Text cursor:** set thickness to the maximum and turn off blinking (Settings > Accessibility >
Text cursor): the editor caret is thick and steady.

**Magnifier** (Win+Plus), following the text cursor: type and move with the arrow keys; the view
must follow the caret, also while typing in the find field and when Tab moves between preview
links. With Narrator's highlight on, check that rectangles fit wide characters (for example
漢字) and wrapped lines. Repeat at 200 % display scaling and on a second monitor with a different
scale.

## WCAG 2.2 AA and Microsoft accessibility checklist

Status: **Addressed** = implemented and covered by automated tests; **Partial** = implemented
with known gaps (section 9); **Not verified** = needs the manual tests in section 10; **N/A** =
does not apply to this application.

| Criterion | Status | Notes |
|---|---|---|
| 1.1.1 Non-text content | Addressed | Icon buttons (close ×, new tab +, preview toggle, ↑/↓) have UIA names |
| 1.3.1 Info and relationships | Addressed (automated) | Tree with roles and grouping; compare sides and differences, preview links as hyperlinks; Not verified with screen readers |
| 1.3.2 Meaningful sequence | Addressed | Tree order follows reading order; status items sorted left to right |
| 1.4.1 Use of colour | Addressed | Matches outlined, toggles marked, unsaved tab dot plus "Modified" status |
| 1.4.3 Contrast (minimum) | Addressed | All painted text pairs ≥ 4.5:1 in light and dark (tested) |
| 1.4.4 Resize text | Partial | Editor/preview zoom; chrome, editor and preview follow Text size; not verified at 200 % manually |
| 1.4.10 Reflow | N/A | Desktop editor; long lines wrap with word wrap on |
| 1.4.11 Non-text contrast | Addressed | Field borders, scroll thumbs, outlines, focus rings, caret ≥ 3:1; selections outlined, focused (≥ 4.7:1) and unfocused (≥ 3:1) |
| 1.4.12 Text spacing | N/A | No user style sheets in a native app |
| 1.4.13 Content on hover or focus | N/A | No tooltips or hover popups |
| 2.1.1 Keyboard | Addressed | All commands by keyboard; context menu by Shift+F10 / Menu key; preview links by Tab and Enter |
| 2.1.2 No keyboard trap | Addressed | Esc closes the find bar, F1 editor and compare view, and leaves the preview; F6 cycles regions |
| 2.1.4 Character key shortcuts | Addressed | Single-key shortcuts only with modifiers or function keys; all remappable (F1) |
| 2.2.2 Pause, stop, hide | Addressed | Only the caret blinks; follows Windows and stops after 10 s |
| 2.3.1 Three flashes | Addressed | No flashing content |
| 2.4.3 Focus order | Addressed | F6: editor → find bar → preview → tab strip → status bar; Tab through the find bar, the preview links and the compare view; arrows in the tab strip and status bar |
| 2.4.7 Focus visible | Addressed | Caret in the editor; 2 px border on the focused field; 2 px ring on the focused bar button, preview pane, preview link, tab, status item, compare side and compare button |
| 2.4.11 Focus not obscured | Addressed | The view scrolls to the caret; bars do not cover the editor |
| 2.5.3 Label in name | Addressed | Names contain the visible text labels ("All tabs" → "Search all tabs"); symbol buttons (Aa, W, .*, ↑, ↓, ×) are named by function |
| 2.5.7 Dragging movements | Partial | Text selection has click and Shift+click alternatives; the editor/preview divider can only be dragged (it has a default position) |
| 2.5.8 Target size (minimum) | Addressed | Tab close target 24 × 24 DIP; other targets larger |
| 3.2.1 / 3.2.2 On focus / on input | Addressed | No context changes on focus; find is incremental within the document |
| 3.3.1 Error identification | Addressed | Invalid regex shown as text in the find bar (exposed through UIA); settings errors in a message box |
| 4.1.2 Name, role, value | Addressed (automated) | UIA roles, names, values and states; Not verified with screen readers |
| 4.1.3 Status messages | Addressed (automated) | UIA notifications; Not verified with screen readers |
| Microsoft: UIA provider for custom UI | Addressed | Fragment root with Text (with attributes and layout positions), Value, Toggle, Invoke, Selection patterns; Hyperlink elements |
| Microsoft: High contrast / contrast themes | Addressed (unit-tested) | System colours; Not verified with real themes |
| Microsoft: Respect system text size, caret width, blink | Addressed (unit-tested) | Not verified with real settings |
| Microsoft: DPI awareness | Addressed | Per-monitor v2 (unchanged); UIA rectangles in physical pixels |
| Microsoft: Accessibility Insights FastPass | Not verified | Section 10 |

## Microsoft Store readiness

Microsoft Store certification does not include a mandatory accessibility test, but Partner
Center asks whether the product "has been tested to meet accessibility guidelines". On the
evidence in this document **that box should not be ticked yet**: the implementation is in place
and verified by automated tests through UI Automation, but the manual checks in section 10
(Narrator, Accessibility Insights FastPass, contrast themes, Magnifier) have not been run. Run
them, fix what they find, and record the results here first.
