# State of the work

Rewritten, not appended to. Last rewritten 2026-11-30, for the 1.7.1 release; the toolkit pin
corrected 2026-12-11 (D-310, D-314).

## Released

- **mdedit 1.7.1**, 2026-11-30, on the owner's word ("make a new release with directwrite and
  everything else"), tag `v1.7.1`, release notes `docs/release-notes/1.7.1.md`. Toolkit
  `7613c96` (#20, D-304): DirectWrite text on Windows (the owner approved the shots), the
  toolkit's R3 fixes, `MDV_ENGINE` and `MDEDIT_UPDATE_MANIFEST` allowed on purpose. Measured
  against 1.7.0: [measurements](measurements/2026-11-30-1.7.1-against-1.7.0.md). Released with
  mdview 1.3.0.
- **mdedit 1.7.0**, 2026-11-29, tag `v1.7.0` at `f405725`, release notes
  `docs/release-notes/1.7.0.md`, record `docs/release-log.md`. File its parts (D-292 to D-303,
  DESIGN 100), the AI task names (D-299) and tooltips (D-300), edit menus repainting by their own
  bounds (D-302), the Notes pane's re-read after its own writes. Toolkit `e7342ff`. mdview was not
  released with it: nothing it uses changed (D-014).
- **mdedit 1.6.2**, 2026-11-28, tag `v1.6.2` at `b02ff89`, release notes
  `docs/release-notes/1.6.2.md`, released with mdview 1.2.2 as a pair on the owner's word ("make a
  release"). `ci` was green on main, the release workflow passed, and it is the latest release on
  GitHub; the Windows exe's SHA-256 matches `mdedit-update-2.txt`. Toolkit `84c0fc8` (D-291). PRs
  #14 (a lost focus ends every drag; the bar's boxes scroll past their ends) and #15 (CLAUDE.md,
  using the toolkit), and the palette and plan screen moved to the toolkit's pointer routes:
  their text fields take the run of clicks, the drag past an end and an edit menu. Tests
  `app/toolkit_routes_tests.rs`; shots `palette-field-menu*` and `plan-split-rename-menu*`
  (`--field-menu`), whose Paste row follows the clipboard of the PC that takes them. `Cargo.lock`
  gained no package. The toolkit gives no bounds for a field's edit menu, so while the palette's
  is open its overlay bound is the whole window (toolkit ROADMAP L21).
- **mdedit 1.6.1**, 2026-11-27, `v1.6.1` at `472c53b`, with mdview 1.2.1: toolkit `48eedb8`'s
  crash, hang and hand-over fixes (D-289). mdview 1.2.0 is sent nothing at a hand-over.
- **mdedit 1.6.0**, 2026-11-27, tag `v1.6.0` at `130f5de`, release notes
  `docs/release-notes/1.6.0.md`. `ci` was green on all four jobs on main and the release workflow
  passed. In it: window motion (D-232 to D-235, D-255 to
  D-283; DESIGN 96 to 98); the AI task window fixes (D-240 to D-254); the preview on the toolkit's
  renderer crates, with its security fixes and vertical-only font hinting (D-287, accepted by the
  owner). The hosted Mac self-update test is deferred and non-blocking (D-288).
- **mdedit 1.5.0**, 2026-11-25, `v1.5.0` at `51d8777`: the AI picture work (D-203 to D-230).
  No picture has been sent to a provider; copies are written on the UI thread (up to 200 MB).
- **mdview 1.2.2**, 2026-11-28, tag `v1.2.2` at `cf22524`, on toolkit `84c0fc8`.
  **mdview 1.2.1**, 2026-11-27, tag `v1.2.1` at `e4ae1e2`, on toolkit `48eedb8`.
  **mdview 1.2.0**, 2026-11-27, tag `v1.2.0` at `b2a2f7a`: the renderer switch to the toolkit's
  crates, with its security fixes. **mdview 1.1.0**, 2026-11-24, `0310e01`.
- The shared crates are not released; the apps pin them by commit. **Hub** is its own app (see
  its `docs/STATE.md`).

## 1.6.0 to 1.6.2: what is not verified

- Not run by hand in a real window: mdedit's motion (menus over a frosted window, Linux, macOS)
  and the AI task window fixes, which were seen in shots only. The owner tried mdview's menus only.
- No measurements on the merged 1.6.0 build. Before it, on Windows: launch median 78.0 ms,
  slowest 103.2 ms, 1 of 31 runs over 100 ms
  (`docs/measurements/2026-11-26-settings-theme-transitions.md`); idle private memory 27.0 MiB.
  Settings sampled 29.3 MiB at 100% scale, 34.6 at 125% and 41.0 at 150% (card only); the scaled
  runs were over 30 MiB before Settings opened. The owner accepted the overrun only during the
  170 ms theme fade (D-282).
