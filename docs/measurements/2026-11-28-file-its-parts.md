# File its parts: Windows before and after

Release builds with Rust 1.99.1: `0336939` (`f/parts-window`) and `e8a6b25`
(`f/parts-run`, toolkit `a8ee3b2`). `tools/compare-builds.py`, nine interleaved runs per build,
`fixtures/sample.rs`, 1280 × 800, with `--behind`, `--no-session` and isolated settings.

| Measurement | Before, median (range) | After, median (range) |
|---|---:|---:|
| First frame, ms | 73.30 (70.80–80.10) | 73.40 (70.90–79.30) |
| Idle private memory, MiB | 27.60 (27.30–27.80) | 27.40 (27.20–27.80) |
| Keystroke p50, ms | 0.48 (0.48–0.49) | 0.49 (0.48–0.49) |
| Keystroke p95, ms | 0.53 (0.52–0.55) | 0.54 (0.53–0.56) |
| Scroll p50, ms | 0.40 (0.40–0.41) | 0.41 (0.40–0.41) |
| Scroll p95, ms | 0.48 (0.46–0.49) | 0.48 (0.48–0.49) |
| Executable, bytes | 10,664,448 | 10,831,872 |

The timing and memory ranges overlap. All after samples met the first-frame budget
and stayed below 30 MiB at idle. The exe grew by 167,424 bytes (1.57%), including the
review merge and toolkit pin. The reported CPU fault on this machine is a caveat for
absolute timings; no timing outliers appeared in this run. Idle CPU was not measured
separately. The review's input deadline is only active in a heading rename, and
checking, records and writes are not on launch.
