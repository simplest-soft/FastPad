# Benchmarks

Recorded results of the release build. Machine: 12th Gen Intel Core i7-12700F, Windows 11
(10.0.26200).

| File | Produced by | What |
|---|---|---|
| `startup.json` | `scripts\bench-startup.ps1` | Cold and warm start to the first painted frame, empty and with 20 restored tabs; private memory |
| `interaction.json` | `lightpad --bench-interaction benchmarks\interaction.json` | Keystroke and caret latency to a painted frame, scrolling, checkpoint cost, idle CPU over 3 s, memory |
| `core.json` | `cargo bench --bench core -- --json benchmarks\core.json` | Open, save, regex find-all on 100 MB; diff of 200k lines; recovery checkpoints |

## Results against the targets

| Measure | Target | Result | |
|---|---|---|---|
| Startup, warm, to visible window | < 150 ms | 52 ms | met |
| Startup restoring 20 tabs | ~60 ms | 47 ms | met |
| Private memory after startup | < 8 MB | 6.7 MB (7.2 MB with 20 tabs) | met |
| Keystroke to painted frame | < 3 ms | p50 0.75 ms, p95 0.94 ms (max 3.7 ms) | met (p95) |
| Idle CPU | 0 ms | 0 scheduler ticks over 3 s; 1-2 ms of measured cycles (caret blink) | met as measured by the OS tick counter |
| Open 100 MB | ~80 ms | 50 ms | met |
| Save 100 MB | ~110 ms | 82 ms | met |
| Regex find-all in 100 MB | ~150 ms | 110 ms | met |
| Diff 200k x 200k lines | ~40 ms | 50 ms | **missed by 10 ms** |
| Recovery checkpoint (journal append) | ~1 ms | 0.002 ms on the thread, 0.16 ms on the UI thread | met |
| Recovery checkpoint (1 MB snapshot) | — | 7 ms (background thread) | informational |

Notes:

- `interaction.json` records 8.6 MiB private memory: that is after the benchmark has typed 400
  keystrokes, scrolled and built undo history and layouts, not the startup figure.
- The diff benchmark compares two generated 200,000-line files with scattered edits (linear-space
  Myers). The 40 ms target is not reached on this machine; the comparison runs on a background
  thread, so the editor stays responsive while it works.
- Idle CPU: with the caret blinking, the UI thread wakes twice a second to paint the caret. The
  process stays at zero scheduler ticks; cycle counting shows about 1 ms per 3 s. Set
  `"caret_blink": false` to stop the blink timer.

## Reproducing

```powershell
cargo build --release
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\bench-startup.ps1 -Out benchmarks\startup.json
target\release\lightpad.exe --bench-interaction benchmarks\interaction.json
cargo bench --bench core -- --json benchmarks\core.json
```

Close other heavy programs first; the startup script runs each case 10 times and reports
medians. The benchmarks use temporary data folders and never touch your session.