- Linux launch and idle costs are unmeasured, and so is the Linux system-theme thread (D-273).
- 1.6.1: the real AppImage updater check (toolkit AI1), the hand-over between real 1.6.0 and
  1.6.1 windows, and measurements of the 1.6.1 build. The release packages were not run by hand.
- 1.6.2: by hand in a real window (the palette's and plan screen's new mouse handling and edit
  menus); the installer and packages by hand. Measured against 1.6.1 on the
  published exes (`docs/measurements/2026-11-28-1.6.2-against-1.6.1.md`): first frame and memory
  the same; the keystroke and scroll frame 0.05 to 0.12 ms slower (about 12 %, ranges apart),
  all of it in paint, far inside the budgets and not explained (no painting code changed). `sample.md` idles at 36 MiB in both builds.

## Waiting for the owner

- **AI library work**, `docs/ai-library-plan.md` section 8, in order after R2: V, drag and drop;
  W, 4a, 4 and 5 are merged. Open: the resizer for V; a new crate to be priced first (rule 7).
- **`docs/ai-web-plan.md`**: the AI searching the web, asked each run. Its five decisions.
- **Audit 4's questions**: C4 (D-183 replaces D-178's interim); A F8 (D-162, Waiting); W11 needs
  `jiff` (rule 7); the shared `%20` and `write_of` causes (D-180).
