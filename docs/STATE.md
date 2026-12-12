# State of the work

Rewritten, not appended to. Last rewritten 2026-12-11, in phase 1 of `docs/work-plan-2026-12.md`.

## Released

- **mdedit 1.7.1**, 2026-11-30, tag `v1.7.1`, notes `docs/release-notes/1.7.1.md`, toolkit
  `7613c96` (D-304): DirectWrite text on Windows, the toolkit's R3 fixes. Measured against 1.7.0:
  [measurements](measurements/2026-11-30-1.7.1-against-1.7.0.md). Released with mdview 1.3.0.
- **mdedit 1.7.0**, 2026-11-29, `v1.7.0` at `f405725`: File its parts (D-292 to D-303, DESIGN
  100), toolkit `e7342ff`. **1.6.2**, 2026-11-28, `b02ff89`, with mdview 1.2.2 (D-291).
  **1.6.1**, 2026-11-27, `472c53b` (D-289). **1.6.0**, 2026-11-27, `130f5de`: window motion, the
  toolkit's renderer (D-287). **1.5.0**, 2026-11-25, `51d8777`: AI pictures (D-203 to D-230).
- mdview: 1.3.0 with 1.7.1; 1.2.2 `cf22524`; 1.2.1 `e4ae1e2`; 1.2.0 `b2a2f7a`.
- The shared crates are not released; the apps pin them by commit. **Hub** is its own app.
- Next: **one complete 1.8.0, with mdview 1.4.0 beside it, on the owner's word only** (the owner,
  2026-12-07 and 2026-12-11). No tag before then, no release between phases.

## On main, not released (1.8.0)

