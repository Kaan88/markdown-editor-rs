# The work plan, December 2026

The owner (2026-12-07): "make a plan to do everything". Everything means each to-do and known
fault in `docs/STATE.md` on that day. The design of the AI items is in
`docs/ai-tasks-next-plan.md`; this file only orders the work and says what ships when. A release
is cut only on the owner's word. The owner (2026-12-07): no release between phases; all five
phases (0 to 5) ship together as one complete 1.8.0, and mdview ships beside it as 1.4.0
(the owner, 2026-12-11), both on the owner's word. Not started until the owner says.

How every change is done (the owner, 2026-12-07): one Claude builder on its own branch and
worktree (Sonnet for a clear change, Opus only for tricky logic); Fable (the worker `cc-fable`) reviews the diff
read-only; the same builder fixes what it finds, with a second review only after a
high-severity finding; then it is merged. No workflows, GPT or other workers unless the owner
asks. Every change has a test per behaviour that fails with its fix
undone, shots in both themes for every new visible state, and budgets measured before and after.
Builds run with `--no-session` and a scratch `MDEDIT_SETTINGS`; windows open behind.

The owner's answers of 2026-12-11, so the phases run without stopping:
- **Looks**: the owner looks at every new visible state once, at the end, before 1.8.0. Each
  shot (both themes) is collected as it is made, in the list at the foot of this file; what is
  turned down then is fixed then. (Rule 6 still holds: nothing is approved by a shot alone.)
- **Crates**: a new crate adding at most about 5 packages to `Cargo.lock` and 200 KB to the
  exe, with nothing on the launch path, goes in and is listed at the phase's end; a bigger one
  is asked about while other work goes on.
- **Other repositories**: toolkit and mdview pull requests are reviewed by Fable, merged by
  this session on green CI (additive toolkit changes, never a force-push), and the pins moved.
- **The real AI run** (phase 1, item 7) uses a copy of `selfhosted-wiki` in a scratch folder,
  a scratch settings file and the owner's key from the credential store; one or two runs.
- **Budgets**: a change that breaks one is not merged; the phase goes on with the rest and the
  owner is told.

## Phase 0: the outside audit's patches (about 1.5 days)

From z.ai's audit of 2026-12-11 (the report and its three patches were given by the owner; they
were checked against `main` that day). The owner: defer the big findings unless a patch is ready;
signing will never be done (D-305). The patches apply cleanly but were never compiled; each is
taken as a starting point, finished, tested and reviewed like any other change.

1. **The AI base URL (S-06)**, `fixes-editor.patch`, `bins/mdedit-ai/src/api.rs`: `https://`
   always, `http://` only to this computer. Its `check_base` refuses `http://localhost:11434`
   (it compares the host with its port to `localhost`): fix that, and test localhost with and
   without a port, `127.0.0.1`, `[::1]:port`, an `http://` host elsewhere, `localhost.` lookalikes
   and a `user@host` address.
