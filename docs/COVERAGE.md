# Test coverage

## Gates

| Gate | Threshold | Scope |
|---|---|---|
| Core modules | **100 % of lines, per file** | `src\editor\`, `src\convert\`, `src\syntax\`, `src\storage\`, `diff.rs`, `encoding.rs`, `recovery.rs`, `session.rs`, `search.rs`, `config.rs`, `shortcuts.rs`, `format.rs`, `markdown.rs`, `document.rs`, `tabs.rs`, `app\logic.rs` |
| Overall | **at least 97 % of lines** | everything under `src\` (and `shell\src\`) except `testkit.rs` |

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

Run of 2026-12-04 (`scripts\coverage.ps1`, both gates passed): every core module at
100 %, **97.29 %** overall (13,378 of 13,750 lines).

| File | Lines | Covered | Percent |
|---|---:|---:|---:|
| `shell\src\lib.rs` | 228 | 214 | 93.86% |
| `src\app\bench.rs` | 130 | 125 | 96.15% |
| `src\app\compare.rs` | 233 | 196 | 84.12% |
| `src\app\find.rs` | 342 | 330 | 96.49% |
| `src\app\input.rs` | 809 | 738 | 91.22% |
| `src\app\logic.rs` | 216 | 216 | 100% |
| `src\app\mod.rs` | 1072 | 997 | 93.00% |
| `src\app\paint.rs` | 967 | 935 | 96.69% |
| `src\app\preview.rs` | 278 | 273 | 98.20% |
| `src\app\textinput.rs` | 54 | 52 | 96.30% |
| `src\app\work.rs` | 208 | 202 | 97.12% |
| `src\config.rs` | 322 | 322 | 100% |
| `src\convert\csv.rs` | 158 | 158 | 100% |
| `src\convert\json.rs` | 217 | 217 | 100% |
| `src\convert\mod.rs` | 187 | 187 | 100% |
| `src\convert\toml.rs` | 387 | 387 | 100% |
| `src\convert\xml.rs` | 285 | 285 | 100% |
| `src\convert\yaml.rs` | 681 | 681 | 100% |
| `src\diff.rs` | 175 | 175 | 100% |
| `src\document.rs` | 186 | 186 | 100% |
| `src\editor\mod.rs` | 391 | 391 | 100% |
| `src\editor\movement.rs` | 242 | 242 | 100% |
| `src\editor\ops.rs` | 394 | 394 | 100% |
| `src\encoding.rs` | 314 | 314 | 100% |
| `src\format.rs` | 391 | 391 | 100% |
| `src\markdown.rs` | 546 | 546 | 100% |
| `src\platform.rs` | 305 | 285 | 93.44% |
| `src\recovery.rs` | 187 | 187 | 100% |
| `src\search.rs` | 165 | 165 | 100% |
| `src\session.rs` | 181 | 181 | 100% |
| `src\shortcuts.rs` | 151 | 151 | 100% |
| `src\storage\mod.rs` | 151 | 151 | 100% |
| `src\storage\sqlite.rs` | 126 | 126 | 100% |
| `src\syntax\lexers.rs` | 1206 | 1206 | 100% |
| `src\syntax\mod.rs` | 270 | 270 | 100% |
| `src\tabs.rs` | 110 | 110 | 100% |
| `src\ui\editor_view.rs` | 241 | 222 | 92.12% |
| `src\ui\gfx.rs` | 365 | 324 | 88.77% |
| `src\ui\menu.rs` | 240 | 230 | 95.83% |
| `src\ui\theme.rs` | 136 | 136 | 100% |
| `src\window.rs` | 503 | 480 | 95.43% |
| **Total** | 13750 | 13378 | 97.29% |