The release notes so far: `docs/release-notes/1.8.0.md`.
- Phase 0 (the outside audit): a key goes only over `https://` or to this computer, no redirect,
  no proxy for a local server (#30); pasted pictures in a private folder (#29); CI checks
  dependencies and pins its actions (#28); nothing is signed (D-305); a notice when a document is
  too big for a crash copy (#31); README, `CODE.md` and the panic comment (#27).
- Phase 1, so far:
  - the toolkit pin `7613c96` to `0251158` (#32, D-310), with the one-step update swap and undo
    only of this account's signed AI runs;
  - the last line scrolls clear of the horizontal scroll bar (#33);
  - Settings no longer throws away an AI review, and the library folder is held while a task or
    plan needs it (#34, D-311);
  - prompt history in the AI task window (#24, D-312, DESIGN 101);
  - CI: pull requests wait for Apple Silicon only, Intel runs on `main` (D-313);
  - the toolkit pin to `ce0a195` (D-314; a `target/release` build no longer counts as installed,
    #359), and lines over the old limits coloured up to 50,000 characters (D-315), a moment
    after the first frame and never in the minimap (D-316).
- Phase 2 adds “Put in…” to the parts card (#61, D-350, DESIGN 107).
- The owner accepts the exe growth of the pin moves (2026-12-11: mdedit +345 KiB, mdview
  +602 KiB).

## In hand

- Phase 5 item 1, “Keep it in the source too”, is on `feat/p5-keep-source` (D-351, DESIGN
  108). It depends on toolkit `feat/parts-keep` after the `feat/pin-final` update.

Phase 1 of `docs/work-plan-2026-12.md`; the process is D-313 (one builder per change, Fable's
review, Windows checks here, merged to `main`, CI looked at on `main` afterwards).
- mdview (its half of phase 1): the pin to `ce0a1955`; frosted context menus, `BarPointer`, the
  toolkit's toasts, the updater's `Guarded`, macOS `exchange-required`, `press::let_go_all`.
- Next in phase 1: mdedit's toolkit pieces (`docs/toolkit-suggestions-2026-12.md`): frosted menus
  and the joined menu bar; heading and danger rows; the menu key and Shift+F10; the AI bar as an
  `InfoBar`; the toast stack; `tip_shortcut`; `BarPointer`; undo in the find, replace, go-to and
  instruction boxes; the API key's wiping; `Guarded`; macOS `exchange-required`. Then File its
  parts on a copy of the owner's wiki, and the phase's shots and measurements against 1.7.1.
- Phase 3's library sorts, ages, opens and manual drags (D-327 to D-331, DESIGN 103) on
  `feat/p3-library`; pictures capped in lists and mdview's background open still to come (WebDAV
  sync is not built, D-319).

## For the owner's look at the end

One look at every new visible state, both themes, before 1.8.0 (the plan's shots table):
- prompt history `task-history-*`; its dates drop at 600 px where the mockup said 520 px;
- Settings over a review: `settings-library-held`, `import-folder-settings`,
  `settings-prompts-held`;
- the last line: `nowrap-*`; the crash-copy notice, cut to "…" at 520 px with a crowded strip;
- `settings-field-focus` (the toolkit's accent outline on a focused box, #32);
- the library: `library-sort-*`, `library-manual-drag`, `library-group-drag`, `library-search`;
- mdview: italic CJK, symbols and keycaps now slant (`italic-*`, `emoji-light`); its settings
  focus outline (`settings-font-focus-*`).

## Not verified

- Nothing of 1.8.0 has been run by hand in a real window. Linux and macOS are checked by CI only.
- Budgets: the phase 0 and 1 figures were taken on a busy machine (first frame about 120 to 130
  ms, the same on `main` and the branches; about 80 ms on a quieter one). A measurement on a
  quiet machine is owed before 1.8.0.
- The real AI run on a copy of the owner's wiki (phase 1, item 7) is not done.
- Older: the 1.6.x motion and palette changes by hand; the installer and packages by hand; the
  hosted Mac self-update test (D-288); the real AppImage updater; Linux launch and idle costs.

## Waiting for the owner

- **AI library work**, `docs/ai-library-plan.md` section 8: the resizer for V; a new crate to be
  priced first (rule 7).
- **`docs/ai-web-plan.md`**: the AI searching the web; its five decisions.
- **Audit 4's questions**: C4 (D-183), A F8 (D-162), W11 needs `jiff` (rule 7), D-180's causes.
- From `docs/ai-tasks-next-plan.md` (the owner, 2026-12-01, "ok to most"): File its parts makes
  new notes (built, D-324, but for its one real run on a copy of the owner's wiki), example
  prompts, a report's link
  to the next task, Edit each asking ahead, File them
  marking copies. Phase 2 of the work plan takes the small ones.
- **Dependabot**: mdview #3 (`windows-sys`) and toolkit #320 to #323 are not handled; mdedit's
  #36: `regex-automata` 0.4.19 and `sha2` 0.11.3 are taken; `ureq` 3.6.0 waits for the owner,
  since mdedit-ai pins `=3.5.2` and 3.6.0 adds `aws-lc-rs`, `aws-lc-sys`, `cmake`, `dunce` and
  `fs_extra` (rustls on Linux).

## Known to be wrong on `main`

- Lines over 50,000 characters are coloured only up to there (D-315); a `//` comment's colour or
  a long string's can stop at a cut between two pieces of 10,000 characters.
- **Scroll over the budget on a long-line file** (D-315): the 1.5 MB minified JavaScript file with
  wrap off scrolls at p95 5.08 to 6.19 ms, over the 4 ms budget; it is over it on the pin too.
- **Memory over the budget with coloured Markdown**: a note with inline markup takes 32 to
  34 MiB idle (the 30 MiB budget is measured on `sample.rs`, 27.4 MiB): the grammar's compiled
  rules, on every build since before D-315 (D-316). A 1.5 MB file of 5,000-character lines of
  JavaScript takes 38.6 MiB (21.1 with them plain), and 6.4 MiB more with the minimap on, not
  explained.
- **A closed mdview is still missed** (D-101): closing it by hand can leave "Stop the preview" in
  mdedit. D-102 and D-105 are merged but not tried; the failing case was not reproduced.
- **The 512-file limit**: past 512 `.md` files in the library folder, those that sort last drop
  out of the list.
- **Deleting a library file orphans its notes**: the notes stay on disk unlisted, and splitting
  that document again writes nothing.
- **The move**: a crash between the library rewrites and the digest update gives a half-undo;
  folders emptied in a home outside the library stay.
- **File its parts duplicate check**: the pinned toolkit's `parts/compose.rs` ignores trailing
  spaces, so a line with a Markdown hard break can match a line without one.
- A debug-profile `cargo test` failed `closed_stderr` (ICU4X warns on stderr); release is fine.
- `the_preview_page_is_made_again_150_ms_after_a_tick` (`preview-test.yml`, by hand) fails on
  this PC, whose CPU logs WHEA errors on one core; timing tests here are suspect.
- `runs*` shots draw the clock; `dialog-recent` includes the checkout path.

## Known gaps, not planned unless they get in the way

A Linux trash entry gets no deletion date (D-092); a note missing on disk is marked at the next
re-read; side-by-side has no scrollbar; no access keys in the line-ending and encoding menus; no
function list for Vue or Svelte; column selection pads short lines on typing only; no compare
arrows with wrap on; the Markdown menu needs more than 800 px. Split by AI has no progress row
with Cancel and no headings per source; the Recycle Bin cannot restore an original (D-071).

## Pins, branches, worktrees

- Shared crates and embedded preview: toolkit main at `9cbd5c57`
  after the preview picture work (#373, D-345), the run-record fixes
  (#374) and the copy-name review (#375), `2fe67cb`
  (D-323) on main; 1.7.1 shipped on `7613c96`, 1.7.0 on `e7342ff`. Of the toolkit's new pieces
  only the long-line colours (D-315), File its parts' new notes (D-324) and their review fixes
  (D-342, D-344), the library's sorts, ages and manual order (D-327 to D-331) and #368's
  opt-ins (D-343), pictures in lists (D-345) and title-based copy names (D-349) are taken.
  Put in (#370) is used by the parts card (#61). The 1.0.6 updater test pin `49de4ec` serves
  `tests/release_manifest.rs`, which reads the format-1 manifest the release still publishes.
  winit `62fa727`, softbuffer `dd18fec`. On Linux, mdedit finds a co-installed viewer off
  `PATH` (D-286).
- Branches: `main`; old merged branches kept on origin (`f/renderer`, `f/task-names`,
  `f/parts-run`) or locally (`f/1.6.2`, `f/shared-48eedb8`, `f/parts-review`, `f/parts-window`);
  the unmerged `mock/*` drawings, `archive/doc-reorg-draft`, `spike/v-resizer`,
  `spike/frosted-window`, `chore/dependabot`.
- Worktrees: `main`; builders' worktrees under `Desktop\md-wt\` while their work is in hand;
  `hub-wt\app-prs2\mdedit` (hub/notes-file); fifteen old detached worktrees under
  `%TEMP%\opencode\`.