2. **Pasted screenshots out of `/tmp` (S-02)**, same patch, `notes_task.rs` and
   `app/notes_run.rs`: the folder moves beside `MDEDIT_SETTINGS` or into the data folder, made
   for the user alone (0700 on Unix). Only Linux had the hole (the temporary folder is the
   user's own on Windows and macOS). Test the place and, on Unix, the mode.
3. **The same for mdview's print copies**, `fixes-viewer.patch`, `export.rs`, on mdview's
   current `main` (the patch is against `d3be860`).
4. **A dependency advisory check in CI (S-03)**, in all three repositories: the patches' `audit`
   job, with `cargo-audit` pinned to a version, plus a weekly schedule. The toolkit's goes to it
   as a pull request.
5. **Actions pinned to commits (S-04)**: every `uses:` at a full commit SHA, Dependabot to move
   them, `rust-toolchain@master` replaced. No patch; small.
6. **The docs (C-01, R-02)**: the README's version, the 64 MiB limit on crash copies and the
   input methods; `CODE.md`'s version and mdview's pin; mdview's README version. The comment
   above `panic = "abort"` in `Cargo.toml` says nothing catches a panic: the shared picture
   decoder does, but not under `abort`; say so.
7. **A notice when a document is too big for a crash copy (C-01)**: a line in the status bar
   (or the document's bar) while it is changed and over 64 MiB. New visible state: shots in both
   themes.

Deferred, no patch: fuzz targets; mdview's load off the interface thread (P-01); `panic =
"abort"` against `unwind` (C-02: the owner does not know; the advice is to keep `abort` until a
preview picture is seen to end the editor, since `unwind` costs about 0.3 ms a keystroke and
3 MB); shared HMAC and SHA-256 crates (S-05); moving `chrome.rs` and `panes.rs` to the toolkit
(A-01); coverage and a performance gate in CI. Never: signing the manifest or the binaries
(S-01, R-01; D-305).

## Phase 1: the toolkit, and fixes (about 10 days, mdview's half included)

1. Move the toolkit pin to its newest `main`: 765 commits past `7613c96` on 2026-12-07 (main
   `1d01634`), with the list-item fix #142, security, tray and updater fixes. Read every commit
   for deprecations and act on each; drop the second pin `49de4ec` (`mdshared-app-106`,
   `bins/mdedit/Cargo.toml:78`) if nothing still needs it. Both apps' shots before and after.
   Then the dependabot bump of `sha2` (#19), after the pin, on its own.
2. **Adopt the toolkit pieces** listed in `docs/toolkit-suggestions-2026-12.md` (PR #25, merged),
   one commit each, each with its test or shot:
   - small: the menu heading row ("The Preview button opens") and danger rows (the three
     delete items); undo in the find, replace, go-to and instruction boxes; the API key's
     wiping, with an own wipe of `key_draft` and its clones.
   - medium: the AI bar as an `InfoBar`; the toolkit's toast stack; the menu key and
     Shift+F10 open the text and tab menus; shortcut tooltips (`tip_shortcut`); `BarPointer`
     for the main window's bars and the six card lists; the updater's `Guarded` (Windows).
   - the macOS `exchange-required` update policy: the owner (2026-12-07) said yes, an update
     that cannot swap the app in one step fails rather than leave no app between two renames.
     A decision entry records it.
   - the prompt history's list may move to the toolkit menu now that it has heading rows; the
     two-link foot is still missing there (a toolkit roadmap row).
   - **frosted menus** (the owner, 2026-12-11): once toolkit PR #349 (`menu::Glass`,
     `gfx::Blurred`; a draft on 2026-12-11, based on `port/integration`, not on `main`) is on the
     toolkit's `main`, the text, tab and library context menus and the menu bar opt in with
     `look.glass = Some(Glass::DEFAULT)`, and the menu bar joins its open menu as a tab
     (`MenuStrip::joined(true)`; the owner, 2026-12-11: yes). The Barbican session says when
     #349 is on `main`. Cost measured: the blur is taken once per menu opening, so measure the frame
     that opens a menu against the scroll-frame budget. If #349 has not landed when phase 1
     ends, this moves to the phase where it does.
   - **Runs undo will refuse, marked beforehand** (Fable's review of the pin move, PR #32): on
     toolkit `0251158` undo trusts only records signed by this account on this computer
     (D-310), and the owner learns that an older or another PC's run will not undo only on
     pressing Undo. "AI runs…" marks such a run in its list, from `mdshared_app::runs::standing`
     (`Standing::{Signed, Unsigned, Refused}`, `#[non_exhaustive]`; it reads no file) and, for an
     unsigned run, whether everything it puts back lies inside the library; a move without a
     signature is never undone. A test and shots in both themes.
3. **The scroll bar covers the last line** with word wrap off: the last line scrolls clear of the
   bar.
4. **A long line loses its colours**: find where highlighting stops (a span cap, or a cut in
   wrapped rows) and colour the whole line within the keystroke budget.
5. **Settings during an AI review discards the result**: find the cause, keep the review.
6. Prompt history (#24): Fable review, the owner's look at its shots, then merge.
7. File its parts on a copy of the owner's wiki (`selfhosted-wiki`): the catalog is filed item
   by item.
8. Shots, measurements against 1.7.1, release notes for 1.8.0. No tag.

9. **mdview's half of phase 1** (the owner, 2026-12-11: "All, ship as 1.4.0"; about 3 days):
   move mdview (`..\mv`, `Kaan88/markdown-viewer-rs`) to the same toolkit `main`, reading the
   commits for deprecations as above; adopt the same pieces where mdview has the place for
   them: frosted menus and the joined menu bar (once #349 lands), `BarPointer` for its scroll
   bars, the toast stack, the updater's `Guarded` (Windows) and the macOS
   `exchange-required` policy. The toolkit-suggestions survey covered mdedit only, so a short
   survey of mdview's code comes first. mdview's `tests/shots.sh` before and after; its
   budgets measured against 1.3.0. Its own STATE/HANDOFF and release notes for 1.4.0.

## Phase 2: small AI-task gains (about 3 days)

1. Example prompts where a task has no saved prompt (the drafted five per task, shown first).
2. "Put in…" on a part: send it to another note than the AI chose.
3. A link from a task's report to the next task.

## Phase 3: pictures and the library, in the toolkit first (about 18.5 days)

1. **Pictures in lists**: the preview caps a picture inside a list item at the text width (or
   400 px) and shows it whole on a click. Files unchanged. Both apps.
2. **Library sort options** (the owner's go, 2026-12-11): name, last changed, last opened,
   created, and manual (item 4); kept per library. Both apps.
3. **The group name beside each library item** (the owner's go, 2026-12-11; D-307): inside a
   group it gives way to how long ago the file changed ("2 h", "3 d"); search results, where
   groups mix, keep the group name.

4. **Manual sort** (the owner, 2026-12-09): a "Manual" choice among the
   sort options; items and groups are dragged into place and the order is kept in the library
   list itself, so it travels with the folder. Both apps.
5. ~~Library sync over WebDAV~~: not built (D-319; the owner, 2026-12-11: pointing the library
   folder at a synced folder does the same). `docs/sync-plan.md` stays as a record.

6. **mdview loads a document off its interface thread** (audit P-01; the owner, 2026-12-11;
   about 2.5 days): `Workspace::load` (`bins/mdv-app/src/workspace.rs`) reads and parses on a
   worker, as mdedit's `run_load` does; the tab shows at once and the document arrives; the
   file-changed reload too. A test that a slow read leaves the window answering.

Each toolkit change is additive (the apps opt in), with both apps' shots before and after, then
the pin moved in each app. mdview 1.4.0 ships beside mdedit 1.8.0.

## Phase 4: File its parts makes new notes (about 10.5 days; the owner's go, 2026-12-11)

As `docs/ai-tasks-next-plan.md` lays it out: a part may name a new note (a title only, shown,
renamable, untickable); it runs with no note ticked; parts with one title share a note; a taken
name is refused on its row; undo deletes what it made. A decision entry extends D-293.

Settled: an unticked new note's lines stay in the source (D-308). Kept: the 200-part cap, and a
taken name refused on its row (Fable's advice, the plan's questions 3 and 4).

## Phase 5: the rest of the plan (about 6 days)

1. "Keep it in the source too", per part.
2. Edit each asks for the next file while one is reviewed.
3. File them names a copy from its title.
4. File them marks files with the same bytes.

Then 1.8.0, all phases in one release, and mdview 1.4.0 beside it: the full check, shots and
measurements of each against its last release (1.7.1, 1.3.0), and both tags on the owner's word.

## Not in this plan

Whether the editor's "Rewrite with instruction…" shares Edit each's history (later, per the
plan's question 8). STATE is past 150 lines: its history is trimmed when phase 1 lands.

## Shots for the owner's look before 1.8.0

Each new visible state, its shot names (light and dark) and the phase, added as it is made.

| Phase | What | Shots |
|---|---|---|
| 1 | "AI runs…" marks the runs undo will refuse (another account's signature, unsigned and outside the library, unsigned inside it) | `runs-standing`, `runs-standing-dark` |
| 2 | The examples a task shows with no saved prompt: five, one under the pointer, one clicked into the box, and the 520 px window with three | `task-examples`, `task-examples-hover`, `task-examples-filled`, `task-examples-520` (each also `-dark`) |
| 2 | The report of Write them up with "File its parts from this note…" beside Undo this run, wide and at 760 px | `task-notes-report`, `task-notes-report-760` (each also `-dark`) |
| 2 | That report's link refused: the note was taken out of the library since, and the toast says so (review of #47) | `task-notes-report-gone` (also `-dark`) |
| 4 | File its parts with no note ticked: the button and the list's heading say every part goes to a new note | `task-parts-new`, `task-parts-new-520` (each also `-dark`) |
| 4 | The card with new notes: a new note selected (its whole text, the title marked), a name the folder has refused on its row, a new note unticked (its lines stay), F2 renaming one, a rename to a taken name refused, and the 520 px form | `parts-review-new`, `parts-review-new-clash`, `parts-review-new-off`, `parts-review-new-rename`, `parts-review-new-taken`, `parts-review-new-520` (each `-light` and `-dark`) |
| 4 | The report with the new notes made, the undo question naming them, and the undo's result, wide and at 520 px | `parts-report-new`, `parts-undo-new`, `parts-undone-new` (each also `-520`, each `-light` and `-dark`) |
| 4 | Undo warns about permanent removal and possible later ownership, refuses a held note with unsaved changes, and reports a record lost during confirmation | `parts-undo-permanent-new`, `parts-undo-unread-later-new`, `parts-undo-dirty-held-new`, `parts-undo-lost-record-new` (each `-light` and `-dark`) |
| 4 | Links written before their record could be updated | `parts-report-link-record-failed-new-light`, `parts-report-link-record-failed-new-dark` |
| 4 | The undo report with a Recycle Bin refusal and a record-update failure | `parts-undone-record-failed-new-light`, `parts-undone-record-failed-new-dark` |
| 3 | The library's sort menu open (the button left of the Notes head's +, Manual ticked) | `library-sort-menu` (also `-dark`) |
| 3 | The pane in each sort, each note's age at its right where its folder was (D-327) | `library-sort-name`, `library-sort-changed`, `library-sort-opened`, `library-sort-created`, `library-sort-manual` (each also `-dark`) |
| 3 | The manual sort: a note held between two rows (the accent line), a group held above another | `library-manual-drag`, `library-group-drag` (each also `-dark`) |
| 3 | The "Notes library" list searched: each note's group in its hint | `library-search` (also `-dark`) |
| 3 | The notes head at the narrowest pane (160 px): the sort and the + beside the icon switches, none over another (review of #53, F26) | `library-head-160` (also `-dark`) |
| 5 | Stop on Edit each with the next file asked for ahead: the window says that file was not written (D-326), wide and at 520 px | `task-edit-stopped-ahead`, `task-edit-stopped-ahead-520` (each also `-dark`) |
| 5 | Edit each's run done with its files while one added during it waits for the next press (review of #54, 1), wide and at 520 px | `task-edit-added-wait`, `task-edit-added-wait-520` (each also `-dark`) |
| 5 | The AI changed nothing in a file changed on disk since it was sent: the run stops at it (review of #54, 3), wide and at 520 px | `task-edit-changed-since-sent`, `task-edit-changed-since-sent-520` (each also `-dark`) |
| 5 | File them's rows say "the same as …" for files of the same bytes, wide and at 520 px | `task-files-same`, `task-files-same-520` (each also `-dark`) |
| 3 | The preview with a 1600 x 900 screenshot under a bullet drawn 400 px wide, and the same picture opened whole by a click (D-345) | `preview-list-picture-light`, `preview-list-picture-dark`, `preview-picture-open-light`, `preview-picture-open-dark` |
| 3 | A refusal to save a note's last-opened time, visible after dismissing a preview picture on close | `library-open-log-refused`, `library-open-log-refused-picture` (each `-light` and `-dark`) |
| 4 | Cross-group drop refused because the rewritten link would change the target | `library-move-target-refused` (each `-light` and `-dark`) |
| 4 | Add open file identifies a group already above the size limit or one the added link would push above it | `library-add-group-too-large`, `library-add-link-too-large` (each `-light` and `-dark`) |
| 4 | A Markdown note from a file refuses an oversized group before asking the AI | `library-note-group-too-large` (each `-light` and `-dark`) |
| 4 | Undo asks again and names the permanent removal after the Recycle Bin disappears | `parts-undo-bin-changed-new` (each `-light` and `-dark`) |
| 4 | A long permanent-removal question scrolls and shows the folders of identically named notes | `runs-undo-many-permanent` (each `-light` and `-dark`) |
| 4 | An interrupted undo reports the steps to check and asks before clearing its recovery marker | `parts-undo-recovery-new` (each `-light` and `-dark`) |
| 4 | Partial undo shows the group whose link receipt failed, the notes kept, and how to finish | `parts-undo-unverified-new` (each `-light` and `-dark`) |
| 5 | File them names a copy from its title: each copy's name on its row (a PDF keeps `.pdf`, a title of punctuation keeps its own name), two names refused (the folder has one, an earlier row takes the other), F2's field open on the refused row, and the typed words kept with the name following, wide and at 520 px | `task-files-names`, `task-files-names-taken`, `task-files-names-edit`, `task-files-names-renamed` (each also `-520`, each also `-dark`) |
| 5 | File them asks for another look when a row can now join a Move, refuses an overlong path, and stops when a named copy would become a link | `task-files-names-changed`, `task-files-names-long-path`, `task-files-names-copy-stopped` (each also `-520` and `-dark`) |
| 5 | F2 on a row with no title, a long title fitted to its clickable area, and the name of a copy filed with another row | `task-files-names-untitled-edit`, `task-files-names-wide-title`, `task-files-names-with` (each also `-520` and `-dark`) |
| 2 | "Put in…" on a part of File its parts: the row menu, the list of places, the title field of "New note…", a name refused there, the card after a move, and the list and the move at 520 px | `parts-review-new-put-menu`, `parts-review-new-put-list`, `parts-review-new-put-field`, `parts-review-new-put-taken`, `parts-review-new-put-moved`, `parts-review-new-put-list-520`, `parts-review-new-put-moved-520` (each `-light` and `-dark`) |
| 2 | "Put in…" shows folders for matching filenames, counts the remaining over-limit part, and credits a hand-named title to the owner | `parts-review-new-put-list-duplicates`, `parts-review-new-put-limit`, `parts-review-put-named` (each `-light` and `-dark`) |
| 5 | File its parts shows a kept row, its menu to set or clear the mark, and the mixed report identifying kept source lines per note | `parts-review-keep`, `parts-review-keep-menu-off`, `parts-review-keep-menu`, `parts-report-keep-new` (each also `-520`, each in light and dark) |
| Gap review | Preview waiting for another tab's first frame | `preview-switch-waiting-light`, `preview-switch-waiting-dark` |
| Gap review | History unavailable or too large, busy rewrite and checkpoint warning | `task-history-unreadable`, `task-history-too-large`, `edit-rewrite-busy`, `edit-checkpoint-warning` (each also `-dark`) |
| Gap review | Refused AI base URL and redirect, and a loopback server unavailable | `ai-base-url-refused`, `ai-redirect-refused`, `settings-ai-loopback-unavailable` (each also `-dark`) |
| Gap review | Joined menu at fractional scale | `menu-main-joined-125`, `menu-main-joined-150` (each also `-dark`) |
| Gap review | Filing guards, an incomplete cross-group move, a close checkpoint warning and a changed recovery marker | `parts-review-whitespace-match`, `parts-report-copy-source-changed`, `library-move-partial`, `edit-close-checkpoint-warning`, `undo-recovery-changed` (each also `-dark`) |
| Gap review | Delete keeps the file when another group cannot be read in full | `library-delete-scan-refused-light`, `library-delete-scan-refused-dark` |
| Release gate | Changed group file requires a fresh delete confirmation. The dialog explains what happens to its listings. | `library-delete-replaced-light`, `library-delete-replaced-dark` |
| Release gate | The pane counts groups over 512, and Split explains why it cannot write. | `library-group-limit-light`, `library-group-limit-dark`, `plan-split-group-limit`, `plan-split-group-limit-dark` |
| Release gate | A new split group selects existing notes for relinking. | `plan-split-relink`, `plan-split-relink-dark` |
| Release gate | Move keeps its card open when the proposed carried files change. | `move-ownership-changed`, `move-ownership-changed-dark` |
| Release review | AI service shows that engine shutdown is in progress. | `settings-ai-stopping`, `settings-ai-stopping-dark` |
| Release review | AI service reports that shutdown could not be confirmed. | `settings-ai-shutdown-failed`, `settings-ai-shutdown-failed-dark` |
| Release review | Split reports that its worker is writing the approved notes. | `plan-split-writing`, `plan-split-writing-dark` |
| Release review | Split reports a skipped activity log and a source kept after its listing changed. | `plan-split-verification-report`, `plan-split-verification-report-dark` |
| Release review | The Move report names a picture kept when verification reached its work limit. | `move-picture-check-limit`, `move-picture-check-limit-dark` |
| Release review | AI runs shows Finish working in the background. | `runs-finishing`, `runs-finishing-dark` |
| Release review | AI runs checks which files Undo can remove before asking for consent and shows progress after confirmation. | `runs-checking-undo`, `runs-checking-undo-dark`, `runs-undoing`, `runs-undoing-dark` |
| Release review | Split reports that the first note changed before it could be opened. | `plan-split-open-skipped`, `plan-split-open-skipped-dark` |
| Release review | Move leaves the selection on the card when Apply exceeds its verification allowance. | `move-apply-check-limit`, `move-apply-check-limit-dark` |
| Release review | Split disables Write while its worker checks candidate names and the destination. | `plan-split-checking`, `plan-split-checking-dark` |
| Release review | The Move card and report explain that the scan hit its size limit and pictures stay where they are with their links updated. | `move-picture-size-limit`, `move-picture-size-limit-dark`, `move-picture-size-report`, `move-picture-size-report-dark` |
| Release review | The AI bar reports an unconfirmed provider termination. | `ai-provider-termination`, `ai-provider-termination-dark` |
| Release review | Move keeps the card open after a change to a group listing or selected note. | `move-listing-changed`, `move-listing-changed-dark` |
| Release review | Move preserves the selection and disables the buttons while the worker checks and commits. | `move-checking`, `move-checking-dark`, `move-writing`, `move-writing-dark` |
| Release review | Unix reports the path of the recoverable group file and explains it stays there until removed. | `library-delete-recovered-light`, `library-delete-recovered-dark` |
| Release review | A clipboard image that cannot be converted or whose editing target changed reports the reason. | `paste-image-convert-*`, `paste-image-position-*`, `paste-image-task-*` |
| Release review | Delete explains where a group can be recovered on Unix, or refuses when the checked listing changed. | `library-delete-recovered`, `library-delete-listing-changed` (each `-light` and `-dark`) |
| Release review | Split Undo names the group file it will permanently remove. File its parts reports the write in progress. | `runs-undo-group`, `parts-filing` (both themes) |
| Release review | Exit waits for pending instruction changes. | `history-exit-pending` (both themes) |
| Release review | File them is adding the approved files on its worker. | `task-files-adding` (both themes) |
| Release review | Exit is available again after an instruction file lock times out. | `history-exit-locked` (both themes) |
| Release review | A stalled instruction save offers waiting or another Close. | `history-exit-stalled` (both themes) |
| Release review | Files dropped during File them publication are left out and reported. | `task-files-drop-during-write` (both themes) |
| Release review | Folder import publishes the approved files in the background. | `import-adding` (both themes) |
| Release review | Replace All shows its report and Undo replace after clearing the search. | `replace-files-report`, `replace-files-report-dark` |
| Release review | Opening a result from a changed file explains why no match was selected. | `result-changed-on-open` (both themes) |
| Toolkit pin | Move reports a busy library in English and Turkish, including at 520 px. Legacy Undo asks for a return folder and reviews the return paths, exact edits and notes kept to preserve links. | `move-library-busy`, `move-library-busy-narrow`, `move-legacy-return-folder`, `move-legacy-review-kept`, `move-legacy-review-edits` (both themes) |
