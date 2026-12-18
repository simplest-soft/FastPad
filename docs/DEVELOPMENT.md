# Developing Lightpad

Everything here works without administrator rights and without Visual Studio.
Run scripts with `powershell -NoProfile -ExecutionPolicy RemoteSigned -File <script>`; that
policy applies only to the process. Never use `-ExecutionPolicy Bypass`. All scripts work in
Windows PowerShell 5.1.

## Toolchain

- Rust stable, GNU target, pinned in `rust-toolchain.toml`.
- `.cargo/config.toml` links with `rust-lld` and `+crt-static`, so the exe needs no runtime DLLs.
- windows-rs imports Win32 functions with `raw-dylib`; on the GNU target rustc needs a
  `dlltool`. `scripts\setup-toolchain.ps1` installs the toolchain and copies LLVM's `llvm-ar`
  as `%USERPROFILE%\.cargo\bin\dlltool.exe` (it acts as `llvm-dlltool` under that name).
- `build.rs` writes the Windows resources (manifest, icon, version) as a `.res` file by hand,
  because there is no `rc.exe`; the icon is drawn by `build/icon.rs`.

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-toolchain.ps1
cargo build --release          # target\release\lightpad.exe
```

## Layout

| Path | What |
|---|---|
| `src/main.rs`, `src/window/` | Entry point, single instance (`forward.rs`), window procedure routing messages by group (`msg_window.rs`, `msg_input.rs`, `msg_system.rs`), panic hook, message loop |
| `src/app/` | The application (see [App](#app) below): commands, input, painting, find, compare, preview, background work |
| `src/app/logic/` | Pure helpers: command-line arguments, tab layout, status and title text |
| `src/ui/` | Rendering: `gfx/` (DirectWrite, text renderer, GDI DIB or Direct2D surface, layout queries), theme, menus, editor line layout |
| `src/a11y/` | UI Automation: snapshot tree and text units; `uia/` holds the COM providers (element, patterns, text ranges) |
| `src/editor/` | Text buffer (ropey), selections, multi-caret edits, undo history, movement; `ops/` for typing, line, transform and clipboard operations |
| `src/document.rs`, `src/tabs.rs` | Documents and the tab list |
| `src/encoding/` | Encoding detection, Windows-1252, streaming decoders and encoders |
| `src/search.rs`, `src/diff.rs` | Find/replace and line/character diff |
| `src/syntax/` | Language table, incremental highlighter, line lexers for 23 languages (`lexers/`) |
| `src/format/`, `src/convert/` | Formatters (JSON, XML, indentation, external programs) and JSON/YAML/XML/CSV/TSV/TOML conversion (one folder per format: reader and writer) |
| `src/markdown/` | Markdown parser for the preview (lines, blocks, inlines) |
| `src/recovery.rs`, `src/session.rs`, `src/storage/` | Crash journal, session store (Windows' own `winsqlite3.dll`), atomic writes |
| `src/config/`, `src/shortcuts/` | `settings.json` (defaults, loading, text) and the command table, key chords, keymap and generated docs |
| `src/platform/` | Thin wrappers over OS calls: dialogs, clipboard, processes, system settings and the registry |
| `src/testkit/` | Test seams, only with the `testkit` feature: the `TestApp` driver and the prompt queue |
| `shell/` | `lightpad_shell.dll`, the IExplorerCommand for the MSIX context menu |
| `wix/`, `packaging/msix/` | Installer sources |
| `benches/`, `benchmarks/` | Benchmarks and recorded results |

### App

`App` (`src/app/mod.rs`) ties the window to components that own their state and can be tested
without a window:

| Field | Component | Owns |
|---|---|---|
| `ws` | `workspace::Workspace` | Open documents, highlighters, document ids, closed-tab history; where new and opened documents go |
| `look` | `look::Appearance` | Palette, fonts, zoom, the Windows accessibility settings (contrast theme, text size, caret width) |
| `persist` | `persistence::Persistence` | The persistence thread, its events, what a checkpoint sends, the session flags |
| `caret` | `caret_blink::CaretBlink` | Caret blinking rules |
| `uia` | `a11y::UiaState` | State shared with the UI Automation providers, painted fields and status items |
| `find`, `compare`, `preview`, `keys`, `work` | their modules | Find bar, comparison, Markdown preview, shortcuts editor, background jobs |

The `impl App` blocks are split by concern: `commands/` (one file per command area, routed by
`Command::area()`), `input/` (hit testing, mouse, keyboard, characters and IME), `paint/`
(layout, tabs, editor, scroll bars, bars, comparison), `a11y/` (snapshot, actions, queries),
`files.rs`, `documents.rs`, `session.rs`, `appearance.rs`, `menu_state.rs`.

### Rules

- At most **400 lines per `.rs` file** (`src`, `shell/src` and `tests`), and **no test modules
  in the sources**: tests live in `tests/`. `scripts\check-structure.ps1` checks both, in CI.
- A new command: add it to the table in `src/shortcuts/mod.rs` (its id prefix gives its area),
  then handle it in the area's file under `src/app/commands/`.
- New state goes into the component that owns it, or a new component with its own tests,
  rather than another `App` field.
- Large test files become directory tests: `tests/<name>/main.rs` with the shared helpers and
  one module per topic (still one test binary).
- Coverage gates (below) hold for every commit.

Runtime dependencies are limited to `ropey`, `regex`, `serde`, `serde_json`, `windows`,
`windows-core` and `windows-numerics`. Do not add others.

## Tests

```powershell
cargo test --release                                            # core and unit tests
cargo test --release --features testkit -- --test-threads=1     # plus in-process UI tests
cargo test --release -p lightpad_shell --features testkit       # Explorer command DLL
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\e2e.ps1
cargo clippy --workspace --all-targets --features lightpad/testkit,lightpad_shell/testkit -- -D warnings
```

- UI tests (`tests/ui_*.rs`) drive a hidden window through `testkit::TestApp`. Dialogs, message
  boxes and file pickers are answered from a queue (`testkit::Prompter`); an unexpected dialog
  fails the test instead of hanging. They need `--test-threads=1` because they share the
  clipboard and the thread's windows.
- Rules every test follows: its own temporary data folder (never `%APPDATA%`); a scratch
  registry key instead of the real Explorer menu key; the previous clipboard text restored; no
  browser or Explorer windows (URLs and folders are recorded instead).
- `scripts\e2e.ps1` builds the release exe and drives the real process with window messages:
  single instance, editing and saving, session restore, crash recovery after killing the
  process, idle CPU and memory, broken settings, and what screen readers see through an
  out-of-process UI Automation client (`System.Windows.Automation`). It uses its own data
  folders. It needs an
  interactive desktop session (windows must be created and shown), so on CI it runs on a
  Windows runner with a logged-on desktop; the in-process UI tests work in any session.
- `LIGHTPAD_FRAME_DUMP=<folder>` makes rendering tests write the frames they compare.
- `tests\a11y\`: palette contrast (4.5:1 text, 3:1 controls), the UI Automation text units,
  and the UIA tree and patterns called in-process. UI code that adds or changes a control must
  also add it to `App::a11y_snapshot` (`src\app\a11y\snapshot.rs`).

## Coverage

Gates: **100 % of lines in every core module**, **at least 95 % in every other file** and **at
least 97 % overall**; see
[COVERAGE.md](COVERAGE.md).

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-coverage.ps1   # once
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\coverage.ps1         # measure and check
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\coverage.ps1 -NoRun -Uncovered 'encoding|diff'
```

