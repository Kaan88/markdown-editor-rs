# The work plan, December 2026

The owner (2026-12-07): "make a plan to do everything". Everything means each to-do and known
fault in `docs/STATE.md` on that day. The design of the AI items is in
`docs/ai-tasks-next-plan.md`; this file only orders the work and says what ships when. A release
is cut only on the owner's word. The owner (2026-12-07): no release between phases; all five
phases (0 to 5) ship together as one complete 1.8.0. Not started until the owner says.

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

## Phase 1: the toolkit, and fixes (about 7 days)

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
3. **The scroll bar covers the last line** with word wrap off: the last line scrolls clear of the
   bar.
4. **A long line loses its colours**: find where highlighting stops (a span cap, or a cut in
   wrapped rows) and colour the whole line within the keystroke budget.
5. **Settings during an AI review discards the result**: find the cause, keep the review.
6. Prompt history (#24): Fable review, the owner's look at its shots, then merge.
7. File its parts on a copy of the owner's wiki (`selfhosted-wiki`): the catalog is filed item
   by item.
8. Shots, measurements against 1.7.1, release notes for 1.8.0. No tag.

## Phase 2: small AI-task gains (about 3 days)

1. Example prompts where a task has no saved prompt (the drafted five per task, shown first).
2. "Put in…" on a part: send it to another note than the AI chose.
3. A link from a task's report to the next task.

## Phase 3: pictures and the library, in the toolkit first (about 12 days)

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
5. **Basic library sync over WebDAV** (the owner, 2026-12-09: "nothing too complicated"). The
   third allowed network use, off by default, to one server the owner names (D-306). A design
   pass first (Fable, with mockups and risks); **the one stop in the plan**: the owner looks at
   that design before sync is built. Other work goes on meanwhile. The design starts from:
   - what: the library folder only (notes, pictures, the library list), two ways, by hand
     ("Sync now") and when the app opens and closes, never on a timer by default;
   - how: compare by ETag and modified time with a small record of the last sync beside the
     library; a file changed on both sides keeps both copies (`name (conflict 2026-12-09).md`)
     and says so, never merges, never deletes on one side's word alone (a delete waits for the
     next sync to confirm);
   - where: the network request in a separate process or thread off the launch path, like
     `mdedit-ai`; the password kept in the system's credential store, never in settings.ini;
   - what it costs: an HTTP client is already in the updater and the engine; a WebDAV layer is
     a few hundred lines (PROPFIND, GET, PUT, DELETE, MKCOL), priced under rule 7 if it needs a
     crate. Shared first: mdview reads the same library.
   About 6 to 8 days, by the design pass.

Each toolkit change is additive (the apps opt in), with both apps' shots before and after, then
the pin moved in each app. mdview's release with it is the owner's call, with 1.8.0.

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

Then 1.8.0, all five phases in one release: the full check, shots, measurements against 1.7.1,
and the tag on the owner's word.

## Not in this plan

Whether the editor's "Rewrite with instruction…" shares Edit each's history (later, per the
plan's question 8). STATE is past 150 lines: its history is trimmed when phase 1 lands.

## Shots for the owner's look before 1.8.0

Each new visible state, its shot names (light and dark) and the phase, added as it is made.

| Phase | What | Shots |
|---|---|---|