- **Dependabot**: open PRs (mdedit #9; mdview #2 to #6; shared #2 to #7), and a
  `chore/dependabot` branch in each repo whose `dependabot.yml` was never merged. Not handled yet.
- The notes library is used in a real build and its two faults are fixed, but nothing records
  approval.

## On main, not released

- **The last line scrolls clear of the horizontal scroll bar** when word wrap is off (the owner,
  2026-12-07); in the compare view both panes keep the same scroll limit.

## In hand

- File its parts' measurements on Windows are within budget
  ([measurements](measurements/2026-11-28-file-its-parts.md)); they were taken on this PC,
  whose CPU logs WHEA errors on one core, so they carry that caveat. Not measured: the repaint
  narrowing of D-302 (tests show its frames match full redraws).
- **M1, M2 and D** (D-100): the owner said yes; not started. D waits for R2.

## Next

1. The owner's look at mdedit 1.6.2 in a real window: the palette's and plan screen's edit menus
   (`palette-field-menu*`, `plan-split-rename-menu*` are the shots): menu and Settings fades, and the AI task
   window's flow, in both themes.
2. The owner's look at the 1.4.0 and 1.5.0 shots (R2, W, 4a, 4, 5.8, DD, audit 4, the notes cards),
   and whether to add the viewer's page rows for R2's tinted preview (D-108); then section 8's
   order.
3. The closed mdview, still to be tried (D-101).
4. mdview 1.3.0 was released with 1.7.1 (mdview #12, #13, #14).
5. **To do, from `docs/ai-tasks-next-plan.md`** (the owner, 2026-12-01: "ok to most", added as
   to-dos, not started). In the plan's order, with its day estimates:
   - Prompt history (D-312, DESIGN 101): built, PR #24, to the mockup the owner approved (10 a
     task, a setting to turn it off); Fable's review fixed on the branch. Waits for the owner's
     look at the shots `task-history-*`; not tried by hand, nor on Linux or macOS, 3.
   - File its parts makes new notes, and runs with no note ticked, 10.5. The owner has not said
     go; see the open questions.
   - Settings during a review: built, PR #34 (D-311), waiting for a review. The review now waits
     behind Settings and comes back as it was.
   - Example prompts where a task has no saved prompt, 0.75.
   - "Put in…" on a part, 1.5.
   - A link from a task's report to the next task, 0.75.
   - "Keep it in the source too", per part, 1.
   - Edit each asks for the next file while one is reviewed, 2.
   - File them names a copy from its title, 2.
   - File them marks files with the same bytes, 1.
   - The list-item fix for File its parts is in the toolkit (#142, `dc643a3`); the pin moves to
     the toolkit's newest `main` in phase 1 of `docs/work-plan-2026-12.md`.
   The owner (2026-12-07): no 1.7.2 and no release between phases; everything in
   `docs/work-plan-2026-12.md` ships as one complete 1.8.0. Not started until the owner says.
   Open, the owner not sure (2026-12-01): when a new note is unticked, do its lines stay in the
   source or go to an "unsorted" note; and the plan's other questions (section 10).
6. **To do** (the owner, 2026-12-07; not started): the preview caps a picture inside a list item
   (a checkbox list most of all) at a sensible width, and shows it whole on a click, so a big
   picture no longer breaks the list. The files are not changed. In the shared toolkit, so
   mdview has it too.
7. Library sort options, and a file's age in place of its group name (D-307): the owner's go,
   2026-12-11; phase 3 of `docs/work-plan-2026-12.md`.
8. **To do** (the owner, 2026-12-09; not started): manual sort in the library, and basic library
   sync over WebDAV. Sync is new network use and needs a decision and a design first
   (`docs/work-plan-2026-12.md`, phase 3).

## Known to be wrong on `main`

- **A closed mdview is still missed** (D-101): closing it by hand leaves "Stop the preview" in
  mdedit after its window has the focus again (tried with 1.0.4, which sends no `?closed`), so
  D-097's focus check does not hold. D-102 and D-105 change this (merged, not tried): three
  rechecks, a check kept to the end of a link's grace, and an ask at most once in two seconds.
  With 1.0.4 and a graceful close the old code found it in 1 s against the real exe, so the
  failing case was not reproduced; a tab closed in a viewer that keeps running cannot be told
  from 1.0.4 at all.
- A debug-profile `cargo test` failed `closed_stderr`: ICU4X prints a data warning with
  `eprintln!`, and the test closes stderr. Release builds (CI) were unaffected; debug has not been
  rechecked on the merged tree.
- **The 512-file limit.** Past 512 `.md` files in the library folder, those that sort last drop
  out; the foot says how many are shown but the rest cannot be listed. Flat notes count.
- Opening Settings during an AI review discards the result.
- **The scroll bar can cover the last line** when word wrap is off (the owner, 2026-12-07).
- Lines over 50,000 characters are coloured only up to there (D-315); a `//` comment's colour or
  a long string's can stop at a cut between two pieces of 10,000 characters.
- **Deleting a library file orphans its notes.** It removes the list, never a note, so the folder
  keeps every note unlisted, and splitting that document again writes nothing (every note reads
  "already there" and comes unticked). The question now says the notes are kept on disk; deleting
  itself is unchanged.
- **The move**: a crash between the library rewrites and the digest update gives a half-undo;
  folders emptied in a home outside the library stay.
- `the_preview_page_is_made_again_150_ms_after_a_tick` (the `--no-default-features` step of
  `preview-test.yml`, run by hand) failed on this PC at `7613c96` and, the toolkit session
  reports, at the pin before it. Not looked into; this PC's CPU faults make timing tests suspect.
- `runs*` shots draw the clock; `dialog-recent` includes the checkout path.

## Not checked by hand

The Windows installer; the Linux and macOS packages by hand; the hosted Mac self-update test
(deferred, D-288); the real AppImage updater check; Linux blur and image paste; Hub reading a live
`hub.txt`.

## Known gaps, not planned unless they get in the way

A Linux trash entry gets no deletion date (D-092); a note missing on disk is marked at the next
re-read; the notes pane has no sort or filter; side-by-side has no scrollbar; no access keys in
the line-ending and encoding menus; no function list for Vue or Svelte; column selection pads
short lines on typing only; no compare arrows with wrap on; the Markdown menu needs more than
800 px. Split by AI has no progress row with Cancel and no headings per source; the Recycle Bin
cannot restore an original (D-071).

## Pins, branches, worktrees

- Shared crates and embedded preview: `ce0a195` (D-314), the toolkit's main of 2026-12-11 after
  #349 (frosted menus), #358 (long-line colours) and #359 (cargo builds told from installs);
  `0251158` (D-310) before it; 1.7.1 shipped on `7613c96` (D-304), 1.7.0 on `e7342ff`. Of the
  toolkit's new pieces only the long-line colours are taken (D-315); the rest wait for phase 1,
  item 2. The 1.0.6 updater test pin `49de4ec` stays.
  On Linux, mdedit finds a co-installed viewer off `PATH` (D-286). winit `62fa727`,
  softbuffer `dd18fec`.
- Branches: `main`; `f/1.6.2` (merged into main at b02ff89, local only); `f/shared-48eedb8` (merged into main at 472c53b, local
  only); `f/renderer` (merged into main at 130f5de; still on origin); the unmerged
  `mock/*` drawings; `archive/doc-reorg-draft`, `spike/v-resizer`; GitHub's `spike/frosted-window`
  and `chore/dependabot`. Kept as found, unpushed: shared `archive/settings-draft-uncommitted`,
  Hub's `wip/install-uncommitted`.
- Branches merged by #17 and #18, kept on origin: `f/task-names`, `f/parts-run`; local only:
  `f/parts-review`, `f/parts-window`.
- Worktrees: `main`;
  `hub-wt\app-prs2\mdedit` (hub/notes-file); fifteen detached worker worktrees under
  `%TEMP%\opencode\`, left from earlier sessions and not removed.