## Benchmarks

- `scripts\bench-startup.ps1` measures cold and warm start to the first painted frame (and with
  20 restored tabs).
- `lightpad --bench-interaction out.json` measures keystroke-to-frame latency, idle CPU and
  memory in a real window.
- `cargo bench --bench core` measures open/save/search/diff on generated 100 MB data.

Results are kept in `benchmarks/`; see [benchmarks/README.md](../benchmarks/README.md).

## Shortcuts documentation

`docs/SHORTCUTS.md` is generated from the command table in `src/shortcuts/mod.rs`:

```powershell
cargo run --example shortcuts_doc            # rewrite
cargo run --example shortcuts_doc -- --check # fail if out of date (CI)
```

## Packaging

```powershell
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\package.ps1 [-Msix] [-Sign] [-Timestamp]
```

Writes to `dist\`: the portable zip, the MSI, optionally the MSIX, and their SHA-256 checksums,
both as one list (`SHA256SUMS.txt`) and as a `<package>.sha256` file next to each package. All
use the GNU format (`<hash>  <file name>`, LF line endings), so `sha256sum -c` checks either; on
Windows, compare with `(Get-FileHash <file>).Hash` (upper case). Publish them all with a release.
WiX 3.14, the Windows SDK build tools and cargo-wix are downloaded into `.tools\` with pinned
versions and SHA-256 checks; nothing is installed system-wide.

### MSI (`wix/main.wxs`)

- One package for both "just for me" (no UAC, `%LOCALAPPDATA%\Programs\Lightpad`) and
  "everyone" (`Program Files`, needs admin): `InstallPrivileges="limited"`, `ALLUSERS=2`,
  `MSIINSTALLPERUSER=1`, `HKMU` registry entries.
- `MajorUpgrade` with `AllowSameVersionUpgrades` and `Schedule="afterInstallInitialize"`, so a
  rebuild of the same version replaces the old one instead of installing beside it.
- The install folder is remembered under `Software\Lightpad\Installer\InstallFolder` and
  offered again by the next upgrade.
- **DISABLEROLLBACK:** a standard user cannot secure Windows Installer's rollback folder
  (`Config.Msi`) on a drive other than the Windows drive, which shows error 1926 for every
  file. For per-user installs outside the Windows drive the package sets `DISABLEROLLBACK=1`.
  The cost is that a failed install there is not rolled back.
- Never change the `UpgradeCode`.
- Silent tests: `msiexec /i dist\Lightpad-<v>-x64.msi /qn /l*v install.log`, then `/x`. Back
  up your user PATH first: Windows Installer drops its trailing `;` on removal.

### MSIX

`-Msix` builds `Lightpad-<v>-x64.msix` with `lightpad_shell.dll`, which adds "Edit with
Lightpad" to the compact Windows 11 context menu. File writes are not virtualized, so the MSIX uses
the same data folder as the other builds.

There is one MSIX, with the Microsoft Store identity from Partner Center (Product management >
Product identity): `Simplestsoft.Lightpad`, publisher `CN=35F3AD5E-D69B-43E0-8A32-68B836A001CF`.
Upload it unsigned; the Store signs it. Outside the Store it installs with Developer Mode, or
signed with a certificate whose subject is that publisher (`scripts\new-signing-cert.ps1`
creates one); `-Sign` with any other certificate leaves the MSIX unsigned, with a warning. Never
change the name or publisher, and raise the version in `Cargo.toml` for every Store submission.

### Signing

- Test certificate (current user store, no admin):
  `scripts\new-signing-cert.ps1` writes `.signing\Lightpad-test.cer` and `thumbprint.txt`;
  `-ExportPfx` also writes a `.pfx` protected by `LIGHTPAD_PFX_PASSWORD`.
- `package.ps1 -Sign [-Thumbprint <t>] [-Timestamp]` signs the exe, DLL, MSI and MSIX with
  signtool.
- `.signing/` and `*.pfx` are in `.gitignore`. Never commit certificates, keys or passwords;
  in CI, use protected variables or a cloud signing service.
- An MSIX signed with a self-signed certificate only installs after an administrator imports
  the `.cer` into `LocalMachine\TrustedPeople`. Public releases need a certificate from a public
  CA or Microsoft Trusted Signing.

## CI

`.github/workflows/ci.yml` runs GitHub Actions on `windows-latest` (Windows PowerShell 5.1,
scripts with `-ExecutionPolicy RemoteSigned`): build, the three test commands, clippy, the
format and shortcuts checks, e2e and the coverage gates run in parallel; packaging runs when
they all pass and uploads the zip, MSI and MSIX as the `packages` artifact. The coverage
summary appears on the run's summary page.

The workflow holds no secrets. Signed packages come from a manual run (Actions > CI > Run
workflow, tick "signed"), whose `package-signed` job uses the `signing` environment: create
it under Settings > Environments, add required reviewers, limit it to protected branches or
tags, and give it the secrets `SIGNING_PFX_BASE64` (the `.pfx`, base64) and
`LIGHTPAD_PFX_PASSWORD`. The certificate is imported for the job only and removed afterwards.

## Releasing

1. Update the version in `Cargo.toml` (MSI compares the first three fields) and `CHANGELOG.md`.
2. Run all tests, e2e and the coverage gates.
3. `scripts\package.ps1 -Msix -Sign -Timestamp`.
4. Tag and publish the release. Never move or overwrite an existing tag or release.
