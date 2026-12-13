# State of the work

Last updated 2026-12-14 for the 1.8.0 release gate on `fix/release-known`.

## Released

- **mdedit 1.7.1**, 2026-11-30, tag `v1.7.1`, notes `docs/release-notes/1.7.1.md`, toolkit
  `7613c96` (D-304): DirectWrite text on Windows, the toolkit's R3 fixes. Measured against 1.7.0:
  [measurements](measurements/2026-11-30-1.7.1-against-1.7.0.md). Released with mdview 1.3.0.
- Before it: 1.7.0 (`f405725`, File its parts), 1.6.2, 1.6.1, 1.6.0, 1.5.0; the tags and
  `docs/release-notes/` have each. mdview: 1.3.0 with 1.7.1.
- The shared crates are not released; the apps pin them by commit. **Hub** is its own app.
- Next: **one complete 1.8.0, with mdview 1.4.0 beside it, on the owner's word only** (the owner,
  2026-12-07 and 2026-12-11). No tag before then.
- After 1.8.0, fix its recorded known issues in mdedit STATE, mdview HANDOFF, and the toolkit's Known limits in `docs/features/release-library-run-writes.md`.

## On main, not released (1.8.0)

Every phase of `docs/work-plan-2026-12.md` is merged. The base for this review is `main` at
`c01a66f` after #70 and #71, with the CI fixes from #72 (`eed8cc4`) underneath this branch.
The release notes are `docs/release-notes/1.8.0.md`. The workspace version is still 1.7.1.
- Phase 0 (the outside audit): a key goes only over `https://` or to this computer (#30); pasted
  pictures in a private folder (#29); CI checks dependencies and pins its actions (#28); nothing
  is signed (D-305); the crash-copy notice (#31).
- Phase 1: the toolkit's pieces (frosted menus hung from their buttons, heading and danger rows,
  the menu key, the AI bar as an `InfoBar`, `tip_shortcut`, `BarPointer`, undo in the bar's
  boxes, the API key's wiping, the updater's `Guarded`; DESIGN 102 and the sections before it),
  undo only of this account's signed runs and the marks in "AI runs…" (D-310), Settings over a
  review (#34, D-311), prompt history (D-312, DESIGN 101), long lines coloured (D-315, D-316).
- Phase 2: example prompts, "Put in…" (#61, D-350, DESIGN 107), the report's link to the next
  task.
- Phase 3: pictures capped in the preview's lists (D-345), the library's sorts, ages, opens and
  manual drags (D-327 to D-331, DESIGN 103). WebDAV sync is not built (D-319).
- Phase 4: File its parts makes new notes (D-324, D-342, D-344).
- Phase 5: keep a part in the source (#67, D-352, DESIGN 108), Edit each asks one file ahead
  (D-326, D-333, DESIGN 104), copy names from titles (D-349, DESIGN 106), same-bytes marks
  (D-332, DESIGN 105).
- The owner accepts the exe growth of the pin moves (2026-12-11: mdedit +345 KiB, mdview
  +602 KiB).

The first release review (#70, D-354 to D-358) is merged. The engine refuses requests with the
AI off. Write them up stops on a record failure and records the library text its add read.
Outside reads are bounded, and new note creation and a library rename avoid replacing files.
File its parts rereads the library before making notes. Undo asks again when a move's plan
changes, and older runs can recycle notes outside the library. Unreadable histories are kept.
The AI task window and Split by AI boxes support Ctrl+Z. #71 requires a fresh Enter after the
task picker and overlays (D-360).

## Gap review branch

`fix/release-known` carries #73 from `fix/gap-review`. These changes follow #72 and clear held input on focus loss, end text drags when a visual
block closes, hides an old tab's preview, and schedules briefly busy rewrite locks through the
event loop. It checks the room for new request totals before a rewrite and preserves the undo
record when a checkpoint is refused. It also bounds local library reads to regular files,
refuses lossy prompt history, consumes outside presses on task popovers, and cancels a pending
picture when the keyboard palette opens. The AI shutdown watchdog can still stop a child after
its stdout closes. Filing rechecks a copy-only source; the toolkit checks duplicate cuts against exact
line content. A cross-group move verifies the source row and destination before removing the
old listing, and reports a partial move if that fails. History accepts one UTF-8 BOM. Unix title
reads and Edit each Apply check the opened file before reading. Editor close drains pending
rewrite checkpoints within their retry windows.

Group moves use checked listings and deletion requires a complete scan. Group renames use native
no-replace operations. Saved prompts and note actions read bounded regular files. A failed rewrite
keeps its record. Focus loss releases the Move and Markdown-note buttons. See D-369 through D-371.

Deletion and Move Apply use workers for complete listings, identity and revision checks, and
commit. Delete checks listed-target bindings after bulk reads. Unix deletion keeps groups at a
no-replace recovery path and reports where they are retained. Move checks ownership input
digests, defers document edits during commit and hands resolved destinations to the window.
Split reads the source and record through bounded descriptors. Its worker holds the run lock
through batched checkpoints and records each note's identity before publication. Worker checks
cover preview preflight, destination changes, task source reads and recycling. Split refuses a
changed home or a buffer that does not match its decoded source, and keeps the source if it is
also one of the outputs. Automatic opening loads the verified file identity and bytes on the
worker. Finish also checks the approved home. Undo's read-only worker can be dismissed.
Confirmed Undo and filing run on the write worker. Split Undo checks its record revision and
consent, names permanent group removal and refuses if its group tab has unsaved edits.
Recovery marker comparisons and removal run under the run lock on the write worker.
A Split task carries its submitted AI instruction, accepts the report first and keeps partial
files selected. Undo keeps notes from older Splits that have no identity receipt. A directory
whose parent could not be flushed carries a witness across restarts. File its parts checks a
stable read, binds each request and retry to the submitted selection and connection, and refuses
an unstable listing before writing. Runs, Notes menu availability, the Move to picker, and task
prompts use independent reads. The library worker filters listed notes from groups before
delivery. Workers bind replies to the relevant tab, library, selection or workflow revision.
The Files tree and tab stamps refresh independently, with coalesced rescans. Notes stamps
are checked on a worker. History and saved prompts lock their own files across processes,
recheck the original revision and finish queued writes before Exit. See D-383, D-386,
D-393, D-394, D-395 and D-396. Workers always apply the disk outcome and gate presentation on the current view.
Replace All retires search rows and their refreshes when its report appears. Closing the Results
panel keeps matches for F4 and Shift+F4. Close waits for Replace All and Undo replace.
File them refreshes an open folder search after moving files. Background Files updates keep
the user's scroll position. Only an active-file reveal can ask its worker to scroll.

AI Off closes provider admission and lets one supervisor drain credentials and confirm
termination by a deadline. Settings reports failure if termination cannot be confirmed. A Unix
helper that leaves the engine's process group and detaches before it is identified can survive
Off (D-382). Changing the effective AI service, endpoint, model or effort invalidates Edit each's
request ahead, including a promoted request. A linked viewer uses one shared exit wait for
the local registration. A window that starts without focus leaves its caret timer disarmed.
The macOS TIFF paste worker checks the decoded byte budget. See D-372 through D-378. BOM-less UTF-16 files with NUL bytes are protected
from library and saved-prompt writes. Edit each holds deferred Apply across Settings and reuses
a detached run record on retry. The timed exit drains queued run checkpoints. A provider wrapper
exit stops its stdin writer, including a blocked Windows write when a helper holds the pipe.
Move shares its ownership allowance across Apply validation and mutation. It explains when its
byte limit keeps pictures in place. A newer library order supersedes disk worker snapshots,
including orders saved in this window. See D-387 through D-389.

The branch pins toolkit `0cb5ec49` (PR #387); a pin-only repin to its merge commit is pending.
Verification of the combined branch remains.

## For the owner's look at the end

One look at every new visible state, both themes, before 1.8.0 (the plan's shots table):
- prompt history `task-history-*`; its dates drop at 600 px where the mockup said 520 px;
- Settings over a review: `settings-library-held`, `import-folder-settings`,
  `settings-prompts-held`;
- the last line: `nowrap-*`; the crash-copy notice, cut to "…" at 520 px with a crowded strip;
- `settings-field-focus` (the toolkit's accent outline on a focused box, #32);
- the library: `library-sort-*`, `library-manual-drag`, `library-group-drag`, `library-search`;
- gap review: `preview-switch-waiting-*`, history read refusals, `library-move-partial`, rewrite checkpoint warnings,
  AI URL and redirect refusals, and the joined menu at 1.25× and 1.5× in both themes;
- release gate: `library-delete-replaced-*`, the group-limit footer and split refusal,
  `plan-split-relink*`, `move-ownership-changed*`, `move-checking*`, `move-writing*`, and
  `library-delete-recovered-*`, the `paste-image-*` conversion and target-change notices,
  `settings-ai-shutdown-failed*`, `plan-split-writing*`, `plan-split-checking*` and
  `move-picture-size-*`, `plan-split-open-skipped*` and `move-apply-check-limit*`;
- mdview: italic CJK, symbols and keycaps now slant (`italic-*`, `emoji-light`); its settings
  focus outline (`settings-font-focus-*`).

## Not verified

- Nothing of 1.8.0 has been run by hand in a real window. Linux and macOS are checked by CI only.
- The gap review is verified locally on Windows. Unix FIFO handling and native macOS Control-click
  delivery and exclusive renames on Linux and macOS still need their platforms.
- Budgets: the phase 0 and 1 figures were taken on a busy machine (first frame about 120 to 130
  ms, the same on `main` and the branches; about 80 ms on a quieter one). A measurement on a
  quiet machine is owed before 1.8.0.
- The real AI run on a copy of the owner's wiki (phase 1, item 7) is not done.
- Older: the 1.6.x motion and palette changes by hand; the installer and packages by hand; the
  hosted Mac self-update test (D-288); the real AppImage updater; Linux launch and idle costs.

## Waiting for the owner

- **Library writes across two programs** (release review, High 2): this branch opts into the
  toolkit's shared library and run locks at `0cb5ec49`. Coordination with mdview starts when
  it adopts the same lock. Repin to the toolkit merge commit after PR #387 merges.
- **An older run's notes outside the library folder go to the Recycle Bin on undo** (D-357):
  one line in `recycle.rs` (`recoverable`) to take back.
- **AI library work**, `docs/ai-library-plan.md` section 8: the resizer for V; a new crate to be
  priced first (rule 7).
- **`docs/ai-web-plan.md`**: the AI searching the web; its five decisions. **Audit 4's questions**: C4 (D-183), A F8 (D-162), W11 needs `jiff` (rule 7), D-180's causes.
- **Dependabot**: mdview #3 (`windows-sys`) and toolkit #320 to #323 are not handled; mdedit's
  #36: `regex-automata` 0.4.19 and `sha2` 0.11.3 are taken; `ureq` 3.6.0 waits for the owner,
  since mdedit-ai pins `=3.5.2` and 3.6.0 adds `aws-lc-rs`, `aws-lc-sys`, `cmake`, `dunce` and
  `fs_extra` (rustls on Linux).

## Known to be wrong

These findings cover `main` and the 1.8.0 release branch. D-399 narrows D-397 for this release.

- File them rollback can remove a sync client's byte-identical copy if it replaces the copy at the destination before rollback.
- File them can retarget a source tab to a destination already owned by another open tab.
- Renaming an open file in Explorer and then opening it by the new name leaves the old tab marked missing and opens a separate tab at the new path. File them retargeting can then give the tabs the same path.
- Compare with saved reads the whole saved file on the window thread, and Compare with file resolves the picked path there. A slow disk can stall the window while either operation runs.
- When a picked comparison file finishes loading, Compare can take focus from Find if Find was opened in the meantime.
- A folder import that creates a group over 1 MiB can read that group back as empty.
- A prompt-save acknowledgment can suppress a newer prompt read that is still waiting to be delivered.
- The stalled-save exit notice can be replaced or disappear before a second Close exits without saving the session.
- Split Undo sends the verified note to the bin from `.mdedit-split-undo-*`, so the bin's Restore puts it back in that staging folder (D-383).
- The HTTP picture byte count includes only requests that received a response confirming transmission (D-382).
- Find a match in Open Tabs, close Results and the note, then move the closed note with File them. F4 still looks at the old path and says the file is missing. This also happens in 1.7.1.
- Edit away a note's last match, close it without saving, and reopen it. Results can omit the restored match until you search again. This also happens in 1.7.1.
- Save As to a new name on a slow disk can replace a file a sync client or another window creates while mdedit writes its temporary file (also in 1.7.1). Fix later: publish without replacement and ask before overwriting.
- File its parts updating an existing note, or Notes updating a group listing, can replace a newer in-place save made while mdedit stages its copy: the check precedes staging and the later identity check misses it. Fix later: compare expected bytes after staging, just before rename.
- Confirming a typed group, section or note name while another window holds the library lock shows the busy notice but clears the name.
- Applying an Edit each review while another save holds the file lock leaves Apply disabled for that review; its accepted hunks cannot be retried.
- A busy rewrite retries on the window timer and rereads its source each time; Close with a queued checkpoint sleeps and retries on the window thread for up to 100 ms. A slow disk can pause the window.
- Start a Move while another window holds the library lock and close during its retry: if Move is refused, the window can close before showing the refusal.
- Notes → New group creates a 513th group in a library already holding 512; one group drops out of the list because the pane reads 512.
- If the recovery marker cannot be read for approval, the only button may say "Clear recovery marker" but only dismisses the dialog; the marker remains on disk.
- An older app or sync client writing without the library lock can still change a file between mdedit's final check and rename.
- **Exit is held once when `opened.ini` cannot be written** (D-335, review of #63): by design
  the first close shows the refusal and the second closes; the close waits up to 2 s for the
  writer. Left as decided.
- The release branch takes the toolkit's bounded picture-decoding and allocation fixes (audit C-02). Released 1.7.1 predates them.
- Lines over 50,000 characters are coloured only up to there (D-315); a `//` comment's colour or
  a long string's can stop at a cut between two pieces of 10,000 characters.
- **Scroll over the budget on a long-line file** (D-315): the 1.5 MB minified JavaScript file with
  wrap off scrolls at p95 5.08 to 6.19 ms, over the 4 ms budget; it is over it on the pin too.
- **Memory over the budget with coloured Markdown**: a note with inline markup takes 32 to
  34 MiB idle (the 30 MiB budget is measured on `sample.rs`, 27.4 MiB): the grammar's compiled
  rules, on every build since before D-315 (D-316). A 1.5 MB file of 5,000-character lines of
  JavaScript takes 38.6 MiB (21.1 with them plain), and 6.4 MiB more with the minimap on, not
  explained.
- **Move recovery** (D-373): the pinned toolkit writes new digests after the library edits. A
  crash in between can leave a half-undo. Its cleanup also leaves empty descendants of a group's
  home when the home is outside the library. Both paths are in the toolkit.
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

- Shared crates and embedded preview: `main` pins toolkit `9d016e82` (#382, D-353), after
  `744f4b1e` (#67, D-352) and `2344308d` (#66, D-351); 1.7.1 shipped on `7613c96`, 1.7.0 on
  `e7342ff`. The opt-ins taken are listed in `docs/CODE.md` and the decisions it names. The
  1.0.6 updater test pin `49de4ec` serves `tests/release_manifest.rs`. winit `62fa727`,
  softbuffer `dd18fec`. On Linux, mdedit finds a co-installed viewer off `PATH` (D-286).
- Branches: `main`; `fix/ci-main` (#72); `fix/gap-review` (this review); the merged `feat/*`, `fix/*` and `f/*`
  branches kept on origin; the unmerged `mock/*` drawings, `spike/v-resizer`,
  `spike/frosted-window`, `chore/dependabot`.
- Worktrees: `main` in `Desktop\markdown-editor-ai`; `Desktop\md-wt\gap-fixes` (gap review).
