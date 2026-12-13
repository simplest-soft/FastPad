# Changelog

All notable changes to Lightpad are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-04

First release.

### Added

- Native Win32 editor with DirectWrite text, drawn into a GDI bitmap (default) or with
  Direct2D (`"renderer": "direct2d"`). One static executable, no runtime dependencies.
- Closing a tab with unsaved changes asks whether to save it; unsaved tabs show a round dot.
- Tabs with exact session restore (unsaved text, carets, selections, scroll), reopen closed
  tabs, crash recovery through a checksummed journal, single instance per data folder.
- Multiple carets, Alt+drag column selection, line operations, case changes, auto-indent,
  undo/redo with grouping.
- Find and replace with regular expressions, background search in large files, find in all
  tabs, go to line.
- Compare two documents with line and character differences.
- Syntax highlighting for 23 languages.
- Formatting for JSON, XML/HTML, YAML and brace languages, minify, and external formatters.
  Indentation (tabs or spaces, size 2 to 8, or detected from the content) is chosen per tab
  from the status bar or Edit > Indentation.
- Conversion between JSON, YAML, XML, CSV, TSV and TOML, with notes on anything that could not
  be represented.
- Markdown preview.
- Encodings: UTF-8 (with or without BOM), UTF-16 LE/BE, Windows-1252; CRLF, LF and CR.
- `settings.json` with comments, applied on save, with shortcut overrides.
- Keyboard shortcuts editor (F1): every command with its id and shortcut, filtering, and
  changing, removing or resetting shortcuts, saved to `settings.json`.
- "Edit with Lightpad" in File Explorer (per user, no admin), and in the compact Windows 11
  menu with the MSIX package.
- Portable zip, MSI (per user or per machine) and MSIX packages. Installing adds Start menu and
  desktop shortcuts; uninstalling removes them.
