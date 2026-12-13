# Lightpad

An ultra-fast native text editor for Windows: one 3.5 MB executable, written in Rust on raw
Win32 and DirectWrite. No Electron, no WebView, no GUI framework, no background service, no
telemetry.

- **Starts in about 50 ms** and restores 20 tabs in about the same time; uses about 7 MB of memory.
- **Never loses work.** Every tab, including unsaved text and closed tabs, comes back exactly as
  you left it: after closing, after a restart and after a crash (journal + snapshots on disk).
- **Large files.** A 100 MB file opens in about 50 ms; searching it runs in the background.
- Tabs, multiple carets, column selection, find/replace with regular expressions (also across
  all tabs), go to line, compare two documents (Ctrl+D), syntax highlighting for 23 languages,
  JSON/XML/YAML formatting, conversion between JSON, YAML, XML, CSV, TSV and TOML, a Markdown
  preview, light and dark themes, emoji, IME input, every encoding Notepad offers.

## Performance

Measured on an i7-12700F, Windows 11, release build (see [benchmarks/](benchmarks)):

| | Target | Measured |
|---|---|---|
| Startup to visible window (warm) | < 150 ms | 52 ms |
| Startup restoring 20 tabs | ~60 ms | 47 ms |
| Private memory after startup | < 8 MB | 6.7 MB |
| Keystroke to painted frame (p50 / p95) | < 3 ms | 0.7 / 1.0 ms |
| Idle CPU with a blinking caret (3 s) | 0 ms | 0 ms by scheduler ticks; ~1 ms of cycles |
| Open / save a 100 MB file | ~80 / ~110 ms | 50 / 82 ms |
| Regex find-all in 100 MB (background) | ~150 ms | 110 ms |
| Diff 200k x 200k lines | ~40 ms | 50 ms |
| Recovery checkpoint (journal) | ~1 ms | 0.03 ms (0.15 ms on the UI thread) |

Reproduce: `scripts\bench-startup.ps1`, `lightpad --bench-interaction out.json`,
`cargo bench --bench core`.

## Build

Rust (GNU toolchain, pinned in `rust-toolchain.toml`); no Visual Studio needed. See
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-toolchain.ps1
cargo build --release
cargo test --release
cargo test --release --features testkit -- --test-threads=1
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\package.ps1
```

## Accessibility

Screen reader support through UI Automation, Windows contrast themes, text size and text cursor
settings, and full keyboard use. See the [user guide](docs/USER_GUIDE.md#accessibility) and the
[accessibility audit](ACCESSIBILITY_AUDIT.md), which also lists what is not yet covered.

## Privacy

Lightpad is 100% offline and makes no network connections. It collects no data; your
settings, session and recovery data stay on your computer.  
See the [privacy policy](PRIVACY.md).

## License

Copyright (c) 2026 Simplest Soft.

Lightpad is free software: you can redistribute it and/or modify it under the terms of the GNU
Affero General Public License, version 3.  
See [LICENSE](LICENSE) for the full text.
