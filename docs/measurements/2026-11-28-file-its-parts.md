# File its parts: Windows before and after

Release builds with Rust 1.99.1: `0336939` (`f/parts-window`) and `c62a800`
(`f/parts-run`). `tools/compare-builds.py`, nine interleaved runs per build,
`fixtures/sample.rs`, 1280 × 800, with `--behind`, `--no-session` and isolated settings.

| Measurement | Before, median (range) | After, median (range) |
|---|---:|---:|
| First frame, ms | 71.30 (70.70–74.60) | 71.80 (70.00–73.60) |
| Idle private memory, MiB | 27.50 (27.30–27.90) | 27.60 (27.50–28.00) |
| Keystroke p50, ms | 0.48 (0.47–0.49) | 0.48 (0.48–0.49) |
| Keystroke p95, ms | 0.54 (0.54–0.60) | 0.55 (0.53–0.66) |
| Scroll p50, ms | 0.40 (0.39–0.41) | 0.40 (0.40–0.41) |
| Scroll p95, ms | 0.50 (0.47–0.59) | 0.48 (0.47–0.51) |
| Executable, bytes | 10,664,448 | 10,776,064 |

The timing and memory ranges overlap. All after samples met the first-frame budget
and stayed below 30 MiB at idle. The exe grew by 111,616 bytes (1.05%) including the
review merge. Idle CPU was not measured separately; the review's input deadline is
only active in a heading rename, and checking, records and writes are not on launch.
