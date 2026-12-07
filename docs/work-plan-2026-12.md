# The work plan, December 2026

The owner (2026-12-07): "make a plan to do everything". Everything means each to-do and known
fault in `docs/STATE.md` on that day. The design of the AI items is in
`docs/ai-tasks-next-plan.md`; this file only orders the work and says what ships when. A release
is cut only on the owner's word. The owner (2026-12-07): no release between phases; all five
phases ship together as one complete 1.8.0. Not started until the owner says.

How every phase is done: in its own branch and worktree, built by Claude (this session or Opus
subagents), reviewed by an Opus reviewer, with a test per behaviour that fails with its fix
undone, shots in both themes for every new visible state, and budgets measured before and after.
Builds run with `--no-session` and a scratch `MDEDIT_SETTINGS`; windows open behind.

## Phase 1: fixes (about 3 days)

1. Move the toolkit pin to its newest `main` (the list-item fix #142, the security and tray
   fixes); act on every deprecation since `7613c96`.
2. **The scroll bar covers the last line** with word wrap off: the last line scrolls clear of the
   bar.
3. **A long line loses its colours**: find where highlighting stops (a span cap, or a cut in
   wrapped rows) and colour the whole line within the keystroke budget.
4. **Settings during an AI review discards the result**: find the cause, keep the review.
5. Prompt history (#24): Opus review, the owner's look at its shots, then merge.
6. File its parts on a copy of the owner's wiki (`selfhosted-wiki`): the catalog is filed item
   by item.
7. Shots, measurements against 1.7.1, release notes for 1.8.0. No tag.

## Phase 2: small AI-task gains (about 3 days)

1. Example prompts where a task has no saved prompt (the drafted five per task, shown first).
2. "Put in…" on a part: send it to another note than the AI chose.
3. A link from a task's report to the next task.

## Phase 3: pictures and the library, in the toolkit first (about 4 days)

1. **Pictures in lists**: the preview caps a picture inside a list item at the text width (or
   400 px) and shows it whole on a click. Files unchanged. Both apps.
2. **Library sort options** (needs the owner's go): name, last changed, last opened, created;
   kept per library. Both apps.
3. **The group name beside each library item** (needs the owner's go): removed inside a group;
   in search results, where groups mix, it stays. Proposed in its place: how long ago the file
   changed.

Each toolkit change is additive (the apps opt in), with both apps' shots before and after, then
the pin moved in each app. mdview's release with it is the owner's call, with 1.8.0.

## Phase 4: File its parts makes new notes (about 10.5 days, needs the owner's go)

As `docs/ai-tasks-next-plan.md` lays it out: a part may name a new note (a title only, shown,
renamable, untickable); it runs with no note ticked; parts with one title share a note; a taken
name is refused on its row; undo deletes what it made. A decision entry extends D-293.

Open before it starts:
- When a new note is unticked, do its lines stay in the source (Fable's advice) or go to an
  "unsorted" note? The plan assumes they stay, unless the owner says otherwise.
- Keep the 200-part cap (assumed yes).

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
