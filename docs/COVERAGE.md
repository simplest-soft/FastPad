# Test coverage

## Gates

| Gate | Threshold | Scope |
|---|---|---|
| Core modules | **100 % of lines, per file** | `src\editor\`, `src\convert\`, `src\syntax\`, `src\storage\`, `diff.rs`, `src\encoding\`, `recovery.rs`, `session.rs`, `search.rs`, `src\config\`, `src\shortcuts\`, `src\format\`, `src\markdown\`, `document.rs`, `tabs.rs`, `src\app\logic\` |
| Every other file | **at least 95 % of lines, per file** | everything under `src\` (and `shell\src\`) not in a core module, except `src\testkit\` |
| Overall | **at least 97 % of lines** | everything under `src\` (and `shell\src\`) except `src\testkit\` |

The gates are enforced by `scripts\coverage.ps1` (exit code 1 when one fails) and by the
`coverage` CI job. Keep the module list in the script and this table in sync.

Line coverage is what llvm-cov reports as "Lines": a line counts as covered when code on it ran.
Tests and benches themselves are not measured.

## Running

```powershell
# once: the pinned nightly with llvm-tools, and the profiler runtime
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\setup-coverage.ps1

# build instrumented tests, run everything, merge, report, check the gates
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\coverage.ps1

# options
#   -NoGate            report only
#   -Html              also write target\coverage\html\
#   -NoRun             report on the last run (refused if sources changed since)
#   -Uncovered <regex> list uncovered lines and never-run functions of matching files
#   -Export <file>     write the full llvm-cov JSON export
```

Results go to `target\coverage\summary.txt` (per-file table) and `summary.json`. The normal
`target\` builds are not touched; instrumented builds live in `target\coverage\`.

## How coverage works on the GNU toolchain

Rust's GNU toolchains ship without the `profiler_builtins` runtime, so `-C instrument-coverage`
alone fails to link. The scripts work around that without Visual Studio or admin rights:

- **Toolchain:** `nightly-2026-12-04-x86_64-pc-windows-gnu` (LLVM 23.1.7) with `llvm-tools`.
  The nightly is only used for coverage; releases build on stable.
- **Runtime:** `libclang_rt.profile-x86_64.a` from the llvm-mingw 20261202 release, built with
  the same LLVM version. `setup-coverage.ps1` downloads the archive, checks its SHA-256 and
  extracts only that file into `.tools\coverage\`.
- **Flags:** `-C instrument-coverage -Z no-profiler-runtime -C link-arg=<runtime>` links the
  runtime explicitly; `-C link-dead-code` keeps records of functions the linker would drop;
  `-C llvm-args=-instrprof-atomic-counter-update-all` makes counters on worker threads
  (persistence, search, conversion) exact; `--cfg coverage_nightly` enables the
  `coverage(off)` attribute described below.
- **No cross-crate inlining** (`-Z cross-crate-inline-threshold=never`): otherwise every test
  binary gets its own copy of small functions, and llvm-cov counts the best single copy of a
  function, not the union of what all copies ran, so lines that tests did run read as missed.
- **One build:** every test (including the `testkit` UI tests, run with one thread) runs from a
  single build of the library with the `testkit` feature. Merging profiles of builds that differ
  by a `cfg` makes llvm-cov drop the counts of the differing functions.
- Tests that need a fresh process (SQLite unavailable, for example) start their own test binary
  again; the child writes its own profile, which is merged too.

## Exclusions

Code is excluded only when it cannot run inside a test process, with
`#[cfg_attr(coverage_nightly, coverage(off))]` and a comment saying why. Everything else is
tested, including error paths (fault injection through `testkit`, damaged files, a blocked
recovery folder, a database with a dropped table, and so on).

| Excluded | Why |
|---|---|
| `src\main.rs` `main`, `lib::run` | Process entry point; exercised by `scripts\e2e.ps1` against the real executable |
| `window::run` | Command line, single-instance mutex and the process exit code; e2e checks 2, 4 and 8 |
| `window::create_and_run`, `window::message_loop` | Block in `GetMessageW` until the user quits; e2e |
| `platform::real_message_box`, `platform::file_dialog` | Modal system dialogs that need a person; test builds answer prompts from the `testkit` queue instead |
| `ui::gfx` renderer `DrawInlineObject` | Required by `IDWriteTextRenderer`; DirectWrite calls it only for inline objects, which Lightpad's layouts never contain |

