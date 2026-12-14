# State of the work

Last updated 2026-12-14 after the 1.8.0 release.

## Released

- **mdedit 1.8.0**, 2026-12-14, tag `v1.8.0` at `81a70ea`, toolkit `6f5532b2`
  (markdown-shared-rs #387). Release notes: `docs/release-notes/1.8.0.md`; checks and run IDs:
  `docs/release-log.md`. Released beside mdview 1.4.0 on the same toolkit pin.
- Before it: 1.7.1 (toolkit `7613c96`), 1.7.0 (`f405725`), and earlier releases; the tags
  and `docs/release-notes/` have each. The shared crates are pinned by commit; Hub is its own app.
- After 1.8.0, fix its recorded known issues in mdedit STATE, mdview HANDOFF, and the toolkit's Known limits in `docs/features/release-library-run-writes.md`.

## On main, not released

Nothing after the 1.8.0 tag.

## Not verified

- The installer on Windows, an installed copy updating itself, and the Mac and Linux files on
  a desktop. Nothing of 1.8.0 has been checked by hand in a real window.
- First frame on a quiet machine: phase 0 and 1 figures were taken on a busy machine (about
  120 to 130 ms, the same on `main` and the branches; about 80 ms on a quieter one).
- Unix FIFO handling and native macOS Control-click delivery and exclusive renames on Linux and
  macOS still need their platforms. The real AI run on a copy of the owner's wiki is not done.
- Older: the 1.6.x motion and palette changes by hand; the hosted Mac self-update test (D-288);
  the real AppImage updater; Linux launch and idle costs.

## Waiting for the owner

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

These findings cover 1.8.0 and `main`. D-399 narrows D-397 for this release.

- Hovering a frosted menu row can show a thin horizontal line along its bottom, including on
  saved prompts in AI edit. The shared menu draws a black-and-white cue when the hover fill has
  low contrast.

- On macOS, stopping an AI engine wrapper can intermittently return EPERM ("Operation not
  permitted") from the process-group stop in `bins/process_tree.rs` `Tree::end`. Seen in
  `process_tree::stopping_a_wrapper_confirms_its_descendant_is_gone`, PR-run job 151357343319.
  Cancelling or timing out a command-line provider run can end with an error instead of a clean
  cancel; nothing is lost.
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
