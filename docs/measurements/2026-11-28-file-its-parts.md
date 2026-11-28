# File its parts: Windows before and after

Release builds with Rust 1.99.1: `0336939` (`f/parts-window`) and `e306901`
(`f/parts-run`). `tools/compare-builds.py`, nine interleaved runs per build,
`fixtures/sample.rs`, 1280 × 800, with `--behind`, `--no-session` and isolated settings.

| Measurement | Before, median (range) | After, median (range) |
|---|---:|---:|
| First frame, ms | 78.80 (73.30–134.70) | 77.10 (72.90–96.20) |
| Idle private memory, MiB | 27.40 (27.20–27.70) | 27.50 (27.40–27.90) |
| Keystroke p50, ms | 0.51 (0.50–0.83) | 0.51 (0.48–0.57) |
| Keystroke p95, ms | 0.84 (0.64–1.16) | 1.07 (0.54–1.09) |
| Scroll p50, ms | 0.41 (0.40–0.60) | 0.41 (0.40–0.46) |
| Scroll p95, ms | 0.54 (0.48–0.88) | 0.53 (0.50–0.98) |
| Executable, bytes | 10,664,448 | 10,776,064 |

The timing and memory ranges overlap. All after samples met the first-frame budget
and stayed below 30 MiB at idle. The exe grew by 111,616 bytes (1.05%) including the
review merge. Idle CPU was not measured separately; the review's input deadline is
only active in a heading rename, and checking, records and writes are not on launch.