The pieces of process start-up that can run in a test are tested directly: forwarding files to
the window of a running instance (`window::forward_to_running`), `--dump-session`
(`window::dump_session`), the crash log written by the panic hook (in a child process), and both
benchmark modes (`--bench-startup`, `--bench-interaction`) driven inside a test window.

Code that only exists without the `testkit` feature (the bodies of the font dialog, popup menus,
opening the browser or Explorer, and showing the real dialogs) is not compiled into the measured
build at all: in tests those calls are answered by the `testkit` prompt queue, and the real
implementations are exercised by `scripts\e2e.ps1`. Running external programs is measured: the
tests start small `.cmd` scripts and `findstr.exe`.

## Results

Run of 2026-12-17 (`scripts\coverage.ps1`, every gate passed): every core module at 100 %, every other file at least 95 % (lowest: `src\window\mod.rs`), **98.73 %** overall (16,855 of 17,071 lines).

| File | Lines | Covered | Percent |
|---|---:|---:|---:|
| `shell\src\lib.rs` | 145 | 143 | 98.62% |
| `src\a11y\mod.rs` | 156 | 150 | 96.15% |
| `src\a11y\text.rs` | 94 | 91 | 96.81% |
| `src\a11y\uia\element.rs` | 158 | 158 | 100% |
| `src\a11y\uia\mod.rs` | 119 | 117 | 98.32% |
| `src\a11y\uia\patterns.rs` | 55 | 54 | 98.18% |
| `src\a11y\uia\text_pattern.rs` | 87 | 84 | 96.55% |
| `src\a11y\uia\text_range.rs` | 235 | 227 | 96.60% |
| `src\a11y\uia\variant.rs` | 45 | 45 | 100% |
| `src\app\a11y\actions.rs` | 119 | 117 | 98.32% |
| `src\app\a11y\caret.rs` | 44 | 44 | 100% |
| `src\app\a11y\mod.rs` | 43 | 43 | 100% |
| `src\app\a11y\queries.rs` | 199 | 194 | 97.49% |
| `src\app\a11y\regions.rs` | 202 | 199 | 98.51% |
| `src\app\a11y\snapshot.rs` | 167 | 166 | 99.40% |
| `src\app\actions.rs` | 71 | 68 | 95.77% |
| `src\app\appearance.rs` | 102 | 97 | 95.10% |
| `src\app\bench.rs` | 128 | 124 | 96.88% |
| `src\app\caret.rs` | 58 | 58 | 100% |
| `src\app\caret_blink.rs` | 24 | 24 | 100% |
| `src\app\chrome.rs` | 164 | 156 | 95.12% |
| `src\app\commands\edit.rs` | 56 | 54 | 96.43% |
| `src\app\commands\file.rs` | 66 | 64 | 96.97% |
| `src\app\commands\format.rs` | 48 | 47 | 97.92% |
| `src\app\commands\mod.rs` | 18 | 18 | 100% |
| `src\app\commands\search.rs` | 8 | 8 | 100% |
| `src\app\commands\tools.rs` | 18 | 18 | 100% |
| `src\app\commands\view.rs` | 37 | 36 | 97.30% |
| `src\app\compare\mod.rs` | 69 | 69 | 100% |
| `src\app\compare\view.rs` | 198 | 195 | 98.48% |
| `src\app\documents.rs` | 137 | 133 | 97.08% |
| `src\app\files.rs` | 197 | 190 | 96.45% |
| `src\app\find\bar.rs` | 147 | 140 | 95.24% |
| `src\app\find\mod.rs` | 12 | 12 | 100% |
| `src\app\find\search.rs` | 230 | 223 | 96.96% |
| `src\app\input\chars.rs` | 59 | 57 | 96.61% |
| `src\app\input\hit_test.rs` | 116 | 112 | 96.55% |
| `src\app\input\keyboard.rs` | 136 | 136 | 100% |
| `src\app\input\menus.rs` | 139 | 133 | 95.68% |
| `src\app\input\mouse_down.rs` | 171 | 170 | 99.42% |
| `src\app\input\mouse_drag.rs` | 227 | 219 | 96.48% |
| `src\app\input\mouse_up_wheel.rs` | 81 | 78 | 96.30% |
| `src\app\keys.rs` | 270 | 270 | 100% |
| `src\app\logic\args.rs` | 74 | 74 | 100% |
| `src\app\logic\status.rs` | 20 | 20 | 100% |
| `src\app\logic\tabs.rs` | 53 | 53 | 100% |
| `src\app\logic\text.rs` | 123 | 123 | 100% |
| `src\app\look.rs` | 55 | 55 | 100% |
| `src\app\menu_state.rs` | 62 | 62 | 100% |
| `src\app\mod.rs` | 79 | 78 | 98.73% |
| `src\app\paint\bars.rs` | 204 | 201 | 98.53% |
| `src\app\paint\compare.rs` | 125 | 121 | 96.80% |
| `src\app\paint\editor.rs` | 149 | 144 | 96.64% |
| `src\app\paint\editor_draw.rs` | 63 | 60 | 95.24% |
| `src\app\paint\editor_rows.rs` | 209 | 207 | 99.04% |
| `src\app\paint\layout.rs` | 214 | 206 | 96.26% |
| `src\app\paint\mod.rs` | 106 | 104 | 98.11% |
| `src\app\paint\scrollbars.rs` | 40 | 40 | 100% |
| `src\app\paint\tabs.rs` | 124 | 119 | 95.97% |
| `src\app\persistence.rs` | 51 | 51 | 100% |
| `src\app\preview\blocks.rs` | 107 | 103 | 96.26% |
| `src\app\preview\mod.rs` | 34 | 34 | 100% |
| `src\app\preview\pane.rs` | 218 | 211 | 96.79% |
| `src\app\preview\table.rs` | 94 | 93 | 98.94% |
| `src\app\session.rs` | 123 | 122 | 99.19% |
| `src\app\settings_file.rs` | 67 | 65 | 97.01% |
| `src\app\textinput.rs` | 51 | 49 | 96.08% |
| `src\app\work.rs` | 209 | 203 | 97.13% |
| `src\app\workspace.rs` | 65 | 65 | 100% |
| `src\config\load.rs` | 134 | 134 | 100% |
| `src\config\mod.rs` | 29 | 29 | 100% |
| `src\config\text.rs` | 214 | 214 | 100% |
| `src\convert\csv.rs` | 158 | 158 | 100% |
| `src\convert\json.rs` | 217 | 217 | 100% |
| `src\convert\mod.rs` | 187 | 187 | 100% |
| `src\convert\toml\read.rs` | 203 | 203 | 100% |
| `src\convert\toml\strings.rs` | 97 | 97 | 100% |
| `src\convert\toml\write.rs` | 87 | 87 | 100% |
| `src\convert\xml\entities.rs` | 39 | 39 | 100% |
| `src\convert\xml\read.rs` | 183 | 183 | 100% |
| `src\convert\xml\write.rs` | 86 | 86 | 100% |
| `src\convert\yaml\flow.rs` | 107 | 107 | 100% |
| `src\convert\yaml\lines.rs` | 122 | 122 | 100% |
| `src\convert\yaml\read.rs` | 267 | 267 | 100% |
| `src\convert\yaml\scalar.rs` | 65 | 65 | 100% |
| `src\convert\yaml\write.rs` | 123 | 123 | 100% |
| `src\diff.rs` | 175 | 175 | 100% |
| `src\document.rs` | 194 | 194 | 100% |
| `src\editor\history.rs` | 52 | 52 | 100% |
| `src\editor\lines.rs` | 67 | 67 | 100% |
| `src\editor\mod.rs` | 213 | 213 | 100% |
| `src\editor\movement.rs` | 242 | 242 | 100% |
| `src\editor\ops\clipboard.rs` | 71 | 71 | 100% |
| `src\editor\ops\lines.rs` | 118 | 118 | 100% |
| `src\editor\ops\transform.rs` | 103 | 103 | 100% |
| `src\editor\ops\typing.rs` | 102 | 102 | 100% |
| `src\editor\selection.rs` | 59 | 59 | 100% |
| `src\encoding\cp1252.rs` | 12 | 12 | 100% |
| `src\encoding\decode.rs` | 152 | 152 | 100% |
| `src\encoding\detect.rs` | 59 | 59 | 100% |
| `src\encoding\encode.rs` | 39 | 39 | 100% |
| `src\encoding\mod.rs` | 52 | 52 | 100% |
| `src\format\external.rs` | 13 | 13 | 100% |
| `src\format\indent.rs` | 107 | 107 | 100% |
| `src\format\json.rs` | 108 | 108 | 100% |
| `src\format\mod.rs` | 30 | 30 | 100% |
| `src\format\xml.rs` | 133 | 133 | 100% |
| `src\markdown\block.rs` | 165 | 165 | 100% |
| `src\markdown\inline.rs` | 213 | 213 | 100% |
| `src\markdown\lines.rs` | 157 | 157 | 100% |
| `src\markdown\mod.rs` | 11 | 11 | 100% |
| `src\platform\clipboard.rs` | 45 | 43 | 95.56% |
| `src\platform\dialogs.rs` | 23 | 23 | 100% |
| `src\platform\mod.rs` | 64 | 63 | 98.44% |
| `src\platform\process.rs` | 119 | 116 | 97.48% |
| `src\platform\system.rs` | 77 | 76 | 98.70% |
| `src\recovery.rs` | 187 | 187 | 100% |
| `src\search.rs` | 165 | 165 | 100% |
| `src\session.rs` | 188 | 188 | 100% |
| `src\shortcuts\doc.rs` | 18 | 18 | 100% |
| `src\shortcuts\keymap.rs` | 80 | 80 | 100% |
| `src\shortcuts\keys.rs` | 75 | 75 | 100% |
| `src\shortcuts\mod.rs` | 22 | 22 | 100% |
| `src\storage\mod.rs` | 147 | 147 | 100% |
| `src\storage\sqlite.rs` | 126 | 126 | 100% |
| `src\syntax\highlight.rs` | 74 | 74 | 100% |
| `src\syntax\lang.rs` | 196 | 196 | 100% |
| `src\syntax\lexers\batch.rs` | 63 | 63 | 100% |
| `src\syntax\lexers\continuation.rs` | 122 | 122 | 100% |
| `src\syntax\lexers\css.rs` | 80 | 80 | 100% |
| `src\syntax\lexers\csv.rs` | 31 | 31 | 100% |
| `src\syntax\lexers\generic.rs` | 243 | 243 | 100% |
| `src\syntax\lexers\ini.rs` | 30 | 30 | 100% |
| `src\syntax\lexers\json.rs` | 37 | 37 | 100% |
| `src\syntax\lexers\markdown.rs` | 159 | 159 | 100% |
| `src\syntax\lexers\markup.rs` | 129 | 129 | 100% |
| `src\syntax\lexers\mod.rs` | 98 | 98 | 100% |
| `src\syntax\lexers\spec.rs` | 69 | 69 | 100% |
| `src\syntax\lexers\toml.rs` | 66 | 66 | 100% |
| `src\syntax\lexers\yaml.rs` | 79 | 79 | 100% |
| `src\tabs.rs` | 110 | 110 | 100% |
| `src\ui\editor_view.rs` | 231 | 230 | 99.57% |
| `src\ui\gfx\dw.rs` | 58 | 56 | 96.55% |
| `src\ui\gfx\layout.rs` | 36 | 35 | 97.22% |
| `src\ui\gfx\mod.rs` | 45 | 45 | 100% |
| `src\ui\gfx\renderer.rs` | 99 | 95 | 95.96% |
| `src\ui\gfx\surface.rs` | 127 | 124 | 97.64% |
| `src\ui\menu.rs` | 264 | 254 | 96.21% |
| `src\ui\theme.rs` | 202 | 202 | 100% |
| `src\window\forward.rs` | 47 | 45 | 95.74% |
| `src\window\mod.rs` | 120 | 114 | 95% |
| `src\window\msg_input.rs` | 103 | 101 | 98.06% |
| `src\window\msg_system.rs` | 112 | 110 | 98.21% |
| `src\window\msg_window.rs` | 152 | 146 | 96.05% |
| `src\window\panic.rs` | 14 | 14 | 100% |
