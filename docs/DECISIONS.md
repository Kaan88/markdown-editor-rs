# Decisions

What has been decided about mdedit: what it is, what it will and will not do, and how the work
is done. How a part is *built* is in `docs/DESIGN.md`; this file is for the choices that someone
could otherwise make again, differently, without knowing.

**The rules of this file.**

- It is appended to, never edited. An entry's text does not change after it is written.
- A decision that changes gets a **new entry** that says which one it replaces. The only thing
  ever added to an old entry is one line: "Replaced by D-0xx".
- Numbers are never reused.
- Every entry has the date, the decision, why, what would overturn it, and where it came from.
- "Waiting" means it was taken on the owner's behalf and the owner has not said yes. When they
  answer, add a line with the date ("Confirmed", or "Replaced by D-0xx"). Until then it is the
  default, and it is built on.
- Before deciding anything, search this file. If it is here, follow it or bring it to the owner.

Sources are named as they are after the reorganisation of 2026-11-21: the old plan is
`docs/archive/PLAN-2026-11-12-to-2026-11-20.md`, the old handoff is
`docs/archive/HANDOFF-2026-11-13-to-2026-11-21.md`, the library redesign is
`docs/archive/library-redesign.md`.

## By subject

| Subject | Entries |
|---|---|
| What the app is and is not | D-001, D-002, D-003, D-004, D-012, D-013, D-017 |
| Speed, size, the build | D-001, D-005, D-008, D-009 |
| The network and the AI | D-007, D-015, D-023, D-030, D-032 to D-035, D-049, D-052, D-055 |
| The shared crates and mdview | D-006, D-019, D-020, D-054, D-056 |
| Releases | D-014, D-016 |
| The notes library | D-018, D-021, D-022, D-024 to D-031, D-036 to D-046, D-050, D-051 |
| The review of changes | D-047, D-048, D-053, D-059 |
| Left out on purpose | D-003, D-010, D-013, D-026, D-057 |
| The look of the window | D-011 |
| These documents | D-058 |

---

## D-001 · 2026-11-12 · Speed comes first

**Decision.** A feature goes in only if first frame, keystroke time, scroll frame, memory and
idle CPU stay within the budgets of `docs/PLAN.md`, measured before and after.
**Why.** The owner: "as long as the app remains just as fast to open and work, implement useful
features from Notepad++."
**Overturned by.** The owner.
**From.** The old plan, "State (2026-11-13)".

## D-002 · 2026-11-12 · Its own program, drawn by hand

**Decision.** `mdedit` is a separate binary, not a mode of mdview. Pure Rust, no webview, no
toolkit: winit for the window and input, softbuffer for the pixels, every control drawn by hand.
It opens any text file. It looks and behaves like the viewer.
**Why.** The owner wanted "an editor as fast and pleasant as the viewer: a Notepad alternative
with syntax highlighting" (the viewer's plan, 2026-11-11).
**Overturned by.** The owner.
**From.** The old plan, "What it is".

## D-003 · 2026-11-12 · Not an IDE

**Decision.** No language servers, no build or debug, no plugins, no terminal.
**Why.** It is a light editor; each of those is a different program.
**Overturned by.** The owner. (Word completion from the open files was added in 0.6.0 and is not
a step towards this.)
**From.** The old plan, "What it is not".

## D-004 · 2026-11-12 · Not a WYSIWYG Markdown editor

**Decision.** Markdown is edited as text; the rendered page is the viewer's job.
**Why.** Typing into rendered text needs a second editor core.
**Overturned by.** Amended by D-017, which adds visual editing one block at a time and keeps the
rest.
**From.** The old plan, "What it is not".

## D-005 · 2026-11-13 · The buffer, long lines and highlighting, chosen by measurement

**Decision.** The buffer is `ropey`. Lines up to 4 KB are shaped whole, longer ones in visible
chunks of about 1 KB. Highlighting is syntect with a stored state every 16 lines, run in
time-boxed slices on a worker.
**Why.** Phase 0's spikes: a 100 MB file loads in about 75 ms, edits and lookups take
microseconds (`spikes/*/RESULTS.md`).
**Overturned by.** A measurement that says otherwise.
**From.** The old plan, "State (2026-11-13)".

## D-006 · 2026-11-13 · Shared first

**Decision.** Anything both applications could use is written in `markdown-shared-rs`, pushed,
and pinned; the application keeps only its own names and settings.
**Why.** The owner: "whatever can be shared will start shared. no need for duplicate work."
**Overturned by.** The owner.
**From.** The old handoff, "2. The user's rules".

## D-007 · 2026-11-13 · It updates itself

**Decision.** mdedit looks for and installs its own updates the way mdview does, through the
shared updater, from a manifest on the latest GitHub release. One setting turns it off.
**Why.** The owner said to wire the shared updater in. This ended the plan's "no network use at
all".
**Overturned by.** The owner.
**From.** The old handoff, "5. Decisions the user has not confirmed", item 8; the old plan, "What
it is not".

## D-008 · 2026-11-14 · The exe size is not a gate

**Decision.** The size is reported with each release, and only a sudden large jump needs
explaining. The gates are, in order: launch time, then keystroke, scroll, memory and idle CPU.
**Why.** The owner, 2026-11-14.
**Overturned by.** The owner.
**From.** The old plan, "State (2026-11-13)".

## D-009 · 2026-11-15 · The release profile stays as it is

**Decision.** `panic = "abort"`, fat LTO, one codegen unit, and most crates compiled for size.
A panic on any thread therefore ends the program.
**Why.** Compared on Windows: a build with the editor compiled for speed was 8.76 MB against
6.48 MB and no faster to start or to type in.
**Overturned by.** A measurement that shows a speed gain worth the size.
**From.** The old plan, "State (2026-11-13)" and "Next release".

## D-010 · 2026-11-15 · Folding stays by indentation

**Decision.** No syntax-aware folding.
**Why.** Considered and not planned.
**Overturned by.** The owner.
**From.** The old plan, "Feature roadmap".

## D-011 · 2026-11-15 · A frosted window, behind the chrome only

**Decision.** The backdrop shows behind the title row, the tab strip, the Files pane and the
status strip. The text area stays opaque. There is a setting, and it includes "off". Every
surface keeps its flat colour as the fallback.
**Why.** Text is blended against a known colour and reads worse over a shifting backdrop; the
system does the blur, so the app pays nothing per frame.
**Overturned by.** The owner.
**From.** The old plan, "Later (owner request 2026-11-15)".

## D-012 · 2026-11-17 · Feature complete, in maintenance

**Decision.** Every roadmap is built. From here: fix bugs found in daily use; keep dependencies
current (Dependabot opens pull requests every Monday, `ci` runs on each, they are merged by hand
once it passes and the budgets are measured; the sister crates and the winit and softbuffer
forks are moved by hand). A new feature goes in only when the owner asks for it, under the same
rules as before.
**Why.** The owner agreed on 2026-11-17 that mdedit is feature complete.
**Overturned by.** The owner asking for a feature, one at a time. They have, three times since:
D-015, D-017, D-018.
**From.** The old plan, "Status".

## D-013 · 2026-11-17 · Set aside

**Decision.** Not built: screen-reader accessibility, plugins, printing, the FTP and project
panels.
**Why.** Set aside by the owner. Accessibility matters more for an editor than for a viewer and
is still not planned: a hand-drawn interface has no screen-reader support.
**Overturned by.** The owner; each can be reopened.
**From.** The old plan, "Status" and "Risks".

## D-014 · 2026-11-17 · Release only the app a change affects

**Decision.** A release of one app is not followed by a release of its sister unless the sister
changed.
**Why.** mdview 1.0.1 carried no change of its own and was withdrawn.
**Overturned by.** A change that both apps must ship together.
**From.** The old plan, "Status".

## D-015 · 2026-11-19 · AI rewriting, on three conditions

**Decision.** mdedit can send text to a model and put the answer back: local Claude Code and
Codex, the Claude API, OpenAI-compatible APIs with provider presets, model and effort settings.
The conditions: the connection is **off by default**; when it is on, **only the text a command
is run on** goes, and only to the provider chosen; and **the editor makes no request itself**,
the separate `mdedit-ai` engine does.
**Why.** The owner asked for it on 2026-11-19. The conditions are what keep "no network use"
true for everyone who does not turn it on.
**Overturned by.** The owner.
**From.** The old plan, "Status" and "What it is not"; `docs/DESIGN.md` section 68.

## D-016 · 2026-11-19 · A version number is used once

**Decision.** A version that failed before it was published, or that was published, is never
used again. The next attempt takes the next number.
**Why.** 1.1.0 failed in CI on the Intel Mac and the version moved to 1.1.1; when 1.1.1 needed
two fixes it stayed as published and 1.1.2 followed.
**Overturned by.** Nothing: installed copies compare version numbers.
**From.** `docs/release-log.md`, the sections for 1.1.1 and 1.1.2.

## D-017 · 2026-11-20 · Visual editing, one block at a time

**Decision.** The window can show the rendered page; a click on a block turns only that block
into its Markdown source, in place, edited as plain text; Ctrl+E swaps to the whole source and
back. One buffer, no second editor core. Typing straight into rendered text stays out.
**Why.** The owner asked for it and approved the spike: "fast, jumps are not jarring"
(`spikes/blockedit/RESULTS.md`).
**Overturned by.** The owner. Amends D-004.
**From.** The old plan, "Proposed (owner request 2026-11-20)". Released in 1.2.0.

## D-018 · 2026-11-20 · A notes library that moves nothing

**Decision.** Quick access to notes scattered anywhere. A `library` folder; each `.md` file in
it is one group; a heading is a section; a note is a link or a path. Nothing scans in the
background (no `folder:` lines). Quick open (`Ctrl+Shift+N`) searches titles and file names, not
the text of the notes. Both apps read the same files, through the shared crates.
**Why.** The owner asked for it on 2026-11-20 and answered the two open questions that way.
**Overturned by.** The owner.
**From.** The old plan, "Notes library".

## D-019 · 2026-11-21 · Sisters, and more may join

**Decision.** What the apps can share goes in the shared crates, with future apps in mind.
**Why.** The owner: the two apps are sisters, more apps may join. Restates D-006.
**Overturned by.** The owner.
**From.** The old handoff, "Sharing with mdview (2026-11-21)".

## D-020 · 2026-11-21 · A shared function another app calls is not changed

**Decision.** When mdedit needs a shared function to do more, the function gets a variant beside
it; the old one keeps its signature and draws exactly what it drew.
**Why.** `mdshared_ui::pane::draw_head` draws mdview's panes too. The head switches went into
`draw_head_switches`, and mdview was untouched until it wants them.
**Overturned by.** Both apps moving their pin in the same change, on purpose, with both apps'
shots compared.
**From.** The library redesign, section 9, the first correction.

## D-021 · 2026-11-21 · No deleting the owner's files from the notes pane

**Decision.** Links only. "Reveal in File Explorer" is the way out to a real delete.
**Why.** A destructive action and a new dependency for one menu item nobody had missed.
**Overturned by.** The owner asking for it; then the item and the dependency, half a day.
**From.** The library redesign, section 9, decision 1. Taken for the owner. Narrowed by D-031.

## D-022 · 2026-11-21 · Links only, no managed folder

**Decision.** No folder the library owns, no `home:` line.
**Why.** The pain was thought to be an unindexed disk, not a storage layout.
**Overturned by.** The owner using it.
**From.** The library redesign, section 9, decision 2. Taken for the owner.
**Replaced by D-029**, the same day.

## D-023 · 2026-11-21 · What an AI import may send

**Decision.** Digests go to the provider: 2 KB a file, at most 500 files a run. The confirmation
names the bytes and the number of runs before anything leaves the machine.
**Why.** Only what a command is run on is sent (D-015), and the owner must be able to check it.
**Overturned by.** The owner; a smaller cap is a constant.
**From.** The library redesign, section 9, decision 3. Taken for the owner.

## D-024 · 2026-11-21 · A converted file is a new file beside its original

**Decision.** Conversion to Markdown writes a new `.md` beside the original; the original is
never touched.
**Why.** Moving originals brings a managed folder's failure modes into a feature that has none.
**Overturned by.** The owner. D-032 proposes a different place for the new file and is waiting.
**From.** The library redesign, section 9, decision 4. Taken for the owner.

## D-025 · 2026-11-21 · The AI import is developed on a generated folder

**Decision.** Not on the owner's files; the real folder is picked in the app when they try it.
**Why.** It keeps their data out of a development loop.
**Overturned by.** Nothing.
**From.** The library redesign, section 9, decision 5. Taken for the owner.

## D-026 · 2026-11-21 · No drag and drop in the notes pane

**Decision.** "Move to…" instead.
**Why.** Three to four days for what a menu item does in a tenth of that, and it cannot be
reached from the keyboard.
**Overturned by.** The owner; then phase 7 of the redesign as written.
**From.** The library redesign, section 9, decision 6. Taken for the owner.

## D-027 · 2026-11-21 · Files / Functions / Notes are switches in the pane's head

**Decision.** The left pane's three faces are chosen by switches in its head, and the face comes
back at start.
**Why.** It is where other editors put this control, and it ended two folder icons that meant
different things.
**Overturned by.** The owner after seeing it; a dropdown or bar buttons, a day.
**From.** The library redesign, section 9, decision 7 and the third correction. Built in phase 1.

## D-028 · 2026-11-21 · Where the library lives is a setting

**Decision.** `library_dir`. Empty means `library/` beside `settings.ini`; a relative path is
taken from the settings folder.
**Why.** A fixed place is wrong for a folder kept in OneDrive or beside the notes themselves.
**Overturned by.** Nothing foreseen.
**From.** The library redesign, section 9, the second correction. Built in phase 2.

## D-029 · 2026-11-21 · A folder per group, and per section

**Decision.** New notes go into a folder of their group, and a folder of their section inside
it. It is the default, not an option. A `home:` line under the group's heading names the folder;
nothing that exists is moved; a group can be pointed at a folder the owner already has.
**Why.** The owner, after using phases 1 and 2: "I still don't like the idea of having all files
in one folder."
**Overturned by.** The owner. **Replaces D-022.**
**From.** The library redesign, section 10.1.

## D-030 · 2026-11-21 · A model that splits a document returns line ranges, never text

**Decision.** One document and one instruction become many notes. The model answers with line
ranges and titles; the notes are made of the document's own lines; a ticked plan is shown before
anything is written.
**Why.** The owner: "I want ai to be able to also take one document and split organize as I ask
it to. a long single document can be a library on its own with one prompt with many files."
Ranges, so that nothing a model invents can reach a file.
**Overturned by.** Nothing foreseen for the ranges; the rest is the owner's.
**From.** The library redesign, section 10.2.

## D-031 · 2026-11-21 · A library file may be deleted from the pane

**Decision.** "Delete this library file…" on a group's row deletes that library file, after a
question. It deletes only a regular `.md` directly in the library folder.
**Why.** The owner found there was no way to delete one. D-021 still holds for the owner's own
documents; a library file is the app's own index.
**Overturned by.** The owner. **Narrows D-021.** Its guard is not enough as built: see
`docs/STATE.md`, "Known to be wrong", and section 5.0 of `docs/ai-library-plan.md`.
**From.** The old handoff, "Phase 3" (`8522c82`).

---

## D-032 to D-057 · 2026-11-21 · The library and AI plan

Taken for the owner in `docs/ai-library-plan.md`, section 11, in the same order (D-032 is its
decision 1). **All are waiting.** The plan has the full reasoning for each.

| # | Decision | Why | What would overturn it |
|---|---|---|---|
| D-032 | An AI run creates files only inside the library folder or a group folder the owner set, and changes or deletes nothing elsewhere. Replaces decision 4 of the redesign's section 9 (a converted file beside its original) | With a folder per group there is a right place for a new note, and one sentence covers every feature | The owner wanting results beside their sources |
| D-033 | The kind of a file task is chosen by the owner (file, split, rewrite), never by the model | What gets written must not be the model's choice | Nothing I can think of |
| D-034 | A task that changes text, run on files that are not open, writes new notes and never the files themselves | A bad result over many files with no undo | A real need for in-place fixes of many files, with backups |
| D-035 | Splitting and adding a folder each open with a plan made without a request; the AI is a second step on the same screen | Works with the AI off, instant, a baseline, and the machinery is proven on a deterministic input first | The no-AI plans proving useless in practice |
| D-036 | A note that starts with a heading has its headings promoted so that one is level 1; nothing is added and nothing is stripped. A note with no heading gets `# title` and a blank line | The mockup's duplicate heading; a note should be a document | The owner preferring lines exactly as they were (then: no change at all, and no title line) |
| D-037 | "The rest" is one note of labelled runs, off by default, defined as every non-blank line outside a ticked note | Makes the Recycle Bin rule reachable without a dozen scrap notes | The owner wanting a note per run |
| D-038 | Lines in no note are drawn plainly; the warning colour appears only when it has a consequence | Gaps are the normal case | The owner missing gaps they cared about |
| D-039 | Notes are written as UTF-8 whatever the source's encoding | The library's reader reads UTF-8 only | The reader learning other encodings |
| D-040 | A note's file is named by its title as written (the rule "New note here…" uses), not in lower case with hyphens | One naming rule in the program | The owner preferring the mockup's names, everywhere |
| D-041 | `home: <path>` exactly, relative to the library folder by default; a group without one gets it with the first note the app creates there | Run: the other spellings are read as notes. Relative keeps a synced library working | A reader that takes other forms safely |
| D-042 | Links to notes inside the library folder are relative to it | The library-folder setting exists so the folder can move | Nothing |
| D-043 | Records live in `.runs` inside the library folder, hold no note text, and are kept for 20 runs or 90 days | Undo must travel with the library it describes, and must not be a second copy of your notes | The owner not wanting them synced |
| D-044 | Undo never removes a note while a recycled original is not back, and removes only files that are byte for byte what the run wrote | Undo must not be able to lose text | Nothing |
| D-045 | The first cut of undo after a recycle asks the owner to restore the original; the program does not pick it out of the bin | Rare, and easy to get wrong | It being needed often |
| D-046 | The Recycle Bin uses the `trash` crate, without its default features, behind one function in `mdshared-ui` under a cargo feature, offered only on a local fixed drive | One new line in the lock against three back ends of our own; the feature keeps it out of mdview | The owner saying no to the dependency (question 1) |
| D-047 | A partial rewrite is composed in one pass and applied as one edit; `merge::Splice` per change is not used for it | One undo step, and the text is needed anyway | Nothing |
| D-048 | The Preview view ships with the ticks in its cheap form; the tinted, level one waits | Three days for something the Changes view may make unnecessary | The owner asking for it after using the ticks |
| D-049 | Pictures are placed by their names; the model does not see them. Seeing them is a separate phase | The engine has no attachments, and sending pictures changes what leaves the machine | The owner saying yes to phase V |
| D-050 | A picture is put into a note only if the run writes that note; otherwise it is listed in the library beside it | The owner's own files are not edited by a run | Nothing |
| D-051 | Pictures are copied beside the notes by default; the originals are never moved | A library that travels should carry its pictures | Disk use; the box is there to untick |
| D-052 | One request at a time; a model run restarts and never resumes from disk; a write resumes | Rate limits; no digests on disk; a half-written library must be finishable | A provider where parallel requests are free and wanted |
| D-053 | Esc in the review and on a plan closes and keeps; only Discard and Drop throw away | A result that took minutes must not be lost to a key | Nothing |
| D-054 | The format, the folder rule, the leaves and the list arithmetic start in the shared crates; the plan card is shaped in mdedit and moved on a date (phase S2); the split checker, the record, the change list and the strip stay in mdedit | The owner's rule of 2026-11-13, "whatever can be shared will start shared", applied to everything but mdedit's own policy and the pieces nobody else could use (7.1) | The owner wanting those shared as well; a second app that compares texts or splits documents |
| D-055 | The engine's protocol stays free of task words; the JSON contracts live in `mdedit-core` | Keeps the engine usable by anything | Nothing |
| D-056 | mdview gets no AI and nothing that writes the owner's documents | It is a reader, and its network sentence is worth keeping | The owner deciding otherwise, knowingly |
| D-057 | Drag and drop stays out | As the redesign decided; nothing here changes the reasons | A drag layer existing for another reason |

Answered by the owner 2026-11-22. Confirmed: D-032, D-033, D-035 to D-039, D-041, D-042, D-044
(in its widened form, D-069 to D-072), D-045, D-046 (the `trash` crate is approved), D-047, D-051,
D-053, D-055, D-056 ("keep it out for now": mdview will have libraries, so it may come back).
Replaced: D-034 by D-074, D-040 by D-075, D-043 by D-076, D-048 by D-077, D-049 by D-078, D-050 by
D-079, D-052 by D-080, D-054 by D-081, D-057 by D-082.

## D-058 · 2026-11-21 · How these documents are kept

**Decision.** `CLAUDE.md` is the entry and is always true. `docs/STATE.md` is the state of the
work and is rewritten, never appended to. This file is appended to, never edited. `docs/PLAN.md`,
`docs/CODE.md`, `docs/DESIGN.md`, `docs/CI.md` and `docs/RELEASE.md` are reference and change
when what they describe changes. `docs/release-log.md` gains a section per release.
`docs/archive/` is history and is not read for the current state. No dated story of a session is
written anywhere: `git log` is that.
**Why.** The owner: "have it rewrite and organize docs around this so that future sessions makes
no mistakes." The handoff had grown to 3,895 lines with four "START HERE" headings; `CLAUDE.md`
said there was no CI when there was; one document needed a section that overrode four others.
**Overturned by.** The owner. The list of what was moved, rewritten and removed is
`docs/REORG.md`.
**From.** The reorganisation of 2026-11-21. Waiting for the owner to look at it.

## D-059 — 2026-11-21 — Fable reviews the code

**Decision.** Fable is the sole reviewer of mdedit's code. A review is run after a major merge,
against `docs/review-prompts/audit3-scope.md`, which is kept up to date as work lands: a section
for each merge since the last review, naming its files, its tests and what to try to break.
**Why.** Audit 1 was Astra's, because the owner's Fable limits were spent; audit 2, by Fable,
found faults with a test for each, and those fixes have not been reviewed since. One reviewer
with one brief keeps a single record of what has been read, and a scope corrected as work lands
is never again out of date before the review starts.
**Overturned by.** The owner naming another reviewer; Fable's limits making a review impossible.
**From.** The reviews of 2026-11-21 ("Reviews: who audited what" in the old handoff) and the
audit-3 scope of `df562e8`, which covers everything merged since 1.2.1.

## D-060 - 2026-11-21 - The plan screen: what 5.3 left open

**Decision.** (1) The disabled primary button on the plan screen is drawn as
`replace_ui::dialog_button` draws a disabled one (radius 6, the plain field fill and line, the
faint label), not as `overlay::draw_dialog_button_disabled` does (radius 5, a 35 % accent fill).
Two screens, one look. (2) The options row has no height until something is put in it: it holds
the Recycle Bin box (phase T) and the pictures box (5.6), neither of which exists. (3) The
coverage strip gives every note at least 2 px, ticked or not, so that a tick changes the pixels
of its own note and no other; a stretch of blank lines between two notes is not a gap, it joins
the note before it. (4) The notes a folder already holds with the same bytes come unticked, and
the same names with other bytes are numbered (3.9); "the same" is length and FNV-1a, read from
disk at most 8 MiB a file. (5) The model gained `Plan::has_text`.
**Why.** (1) `draw_dialog_button_disabled` is to be made to match mdedit later, and a screen
drawn with it now would differ from Replace until then. (3) A strip that moved when a note was
ticked would make a tick look like an edit of the document; and the blank lines each note was
trimmed of are not something to read as left out.
**Overturned by.** The owner, looking at the shots; the shared button once it matches.
**From.** The plan-screen task of 2026-11-21.

## D-061 - 2026-11-21 - The write, the record and undo

**Decision.** (1) The record is `<library>/.runs/<UTC time>-split.json` (colons written as
hyphens, since Windows forbids them in a name) with `<same name>.done` beside it, and its text is
written and read by a small reader and writer in `mdedit_core::runs` with a depth bound, so that no
dependency is added and no file can end the process. It adds two keys to 4.4's example: the
group's `name` (the file's stem is not always the name) and `sections_added`, the section paths
the run wrote into the library file, so undo can take a heading out when nothing is under it.
(2) A note's text and the same note recomposed from the source's lines are both kept in the plan
and compared at 4.3's step 5; a writer that wrote anything else is caught there. (3) A note whose
name is taken is offered as "already there" only when the bytes are identical (3.9), and
otherwise numbered before the write, so `create_new` never has to refuse a name the plan chose
unless someone wrote to it in between. (4) Library file limits are checked before the write: the
group's file is refused at 64 library files, and its links at `MAX_ENTRIES` (2,000). (5) Undo's
question counts notes, pictures, lines and folders separately, in the words of 5.9, and a refusal
(the source not back from the Recycle Bin, or a run already undone) opens the same dialog with
Close as its only button. (6) A demonstration of the plan screen is refused with "A demonstration
of the plan screen: it writes nothing." rather than by a flag somewhere else.
**Why.** (1) 4.4 names the folder and the shape; the two keys are what this program needs to undo
a heading it wrote and to name a group whose file was renamed. (2) 4.3 step 5 asks for a
comparison with the lines it was made from, which is not the bytes written; both are in the plan,
so the check can fail. (5) A question with an Undo button that must not be pressed is a trap;
4.5's refusal is a sentence, and the dialog is where a sentence is read.
**Overturned by.** The owner, looking at the shots; 4.4 adopting the two keys; phase T, which
changes what undo does to a file (the Recycle Bin) but not which files it may touch.
**From.** The writer task of 2026-11-21 (`ai-library-plan.md` 4.1, 4.3, 4.4, 4.5, 5.9, 6.2, 6.3).

## D-062 - 2026-11-21 - The notes pane's status row

**Decision.** The "Plan ready: N notes · Show · Drop" row is one `pane::ROW_H` high at the foot
of the Notes pane, drawn by `library_pane::draw` from the plan `App` parked, and its state (the
count, and whether a plan is kept) is part of the Files region's signature in `region_sig`.
**Why.** 5.3 and 5.10 put it there; a drawn region that is not in the signature is never
repainted, and the row is the only sign a parked plan exists.
**Overturned by.** 5.10's fuller set of states, when a run can be going.
**From.** The writer task of 2026-11-21.
## D-063 - 2026-11-21 - Over 30 MiB is accepted on a library of thousands of notes

**Decision.** The private-memory budget of 30 MiB stands for the app as it is normally used, and
a library of 2,000 notes held open in the pane may cross it: measured at 30.4 MiB on `main`
against 29.4 at phase 1 (`docs/measurements/2026-11-21-since-phase-1.md`). The owner, told the
figure and its cause: "ram increase seems fine, with so many features added." The same message
left the idle-CPU figure open rather than accepted: about 0.4 % of a core, 2.25 ms of stat work
roughly once a second, and only while the Notes pane shows a library of that size.
**What is still done anyway.** The extra megabyte is phase 0 (`f00ee60`) keeping a second,
unfiltered `Library` beside the filtered one only to answer "has anything changed". That is waste,
not a trade, and it goes: the staleness check keeps the file list and the stamps it compares, not
a second copy of every group and note. The budget being forgiven does not make a redundant copy
worth keeping.
**Why.** A budget exists to stop the app growing heavy for everyone, not to forbid a large
library from costing what a large library costs. The figure is reported, not hidden, and it is
the owner's to forgive.
**Overturned by.** The figure growing on a library of ordinary size, where no feature explains
it; or idle CPU proving to cost battery on a laptop, which nobody has measured.
**From.** The measurement pass of 2026-11-21 and the owner's answer to it.

## D-064 - 2026-11-21 - Undo confines what it removes, and a run whose lines stay is not undone

**Decision.** Undo removes or writes nothing a record names until that path has passed the same
`inside` check the write makes: the library folder, or the group's folder, in one function used by
both (`inside_any` is that function for a request). The check is made once in `prepare`, before
anything is planned for removal, and a record naming a path outside those two folders is refused
whole, the way the Recycle Bin refusal is: the sentence names the path, and Close is the dialog's
only button. Separately, a run whose links could not be taken out of a library file — the ordinary
case of that file being open with unsaved changes — keeps the notes those lines name, and its
record goes to `links pending` instead of `undone`, so Undo is offered again and finishes the job
once the file can be written.
**Why.** A record is a file in `.runs` like any other, and undo deletes and writes what it names.
One that names `C:\...` or `D:\notes\work\...` was not written by this program, whose writes refuse
those paths (4.1, 6.2, 6.3), so none of its paths can be trusted, and a partial undo would be the
half-act 4.3 forbids. A per-row "kept" was rejected for that reason: it would still act on the rows
that happen to look sound in a record already known to be wrong. On the second fault, 4.5.2 exists
so that the pane never shows a link to a file that is gone: a line that stays in the file means its
note stays with it. `links pending` is already 4.4's state for "the files are dealt with but a
library file would not take its lines", and it is live, so "AI runs…" keeps "Undo this run…" where
the owner left it and the panel says "The run is not undone" with the reason.
**Overturned by.** A record that can prove its own origin — the group's folder read back from the
group's library file, which is inside the library — would let undo trust a path outside the library,
which today it must not: the group's folder is still the record's own word, as it is the owner's
word when a plan is written. Phase T's Recycle Bin would make a wrong removal recoverable, but not
the reason for the check.
**From.** The review of 2026-11-21 and faults F1 and F2.

## D-065 - 2026-11-21 - Visual editing belongs to the window, not to the one file

**Decision.** Visual editing (`Ctrl+E`) stays on when another tab is made active, and follows it:
the page shows the new document, no block is open, and it starts at that document's caret once
the tab's text has reached the page. A tab the page cannot show (not Markdown) ends the mode, and
the preview pane goes back to what it was before the mode: closed if the mode opened it, open if
the owner had it open. Showing a Markdown tab again never turns the mode on.
**Why.** The mode is a way of looking at the window - the page takes the text area - and its
pane and its commands belong to the window; a tab switch is navigation, not a request to leave
it. The owner met the other reading as a fault: switching away dropped them into side-by-side
text and page, and switching back left them there. D-017 keeps the mode's editing rule (one block
at a time); this only says whose the mode is. A pane the owner opened before `Ctrl+E` is theirs
to keep open after it, and a pane the mode opened is not left behind.
**Overturned by.** A window that edits two documents on the page at once (D-017's rule would
need a block per document), or a pane that can show two documents.
**From.** The owner's report of 2026-11-21, and the fix on `fix/visual-follow`.

## D-066 - 2026-11-21 - A write is checked before it writes, and its group's file is made first

**Decision.** "Write the notes" refuses before the first byte when anything that is known before
the write would refuse it: the group's file's name is free, the library's file cap and the group's
note cap are clear, no library file involved has unsaved changes, the group's folder is not the
library folder, the source is still the file the plan was made from (its length and SHA-256), and
a dry run of `runs::with_links_added` and `runs::check_links_added` against the group's file as it
reads now passes. The same check is what disables the button and what the card says, worked out
again when the destination changes and when a kept plan is shown. Once it passes, the group's file
is made with `create_new` before the notes; a run left "links pending" still owns it, and undo
takes an empty one away. What step 6 can still fail on is a race.

**Why.** 4.3's step 6 held two things, one a precondition (the group's file), and the other its
links; a refusal there left every note on disk and nothing listing it (audit 3's C1, C2, C3). Every
prefix of D2's order is a state one can live with, and an empty group is one of them.

**Overturned by.** The shared writer gaining a variant that places a note with no section before
the first heading, which would let C1's case be written instead of refused; or a check that needs
something only a written file can tell.

**From.** Audit 3 (`docs/review-prompts/audit3-report.md`) D2, C1, C2, C3 and 4.3.

## D-067 - 2026-11-21 - No session, no library

**Decision.** A window with no settings file has no library folder, no snippets file and no saved
prompts: `snippets_path` returns `None` unless there is a session or a settings file named by
`MDEDIT_SETTINGS`, and `library_dir` is built on it. `--no-session` therefore gives a build nothing
of the owner's to read or write, and a build that wants a library gives `MDEDIT_SETTINGS` naming a
scratch `settings.ini`, whose folder's `library` is used. A plan is refused when there is no
library folder, and the empty path is never a library root the confinement check can pass.

**Why.** CLAUDE.md rule 9 offers `--no-session` as the safe way to start a build, and until now such
a build read and wrote the owner's real library (`%LOCALAPPDATA%\mdedit\library`); a window whose
settings could not be had wrote into the default folder too. A build that can write dozens of the
owner's files is not safe, whatever flag it was given.

**Overturned by.** A separate, explicit `--library` argument that names a folder for a build.

**From.** Audit 3's A11 and A6, and rule 9.

## D-068 - 2026-11-21 - A destination carries its group's file

**Decision.** `plan_ui::Dest` holds the group's library file beside its name and folder, and the
write, the blocked check and the group menu all use that file. Nothing looks a group up by name
again; two titles that differ only in case are compared with `mdshared_app::paths::same_path`, as
the disk compares them.

**Why.** A library may hold two groups of one name; the screen matched them by name three ways
(ignoring case, exactly, and first match), so the notes went to one group's folder and the links to
another's file (C7). `HashSet<PathBuf>` told `Notes.md` from `notes.md`, which Windows does not, so
the second note was offered no other name and was left out (C5).

**Overturned by.** The library gaining a rule that a group's name is unique; it has none.

**From.** Audit 3's C5 and C7.

## D-069 - 2026-11-21 - The record holds what happened, not what was planned

**Decision.** `created` is a field of each note and each picture in a record and of the group, set
only after the run made the file (`create_new` returned Ok; `create_group` returned Ok), and
`folders` lists only the folders that did not exist when the run began, each parent it made
included, parents first. The record is written at step 1 with `created` false and no folder, and
again after the notes are written and again when the group's file is made, so a run that stops
part-way can be undone and undo knows its own files. A record with no `created` says false: it
removes no file. Undo touches a file, a folder or a group's library file only when the record says
the run made it; a note that was there already with the same bytes (3.9) is linked, counted, and
never removed, and its line comes out, and the question says "1 file was there before this run and
is kept." This replaces the sentence of D-061 (1) and plan 4.3 step 1 that the record holds "the
whole plan", and the list of `record.folders` that was every folder a note uses.
**Why.** Audit 3, A4 and D4. The record was made at step 1 from the plan, so a note that was
already there (counted as written by 3.9), a group file `create_group` refused to make, and an
empty folder that existed before were all deleted by undo, and the folders made on the way
(`Trip/Japan` for a note in `Trip/Japan/Tokyo`) were left behind. "Only files this run created"
was true of the write and not of the record undo reads.
**Overturned by.** A record format that stores the operations as they were done, one by one, in
which `created` would be implied; the phases that add operations (a text note, a recycle) will
need the same field on their own rows.
**From.** Audit 3 (`docs/review-prompts/audit3-report.md`) A4, D4.

## D-070 - 2026-11-21 - A note is removed only if no library file lists it any more

**Decision.** Undo is two steps and one rule. After the links step, the library is read again
from its files (every `.md` directly in the library folder, not only the 512 the pane keeps, a
file over the reader's cap as the reader takes it) and **a note is removed only if no library file
lists it**: the owner's edited or moved line, a line in another library file, a line the links
step could not take out all keep their note. The question says so beforehand (`held`, "1 line was
edited or moved since and is kept, with its note."), and `undo` checks again after the links step,
so what changes in between is caught. The links and the headings come out in one text,
`runs::with_removals`, used by the window's gate and the tests' gate alike, and a gate whose write
changes nothing says an error, not success; `Wrote::Nothing` is no longer `Ok`. A library that
could not be read in full (more than 4,096 library files, or one that cannot be read) is no basis
for removing a note: undo is refused, and the backstop holds every note. Finish writes the line
the record holds, not the absolute path, so what it adds is what undo looks for. This replaces
plan 4.5's two rules for lines and for files, which were independent, and the sentence of 4.5.2
that a line the owner edited "is kept" with no word about its note.
**Why.** Audit 3, A2, A5, D1, D6. The window's gate threw away the text with the links taken out
whenever no heading went with them, and read "nothing written" as success, so undo deleted every
note and left every line; the core's test gate composed the two removals correctly, so the tests
exercised a gate the program does not use. A line the owner edited was kept and its note was
deleted, by the plan's own two rules, which together produce the thing 4.5.2 exists to prevent.
Whatever causes a line to stay, the rule makes the note stay too.
**Overturned by.** A way for the library to say which notes it lists that costs less than reading
every library file (an index), which would still have to be asked after the links step and never
trusted from before it.
**From.** Audit 3 A2, A5, D1, D6.

## D-071 - 2026-11-21 - Undo is refused when the original is not the file the notes were cut from

**Decision.** Undo compares the source with the recorded length and SHA-256 always, not only for
a run that recycled it. Gone, changed, or too large to compare (a source over 64 MiB), undo does
not run: "'Japan 2025.md', the file these notes were cut from, is not where it was, so these notes
may be the only copy of its text. Undo will not remove them. Put the original back, or delete the
notes yourself if you do not need them." Close is the dialog's only button, as for the Recycle
Bin case. A second question that lets the owner go on was considered and not built. Undo's
removals stay `remove_file`; the Recycle Bin for them waits. This replaces the sentence of plan
4.5 rule 1 and decision 13 of the plan that read "while a recycled original is not back", and
D-061 (5) in so far as the refusal is for a source that was only deleted by hand.
**Why.** Audit 3, A3, D3. "Undo can never be the thing that loses the text" was written for an
original the app itself recycled, and nothing sets `recycled` before phase T; an owner who deletes
the document by hand after a split (what they do today) then presses Undo deleted the only copy
behind a question that did not mention it. With a refusal, the sentence tells them exactly what
holds. A second question needs the deletion to be recoverable to be a fair thing to offer, which
is the Recycle Bin: the plan (decision 15) puts the `trash` crate behind one function in
`mdshared-ui`, under a cargo feature so that mdview never builds it, and the shared crates are not
changed by this work, so the crate, the second question and "Undo's removals go to the bin" are
one separate task, together with phase T's recycle of the original.
**Overturned by.** The Recycle Bin for undo's removals being built: then "gone" and "changed" can
become a second question ("These notes are the only copy. Undo anyway?") because the answer is
recoverable. The owner wanting Undo for a run whose original was edited afterwards, which today is
refused; the second question is the answer to that.
**From.** Audit 3 A3, D3.

## D-072 - 2026-11-21 - A record is a file format: it reaches no further than the library folder does

**Decision.** A record must never give more power than write access to the library folder already
gives. Before anything is planned, every path a record names is checked: no `..` (a run never
writes one, and folding it by text crosses links the disk has not been asked about); inside the
library folder, not the folder itself, or inside the home the group's library file declares now,
which is read from that file when undo or Finish is asked and not from the record; the group's
file a `.md` directly in the library folder (it is written, so it is confined too); a note a
`.md`, a picture an image extension a run copies. A path that fails refuses the whole record, and
the sentence names it. An empty library folder, or one that is not absolute, is no folder at all
(and `inside` is false for it, in the write as well). Only regular files are removed
(`symlink_metadata`), only folders that are real folders and empty, and a file undo reads of a
record is read through a 64 MiB cap. A record whose `version` is past 1, or whose kind or state
this version has no word for, is not loaded and is shown as "Written by a newer version of
mdedit", nothing in the row to press; a file that is no record is shown as such; `prune` counts
and deletes only records that load, and never the others. This replaces D-064's check "the library
folder, or the group's folder" where the group's folder was the record's own word, which its
**Overturned by** paragraph named; the group's folder is now what the group's library file says
now. It replaces plan 4.4's sentence that older records are deleted without saying which.
**Why.** Audit 3 A9, A10, B2, D5. The first fix (D-064) made undo refuse a path outside the
library and the group's folder, but the group's folder came from the same record, a relative path
was joined as it stood, the group's file (which undo writes) was not confined, and nothing said
what a deletion may be of. `prune` took the newest twenty by a time that an unreadable record
does not have (0), so a finished run deleted a later version's records, newest first, with their
undo; the next phases add kinds and it can only be fixed in the version that ships first.
**Overturned by.** A signed record, or a record that proves its own origin better than being
inside a folder the owner controls; or a record format that needs a path outside the library (a
home elsewhere with its group file gone), which today cannot be undone from here and says why.
**From.** Audit 3 A9, A10, B2, D5.

## D-073 · 2026-11-22 · A note with no section goes in the group's own notes, as a variant

**Decision.** A note with no heading path is written into a library file after the group's `#`
heading and its `home:` line, after the notes already there, and before the first section heading.
In `markdown-shared-rs` these are `library::add_note_in_group` and `library::move_note_in_group`,
new functions beside `add_note` and `move_note`; `add_note` and `move_note` are unchanged, byte for
byte, because mdview pins the shared crates and rule 8 says a shared change must not change what an
existing caller writes. Every mdedit writer that can place a note with no section uses the variant:
the run's links (`runs::with_links_added`), "Add this file" (`library_put`), "New note here…"
(`library_new_note`) and "Move to…" (`library_move`). A file with no section heading takes the note
at the end exactly as `add_note` writes it.
**Why.** Audit 3 C1: `add_note` appended the note at the end of the file, which is under the last
heading, so it read back with a section and the check refused it before the write; the note of "the
rest" in a split always has no section, so a second split into a group with sections could not be
written at all, and the pane's group row had the same fault.
**Overturned by.** A group file format that gives the group's own notes a heading of their own, or
the owner deciding the old placement was right.
**From.** Audit 3 C1, `docs/review-prompts/audit3-report.md`.

## D-074 · 2026-11-22 · Rewriting files that are not open edits them in place, with the original kept for undo

**Decision.** "Rewrite them" in the AI task window overwrites each file in place, and only after
the owner has gone through that file's changes and accepted them. Before a file is overwritten its
original is written into the run's record in `.runs`, so the run's undo puts it back. Replaces
D-034 (new notes only, never the files themselves).
**Why.** The owner: new notes only "would limit ai too much", and would never do anything with an
existing library: rewriting notes already in a library left a second copy of each.
**Overturned by.** An in-place rewrite losing text despite the review and the undo copy.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-075 · 2026-11-22 · Note files are named in lower case with hyphens, everywhere

**Decision.** A note's file name is its title in lower case, words joined by hyphens
(`pasta-notes.md`), the mockup's names. It is one rule for the whole program: the split writer,
"New note here…" and every other place that names a new note. Replaces D-040 (the title as
written). Existing files are not renamed.
**Why.** The owner chose the mockup's names; D-040's own reason, one naming rule, holds if the rule
is applied everywhere.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-076 · 2026-11-22 · A record may hold the originals of the files a run rewrote

**Decision.** Records stay in `.runs` inside the library folder and are kept for 20 runs or 90
days, as D-043 said, but a record now also holds the original text of every file the run
overwrote (D-074), and of no other file. Replaces D-043's "hold no note text".
**Why.** Undo of an in-place rewrite needs the original, and undo must travel with the library it
describes. The owner accepted that the copies sync with the library.
**Overturned by.** The owner not wanting the copies synced.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-077 · 2026-11-22 · The tinted, level preview is built with the review

**Decision.** Phase P2, the tinted and level Preview view of the mockup (3 days), moves out of
"waits for a yes" and is built with phase R2. Replaces D-048.
**Why.** The owner asked for it now.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-078 · 2026-11-22 · Phase V, pictures the model can see, is planned

**Decision.** Phase V goes into the plan: the model may be sent pictures, at the owner's choice,
which changes what leaves the machine and is said so where it is chosen. Replaces D-049. The
resizer it needs is a new dependency and is still asked for and priced under rule 7 before it is
added.
**Why.** The owner said yes to phase V.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-079 · 2026-11-22 · A run may add pictures to existing notes, behind a setting

**Decision.** A run may put a picture link into a note it did not write, only when an AI setting
for it is turned on (off by default), only after the owner has seen that change in the review, and
with the note's original kept in the record as D-074 keeps it. With the setting off, D-050's rule
holds: the picture is listed in the library beside the note. Replaces D-050.
**Why.** The owner: "could be useful to add just pictures via ai to library. behind an ai security
setting maybe", and left the rule to be decided. The setting, the review and the undo copy keep it
as safe as an in-place rewrite.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22; the rule decided by Claude.

## D-080 · 2026-11-22 · AI requests run in parallel, three at a time by default

**Decision.** A run may have several model requests in flight: a setting per connection, three by
default and one for a local model (Ollama, LM Studio). Results are still shown in the order of the
files. A model run that stops still restarts and never resumes from disk; a write still resumes.
Replaces D-052's "one request at a time".
**Why.** The owner chose parallel requests and a setting with a default of three.
**Overturned by.** Rate limits making it worse than one at a time in practice.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-081 · 2026-11-22 · All of the library and AI pieces start shared

**Decision.** Everything D-054 kept in mdedit starts in `markdown-shared-rs` too: the plan card
from the start (phase S2 goes away), the split checker, the record, the change list and the strip.
Only mdedit's own wiring stays in mdedit. Rule 8 holds: a shared change must not change what an
existing caller draws or does. Replaces D-054.
**Why.** The owner chose "share all of it"; it is the rule of 2026-11-13 applied without exceptions.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-082 · 2026-11-22 · Drag and drop is planned

**Decision.** Drag and drop of notes and files in the library goes into the plan (3 to 4 days).
Replaces D-057 and the redesign's decision 6.
**Why.** The owner asked for it.
**Overturned by.** The owner.
**From.** The owner's answers to the plan's section 11, 2026-11-22.

## D-083 · 2026-11-22 · Only a new note's file is named in lower case with hyphens

**Decision.** D-075's rule applies where the program names a new note's file: "New note here…",
the notes a split writes, and the note of the rest. A group's library file, a folder, and a file
the owner renames keep the name as written, with only the library's rule for what a file system
takes (`folder_name`). The rule is `mdedit_core::split::note_slug`: lower case, each run of spaces
one hyphen; punctuation is left to `folder_name`. Moves to the shared crates with phase S3.
**Why.** D-075 speaks of notes. A group's file name is what the owner sees in Explorer beside its
folder, and a rename is the owner typing the name they want; changing it under them would surprise.
Kept in mdedit for now, against D-081, because the slug is one line and S3 moves the whole writer.
**Overturned by.** The owner wanting groups and renames slugged too.
**From.** Claude, building D-075 with the owner away (they asked that decisions be made and noted).

## D-084 · 2026-11-22 · A move refuses a library file it cannot rewrite, and undo of a move keeps to the library

**Decision.** Three rules for "Move the notes…" (`moves.rs`), from the review of its draft:
(1) a library file that is not UTF-8, which the reader still lists from (as cp1252, or UTF-16),
refuses the move by name before the first file moves, and stops a run that meets it, which puts
back what it moved; a file past the reader's 1 MiB lists nothing and is passed over, as the reader
does. (2) Undo of a move makes every refusal a write makes (a file or library file open with
unsaved changes, a library file that would not take its lines) before the first file goes back.
(3) A note the owner brought into the library from outside stays where the move put it when the
move is undone, listed as kept with the reason; undo writes nothing outside the library folder,
the group's folder, or the folder a library move left. D-072 holds for moves: a record's own
word that a file came from outside no longer lets undo write there.
**Why.** (1) and (2): without them notes moved and their links pointed at nothing, or undo moved
every file back and only then refused. (3): a record lives in a synced folder, and D-072 says it
gives no more power than write access to the library. Converting a file's encoding was the other
way for (1); a move is the wrong place to change how the owner's file is saved.
**Overturned by.** The owner wanting notes from outside put back by undo; then the place should
come from something other than the record (asked at undo, or confirmed by the owner).
**From.** Claude, with the owner away (they asked that decisions be made and noted); the review
of the move-notes draft, 2026-11-22.

## D-085 · 2026-11-22 · The move card: a click ticks, a tab follows its file, the demo refuses

**Decision.** Four choices in the window side of "Move the notes…" (DESIGN 75): a click anywhere
on a row toggles its tick, since the card has no preview to select for; a tab open on a moved file
follows it to its new path, after a move and after its undo (`Docs::follow_move`); Move is refused
while nothing is ticked or the plan has a `blocked` reason, and the core's refusal stays in the
card's footer; in `--move-demo` the Move button is drawn enabled and refuses when pressed, so the
shot shows the real button. The library move from Settings is not offered: the library-folder
row has no natural place for it.
**Why.** A tab left on a path that no longer exists would save a second copy where the note was.
The rest keep the card as simple as the plan card it imitates.
**Overturned by.** The owner, on looking at the shots `move-notes`, `move-notes-small`,
`move-results`.
**From.** The agent that built the window, recorded by Claude with the owner away.

## D-086 · 2026-11-22 · The paged settings form: how its keys and checks behave

**Decision.** The shared half of the settings redesign (`mdshared_ui::settings::pages`, shared
`9df8bc8`) is built from the approved design on `mock/settings` (466db6f), not from the first-round
copy of `docs/settings-redesign.md` on `main`. Its choices: the first Tab moves at once (the old
form's "first Tab only shows the ring" is dropped); Up and Down stop at a page's first and last
control; Ctrl+PageUp/PageDown stop at the first and last page; a list click acts on release; rows
have no hover fill, controls keep theirs; the fit check measures a dropdown by the option shown;
text buttons are 96 px and a longer label is reported by `fit`, not widened; disabled buttons use
the shared disabled style; page geometry is valid after the next layout or draw. The old
`settings::Form` is unchanged, proved by a frozen copy compared frame for frame.
**Why.** The smallest API that draws what the owner approved; wrapping keys surprised in the old
form, and a ring with no move cost a keystroke.
**Overturned by.** The owner, on using the paged form in either app.
**From.** The agent that built it, recorded by Claude with the owner away.

## D-087 · 2026-11-22 · mdedit's Settings on the paged form, kept on a branch

**Decision.** mdedit's half of the settings redesign is built on branch `f/settings-pages-mdedit`
(shared pinned at `7a6f013`) and is **not merged**: it changes a screen the owner uses every day,
so it waits for the owner's look. Nine pages, every old setting kept under its id. Choices taken
while building: the update button reads "Check now" or "Update" to fit 96 px; a detected program
path keeps its last 40 characters after "…"; the key's Save is live only with a key typed, Remove
only with one stored; the remove-provider icon shows only for a custom provider; the dialog reopens
on the page last shown this run; the old section names still work for `--settings-section`;
Provider and Name have no help line (today's lines do not fit at 520x360); with both tab rules off
the days row is dimmed without a reason line (4 px over at the minimum). **To do before merge:**
Model and Effort must stay dropdowns whatever their option count; today the shared rule draws two
options as a segmented "Default | Other…", so the control changes shape once a model list is
fetched. That wants a shared `Item::dropdown()` beside the old constructor.
**Why.** The mock's layout, kept at the minimum size and every scale; a control that changes shape
with its data reads as a different setting.
**Overturned by.** The owner, on looking at the `settings-*` shots or using the branch.
**From.** The agent that built it, recorded by Claude with the owner away.

## D-088 · 2026-11-22 · S3 done: the split checker and the plan card are shared

**Decision.** `mdshared_app::split` holds the checker; it reads the document through a small
trait, `split::Lines`, which mdedit-core implements for its `Buffer`, so ropey stays out of the
shared crates. A plan holds its document as an `Arc<dyn Lines>` rather than being generic over it.
`mdshared_ui::plan` holds the card (with `plan::draw` and `plan::demo`); it takes a key's name and
a menu-key flag instead of mdedit's `Key`. mdedit keeps the wiring, `headings_of` (it uses the
function list) and `--plan-demo`. The moved card tests find headings with their own fence-aware
scan. Shared `842ec3f`; all mdedit shots byte-identical but the clock.
**Why.** The smallest seam: one trait of nine methods, no new dependency, call sites unchanged
through re-exports.
**Overturned by.** A second app using the card in a way the trait or the key mapping does not fit.
**From.** The agent that moved it, recorded by Claude with the owner away.

## D-089 · 2026-11-22 · Split by AI: the contract is shared, parallel requests wait for phase W

**Decision.** Phase 4b is built (DESIGN 76). The split contract (the outline sent, the system
text, the prompt, the answer reader and checks 4 to 10 of 5.2) is `mdshared_app::split::answer`;
the `mdedit-ai` engine learns nothing of splits. Split prompts are their own list (`kind: split`);
the prompts template is unchanged. Titles are cut at 120 bytes. "At headings" recuts at the plan's
own level. **D-080's per-connection setting for parallel requests is not built in 4b**: a split of
one document makes one request, so nothing would use it; it is built with phase W, the first that
sends several. "Show what is sent" (3.10) is not built. Known faults left: the instruction panel
hides the plan instead of drawing over it, and a long header line is cut ("effort hi…").
**Why.** One request per document is what 5.2 specifies; a setting with no user is dead weight.
**Overturned by.** The owner, on looking at the `plan-split-ai*` shots or running it on a real
provider (never done).
**From.** The agent that built it, recorded by Claude with the owner away.

## D-090 · 2026-11-22 · The owner approves Settings, "Move the notes…" and Split by AI by their shots

**Decision.** The owner looked at the shots of three pieces and said "they look great": the new
Settings (32 `settings-*` shots, D-087), "Move the notes…" (`move-notes`, `move-notes-small`,
`move-results`, D-085) and Split by AI (12 `plan-split-ai*`, D-089). Settings is merged into
`main` with it. Still open: what a moved note's pictures and relative links do (5.12), and the
small faults D-089 lists.
**Why.** Rule 6: the owner approves the interface by looking at it.
**Overturned by.** The owner, on using any of the three in a real window.
**From.** The owner, 2026-11-22.

## D-091 · 2026-11-22 · A moved note carries its pictures; its other relative links are rewritten

**Decision.** "Move the notes…" carries what a note's relative links point at: a picture (or other
file) that only this note links to moves with it, to the same place relative to the note; a
target that other notes or files also use stays where it is, and the note's link to it is
rewritten to the new relative path. Undo puts the files and the link text back. Links that are
absolute, web addresses, or point at nothing are left as they are. Replaces the open question
left by D-084 and the review of the move.
**Why.** The owner chose it: nothing breaks, and a note and its pictures stay together.
**Overturned by.** The owner, on using it.
**From.** The owner, 2026-11-22, asked by Claude.

## D-092 · 2026-11-22 · The original in the Recycle Bin (phase T), as built

**Decision.** Phase T is built and merged (DESIGN 77): the box on the plan card with every reason
of 5.4, recycling as step 8 after every note is written, read back and listed and the source is
seen unchanged; undo refuses while the source is in the bin and offers "Open the Recycle Bin";
undo's own removals go to the bin, or are deleted where the drive has none. Choices: the box is
opt-in on the shared card (`Option`), so other callers draw as before; the owner's tick is kept
while the box is disabled; the one-click answer only ticks "The rest"; a system set to delete
instead of recycling counts as no bin; `trash` runs on a fresh thread because its COM start
panics on failure; on Linux a mount path that is not UTF-8 counts as no bin, because the crate
unwraps it; `trash` is pinned exactly (`=5.4.0`), one line in the lock, +30 KiB to the exe,
nothing at launch, never in mdview's build. Not built: D-071's "undo anyway", restoring from the
bin, and the "Only for one document" reason (nothing makes a plan over several files yet).
**Why.** 5.4 and D-046, kept to the letter where the crate allowed.
**Overturned by.** The owner on looking at the 18 new shots; a Linux bin that rejects entries
with no deletion date (the crate writes none without `jiff`; never tried).
**From.** The agent that built it, recorded by Claude.

## D-093 · 2026-11-22 · How a moved note carries its pictures (D-091), as built

**Decision.** Built in `mdshared_app::moves` (`carry`, `moves_links`, shared `be0192d`) and the
move card (DESIGN 74, 75). Only a file inside the note's own folder is carried, and never a `.md`
file. If any other file that might link to it cannot be read, or there are more than 10,000,
nothing is carried (the note still moves, its links rewritten). A wiki-link counts as a user by
file name. A note not saved as UTF-8, and a link to a folder, are not rewritten. On another drive
a rewritten link becomes an absolute path with forward slashes. Old builds cannot read a record
that carried files or rewrote links, so they cannot half-undo it. Not built: links from other
notes into a moved note, `<img src>` and wiki-links as links to rewrite.
**Why.** Carry only what is surely the note's own; when in doubt, rewrite rather than move.
**Overturned by.** The owner, on using it.
**From.** The agent that built it, recorded by Claude.

## D-094 · 2026-11-22 · mdview's Settings on the paged form, approved and merged

**Decision.** mdview's Settings is the shared paged form (mdview `29bf0ab`, its shared pin moved
from `cb0ffd3` to `be0192d` with all 118 of its shots byte-identical): Appearance, Reading (was
Content), Tabs, Updates. "Make mdview the default for Markdown files" became "Make mdview the
default" with the help line "For Markdown files.", to fit at 520x360. The dialog reopens on the
page last shown; a `--settings-section` switch was added for shots and takes the old group names.
The owner looked at the 20 shots and said to merge. This finishes the settings redesign.
**Why.** The design approved for both apps; rule 6.
**Overturned by.** The owner, on using it.
**From.** The owner, 2026-11-22; built by an agent, recorded by Claude.

## D-095 · 2026-11-22 · The Recycle Bin approved; issues #7 and #8 built on a branch for a look

**Decision.** The owner looked at the Recycle Bin's 24 shots (D-092) and said "all done". Before
phase R2, every part of GitHub issues #7 and #8 (from TheGed) is built on one branch,
`f/issues-7-8`, and merged only once the owner approves it: the Preview button's dropdown with a
default mode (#7); "New file" on the empty screen; plain-text paste on Ctrl+Shift+V, with
"Preview in mdview" moved to another shortcut; New, Save and AI Edit buttons on the command bar;
and "Paste rich text as Markdown", off by default, with no new dependency.
**Why.** The owner chose all four; CLAUDE.md lets a feature in only when the owner asks.
**Overturned by.** The owner, on looking at the branch.
**From.** The owner, 2026-11-22.

## D-096 · 2026-11-22 · Issues #7 and #8 approved and merged

**Decision.** The owner tried the build of `f/issues-7-8` ("preview build looked awesome") and it
is merged into `main` as built (DESIGN 78): the Preview button opens a dropdown and remembers a
default mode (`preview_mode`), and the preview entries left the View menu; "New file" on the
empty screen; Ctrl+Shift+V pastes plain text and "Preview in mdview" moved to Ctrl+Shift+L; New
and Save as icon buttons on the bar, and "AI edit" there only while the AI is on; "Paste rich
text as Markdown" (Settings › Typing, off by default) only in a Markdown or untitled tab, through
`mdshared_app::html_md`, which writes a table's rows as "a | b" lines, not a Markdown table.
**Why.** The owner's approval by looking, rule 6; the converter is shared so mdview may use it.
**Overturned by.** The owner, on using it.
**From.** The owner, 2026-11-22; built by agents, recorded by Claude.

## D-097 · 2026-11-22 · mdedit notices an mdview closed by hand

**Decision.** mdedit no longer keeps "Stop preview in mdview" lit after the owner closes mdview.
mdview now sends `?closed` (shared `Request::closed`) for every tab mdedit asked it to show, when
the tab is closed and when the window closes (waiting at most 500 ms). mdedit also checks that
its mdview is alive on its courier thread when its window gains focus and when a link menu opens,
and once more a second later; there is no idle timer. A menu open when a link ends is relisted,
or closed if nothing is left. `Menu::chosen` and `Menu::pointer` became bounds-safe. Shared pin
`09c67cd` in both apps.
**Why.** The owner's report: it never noticed, since the beginning. Rule 1 forbids CPU at idle,
so the checks ride on events.
**Overturned by.** The owner, if a closed mdview is still missed.
**From.** The owner's report, 2026-11-22; built by agents, recorded by Claude.

## D-098 · 2026-11-22 · What mdedit gives Hub: a version resource, its uninstall key, and hub.txt

**Decision.** For the owner's launcher and updater Hub (its `docs/APP-CHANGES.md`, mdedit section): `build.rs` embeds a VERSIONINFO
resource (file and product version from `Cargo.toml`) with the icon, no new dependency; `updater.rs` names the installer's entry with
its hive (`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{AppId}_is1`), so the shared `record_version` writes
`DisplayVersion` after the app's own update; the `publish` job writes `hub.txt` with `tools/write-hub-txt.ps1` (a copy of Hub's
script, first line naming Hub's commit) and uploads it as the sixteenth asset. `mdedit-update*.txt` stay: builds up to 1.2.1 read them.
Not done here: the `close` request (waits for a shared-crate change) and standing down when Hub manages the app (the owner's question 3).
**Why.** Hub detects by the exe's version resource first and the uninstall entry second, and checks `releases/latest/download/hub.txt`.
**Overturned by.** The owner, or Hub's own decisions D-004 and D-007 changing the format or the stand-down.
**From.** The owner, 2026-11-22 ("write pr's for installer requirements"); written by Claude.

## D-099 · 2026-11-23 · Hub's installer PRs merged; two Settings labels shortened for Linux

**Decision.** The owner said to merge the installer PRs: mdedit's `hub/installer-requirements`
(D-098, its D-096 renumbered) and mdview's, both into `main`. With them, the two Settings labels
that failed `ci` on Linux since the paged Settings (wider fonts: "needs 145 of 139", "needs 235 of
223") are shortened in both apps: the seconds under "Don't reopen tabs barely looked at" read
"Shown for less than" (each app's own label; the shared `brief::SECONDS` is left as it is, rule
8), and "Make mdedit the default for text files" became "Make mdedit the default" with the help
line "For text files.", as mdview's did (D-094). The palette's command keeps its long name.
**Why.** `ci` must be green on `main` before a release, and the owner asked for 1.3.0 to be made
ready first.
**Overturned by.** The owner, on the wording.
**From.** The owner, 2026-11-23 ("merge the installer related one", "merge the one for mdview
too"); the labels by Claude.

## D-100 · 2026-11-23 · mdview's Notes face, its "Add to the notes library", and the code written twice: yes

**Decision.** The owner said yes to the three items of `ai-library-plan.md` 7.4 and 7.5 that
waited for one: M1, a read-only Notes face in mdview's left pane (3 days); M2, "Add this file to
the notes library…" in mdview (1 day, after M1); D, the dialog skeleton, the crash bar's glue and
`frost.rs` moved into the shared crates (1.5 days). Not started: the owner then stopped all work
and asked for 1.3.0 to be made ready first. D waits for R2, whose dialog code it would cross.
**Why.** The owner's answer, 2026-11-23: "m1: yes, add it / m2: yes / d: do it."
**Overturned by.** The owner.
**From.** The owner, 2026-11-23.

## D-101 · 2026-11-23 · The owner's hand check: no blocker for 1.3.0

**Decision.** The owner tried `main` (`2e57cfa`) in a live window, on scratch settings and an empty
library, item by item from the checklist: Settings, the notes library, Split into notes and its
undo, the original in the Recycle Bin, the Preview dropdown, Ctrl+Shift+V and Ctrl+Shift+L, New
file and the bar buttons, Split by AI against a real provider, and rich paste all work. "Not
perfect but no blocker for release." Not checked: "Move the notes". Found, for the next release:
closing mdview by hand still leaves "Stop the preview" in mdedit (with the installed mdview 1.0.4,
so only the focus check could find it, and it did not: D-097 does not hold); "Add this file to
the notes library" adds the file but the tree shows it only after its group is folded and opened
again; browsing the library in the full preview keeps the preview for two or three files, then
falls back to editing; deleting a library file should say that its notes stay on disk. The
release waits only for the owner's word to tag.
**Why.** Rule 6: the owner approves by looking.
**Overturned by.** The owner.
**From.** The owner, 2026-11-23.

## D-102 · 2026-11-23 · A closed mdview is asked about more than once, and on input

**Decision.** Replaces D-097's "once more a second later". A check that finds the viewer running
is repeated after 1, 2 and 4 s (`RECHECKS`), and stops when the viewer is found gone. A key press
or a mouse press also asks (`Links::check_on_input`), at most once in 2 s and never while nothing
is linked or during the first `GRACE`; it is an event, not a timer, and costs one lock when not due.
**Why.** The owner's hand check found D-097 not holding with mdview 1.0.4. Against the real
1.0.4 exe (closed gracefully, with `--line` and `--from` as mdedit starts it) the old code did find
the viewer gone after 1 s, so the cause was not reproduced; the two changes cover the ways it can
still fail: a process that ends later than one second after its window, and a window that never
had a focus change to ask at.
**Overturned by.** The owner, if a closed mdview is still missed; then the next suspect is the
viewer staying alive after its window closes, which only mdview can fix.
**From.** The owner's report, 2026-11-23; built by an agent, recorded by Claude.

## D-107 · 2026-11-23 · The review is a list of changes with a tick each, composed in one pass

**Decision.** Phase R2 is built as `ai-library-plan.md` 5.5 describes: the review keeps the
comparison (`mdedit_core::hunks::Hunks`) and one tick per change, all ticked when it opens; Apply
puts in the text composed from the ticked changes through `ai_replace` (one edit, one undo step);
Copy result copies the same text; at zero ticked Apply reads "Nothing is ticked" and cannot be
pressed. `ai::review` and `ReviewLine` are removed; their test is kept as a test of the list's
layout. The list wraps long lines, has the shared scrollbar, tints the words that changed and dims
what is not taken. F7 and Shift+F7 step, Space ticks. The Preview's AFTER page shows the composed
text, made again 150 ms after the last tick. A change's mark on the "where" strip is its place in
the old text.
**Why.** D-077 and the plan's 5.5; the owner approved the look on `mock/ai-review`. All ticked at
the start, so that Enter does what it always did.
**Overturned by.** The owner, once they have used it.
**From.** The owner's request, 2026-11-23; the details by Claude from the plan.

## D-108 · 2026-11-23 · The tinted, level preview waits for the viewer's page rows

**Decision.** D-077 moved phase P2 (each changed block tinted and labelled in both rendered pages,
the two pages kept level) into R2. It is **not built** on `f/review-hunks`; the cheap form of the
plan ships instead (the AFTER page shows the ticked changes, headed "8 of 12 changes taken").
Amends D-077; nothing else of it changes.
**Why.** P2 needs the rectangle of every rendered block by source line in both panes. The viewer's
preview protocol (`mdview-preview`, pinned at `e2b3e31`) answers only `BlockAt` (a point to a
block's lines) and `BlockOfLine` (a line to its block's lines); it gives no rows, and the page's
layout is private to its server. A request that returns every top-level block's first line, top
and height, and an `Update` field for it, is a change to the viewer, which mdview also builds
against; by rule 8 and by the task's own rule it is not made from here. Drawing the pages in the
editor's process instead would need `mdview-core` as a direct dependency and would leave out the
mode that runs mdview in its own process.
**What would change it.** The owner's word to add that request to the viewer and move its pin;
then the tint pass and the block-to-block scroll (about three days, as the plan priced it).
**Overturned by.** The owner.
**From.** Claude, in the work of 2026-11-23; to be told to the owner.

## D-104 · 2026-11-23 · Visual editing waits for a tab still being read

**Decision.** One of the four faults of D-101: browsing the library in the full preview kept the
preview for two or three notes, then fell back to editing. A note opened from the library is a tab
still being read, and until the read ends its language is unknown, so `is_markdown()` is false and
`visual_sync` took it for a document the page cannot show. The mode now waits while the active tab
has no text and is loading: it neither follows it nor ends, and the pane stays. A read that fails
ends the mode, as a file the page cannot show does, and a block open on the document the page still
shows closes when the wait starts, so the old tab's block is not left open over the new one's text.
**Why.** The mode is the window's, and a note opened from the library is the document the mode
already shows until the read ends; ending there is the fault the owner saw. One read is cheaper
than guessing a language from the path, and a failed read is no text to show.
**Overturned by.** The owner; or a preview that can show a document whose language is not yet
known.
**From.** The owner's hand check, D-101; the block closing, from the review of the fix.


**Decision.** The question before a library file is deleted tells the owner where the notes it
lists are ("The notes it lists are kept on disk."), and says nothing about them when it lists
none. Its card is no longer a fixed 460x196: the height comes from the body's own wrapped lines
(`overlays::body_height`, the same face, size and width it is drawn with), with 196 as the floor
— the height of the question that lists no notes, two lines; a question that lists notes takes a
third line and the card grows a few pixels. A long group or file name used to wrap a fourth line
through the divider into the buttons.
**Why.** The owner's hand check asked for the wording (D-101); deletion is unchanged either way.
The fixed card was found by review: the question names a group and a file, both free to be long.
A fixed height cannot hold a sentence that names things of unknown length, and sizing from the
measured body is the same rule the dialog list cards already follow (`card`'s `list`).
**Overturned by.** The owner, or a review that finds the grown card wrong on screen.
**From.** The owner's hand check (D-101) and the review of `fix/delete-library-notice`.

## D-105 · 2026-11-23 · The check made inside a grace is kept, and input does not restart the rechecks

**Decision.** Amends D-102, whose hedge the review found safe but incomplete. A check refused
because a link was still in its `GRACE` (a viewer it just started may not answer yet) was dropped,
and the focus that asked it comes once: it is now kept, and the courier waits on its own thread
until that grace ends and makes it once (`Courier::check_at`), so a viewer closed while a preview
was starting is still found. An ask made for input no longer restarts the 1, 2, 4 s rechecks
(`Check::Once` against `Check::Again`), so steady typing does not probe about once a second; only
key presses ask, not key releases or auto-repeat. D-102's "costs one lock when not due" is wrong:
when an input ask is not due nothing locks at all, and a refused ask costs one lock only while a
link is in its grace.
**Why.** The review of D-102's fix: the grace guard could swallow the one ask the owner's failing
case made, and an input ask resetting the chain made typing a steady stream of probes.
**Overturned by.** The owner, if a closed mdview is still missed; or a viewer that answers during
its grace, which would make waiting unnecessary.
**From.** The review of the fix, 2026-11-23; built by an agent, recorded by Claude.

## D-106 · 2026-11-23 · The review takes whole changes as the comparison made them

**Decision.** A tick takes a whole change of `diff::diff`, the comparison Compare uses; the review
does not re-cut the comparison's boundaries to look tidier. A line that appears on both sides can
therefore end up twice when the comparison pairs it with its neighbours: in
`fixtures/review-demo.md` the comparison ends the install paragraphs with a new "## Usage" and then
replaces the old "## Usage" with the two lines after it, so unticking the second of those two
changes (the `review-preview-partial` demo) shows "## Usage" twice in the AFTER page. Apply puts in
exactly what the list shows, and Ctrl+Z takes it back.
**Why.** D-107 keeps the comparison the user can check in Compare, and the plan's 5.5 ticks its
changes. A boundary pass (sliding each change while the line at its edge is equal on both sides)
would tidy this case but is a new behaviour for every text, with its own edge cases, and the owner,
who has not used the review yet, has not asked for it.
**What would change it.** The owner, after using it; then the pass belongs in `hunks::Hunks` alone
(never in `diff`, which Compare draws), with a test per case it re-cuts.
**Overturned by.** The owner.
**From.** Claude, finishing R2, 2026-11-23; seen in the `review-preview-partial` shot.



**Decision.** Phase 5.8 in mdedit: a text file picked from a group's row becomes a new note in that
group's folder, written by the AI from the file's text. Its decisions, made as they were needed:
1. The card sends the whole file (capped at 200 KB, the editor's own loader, no NUL bytes and no
   byte it could not read) and one instruction, `ai::FORMAT`; the note is Markdown made from that
   text, and the record keeps the instruction and what was sent.
2. The note is always a new file, named from the source's file name (`pasta notes.txt` →
   `pasta-notes.md`, then `pasta-notes 2.md`), never a rename and never a replacement; the source
   is not touched. The note is UTF-8 whatever the source was, since Markdown is its text.
3. The run is `Kind::Markdown` in the shared record (mdshared-app), so "AI runs…" names it, undo
   removes the note and its line with the split's own machinery, and undo refuses when the original
   is no longer the file the note was made from (D-300's rule, kept whole).
4. Every refusal is made before the request and again before the write, in the card: AI off, no
   library folder, the group folder being the library folder, the group's file unsaved, the 2,000
   note cap, a line that would not read back, a source changed while the answer was out.
**Why.** The plan (5.8) asks for exactly this, and the app's rule is that a destructive path is
checked twice; the source is the owner's own file and the note is new, so nothing about it can be
lost. `Kind::Split` would make undo read line ranges that do not exist in an answer that is prose,
and "AI runs…" would call it a split.
**Overturned by.** The owner; a model answer that must be written into the source instead of a new
note; a record format that can hold a note's text without a kind of its own.
**From.** `docs/ai-library-plan.md` 5.8 and 5.10; the review that asked for a kind, not a reuse.
## D-120 ΓÇô 2026-11-23 ΓÇô A Markdown note from a file: the text, not the file, and always a new note

**Decision.** Phase 5.8 in mdedit: a text file picked from a group's row becomes a new note in that
group's folder, written by the AI from the file's text. Its decisions, made as they were needed:
1. The card sends the whole file (capped at 200 KB, the editor's own loader, no NUL bytes and no
   byte it could not read) and one instruction, `ai::FORMAT`; the note is Markdown made from that
   text, and the record keeps the instruction and what was sent.
2. The note is always a new file, named from the source's file name (`pasta notes.txt` ΓåÆ
   `pasta-notes.md`, then `pasta-notes 2.md`), never a rename and never a replacement; the source
   is not touched. The note is UTF-8 whatever the source was, since Markdown is its text.
3. The run is `Kind::Markdown` in the shared record (mdshared-app), so "AI runsΓÇª" names it, undo
   removes the note and its line with the split's own machinery, and undo refuses when the original
   is no longer the file the note was made from (D-300's rule, kept whole).
4. Every refusal is made before the request and again before the write, in the card: AI off, no
   library folder, the group folder being the library folder, the group's file unsaved, the 2,000
   note cap, a line that would not read back, a source changed while the answer was out.
**Why.** The plan (5.8) asks for exactly this, and the app's rule is that a destructive path is
checked twice; the source is the owner's own file and the note is new, so nothing about it can be
lost. `Kind::Split` would make undo read line ranges that do not exist in an answer that is prose,
and "AI runsΓÇª" would call it a split.
**Overturned by.** The owner; a model answer that must be written into the source instead of a new
note; a record format that can hold a note's text without a kind of its own.
**From.** `docs/ai-library-plan.md` 5.8 and 5.10; the review that asked for a kind, not a reuse.

## D-130 · 2026-11-23 · A dragged note moves its line, and only its line

**Decision.** In the notes pane, a note row dragged onto a group row or a section row is moved
there: its line is taken out of its library file and written under the heading it was dropped on,
by the writer "Move to…" already uses. Nothing else is dragged - not a group (a library file whose
order is its file name) and not a section (a block of lines, and a cross-file rewrite) - and no
file of the owner's is copied, moved, renamed or deleted. A plain click still opens the note;
Esc abandons a drag; a hold at the pane's edge scrolls the list. A file dropped from the file
manager is not taken by the pane: winit's Windows drop handler receives the drop point and
discards it (drop_handler.rs, _pt), so the window cannot know which heading was under the
pointer, and a guess would file the owner's file in the wrong place. Implements D-082 with this
scope.

**Why.** The design of record for drag and drop (the redesign's 3.4, archived) says "notes only,
never sections", and the library's rule is that the pane writes lines, never files. A drag is the
mouse path to what "Move to…" already does from the keyboard, so it adds no new kind of write.

**Overturned by.** The owner saying what a group or a section dropped on another group should do,
or wanting files from Explorer added to the library (which needs the drop point read from the
platform, not winit).

**From.** D-082; the archived redesign 3.4; phase DD built 2026-11-23.

## D-131 · 2026-11-23 · An import writes links in one library file and touches nothing else

**Decision.** "Add a folder to the library…" (5.7, phase 4a) is a plan of links, not an import of
files: the folder the owner picks becomes the group, each file it takes becomes one list line in
that group's library file, and no file of the owner's is copied, moved, renamed or deleted. The
files are listed where they are. A link inside the library folder is written relative to the
library, so the library can move as a whole; one outside it is written by its whole path.
**Why.** The library is a list of what the owner has, not a second copy of it: a copy would drift
from the file it was made from, and a move would break every other program that has the path. The
owner's rule for the whole redesign (`library-redesign.md` 9) is links only.
**Overturned by.** The owner; or a library that is meant to own the files it lists.
**From.** `docs/ai-library-plan.md` 5.7; the phase 4a brief.

## D-132 · 2026-11-23 · The group of an import is the folder, and an existing group is joined

**Decision.** The group's name is the folder's own name (a folder with no name is refused), and
its library file is named after it -- `library/Recipes.md` for `…/Recipes`. The group's `home:` is
the folder, relative to the library when the folder is inside it. When the library already has a
group of that name the plan joins it: its library file, its `home:` and its notes, and the 2,000
counts from what it holds. A file the group already lists is shown as such, comes unticked, and
is never written a second time -- `Tick all` and a heading's box leave it alone.
**Why.** The folder is where the notes are, so a group that names anything else would be a lie;
and adding a folder the library half has must not make a second group with the same name (the
pane would show two, and one of them could not be removed).
**Overturned by.** The owner; or a library where two groups may share a name.
**From.** D-041 (`home:`), D-260's heading rules; the phase 4a brief.

## D-133 · 2026-11-23 · Subfolders three deep are headings, and what a folder cannot name is refused

**Decision.** A note is filed under its subfolders as headings, three levels at most; a fourth
folder is folded into the third, so nothing is lost and no heading is made from a name the library
would read differently. A tick box that is only partly ticked is drawn with a dash: neither an
empty box nor a tick tells the truth about a heading with some of its notes in. A group or
subfolder whose name ends in `#`, or whose heading would read back as nothing, refuses the whole
plan with the sentence and asks for the folder to be renamed -- the library's reader strips a
closing run of `#`, so `C#` comes back as `C` and the note would be filed under a heading the
card did not promise. A plan is refused, never half written: the check is made before the first
file is touched.
**Why.** Three levels is what the pane's tree shows without a scroll of its own (D-260 nests by
heading level), and a heading the library cannot read back is a note that would appear somewhere
the owner did not ask for. The dash is the only state a single shared `Tick` cannot draw.
**Overturned by.** The owner; or a tree that shows deeper nesting well.
**From.** The phase 4a brief; `docs/ai-library-plan.md` 5.7.

## D-134 – 2026-11-23 – A kind this build does not write is a later version's record

**Decision.** The five `mdshared-*` pins move from the note work's branch rev to the shared
`main` (`0984eed`), where `Kind::Markdown` and `runs::write_note` are merged beside `Kind::Rewrite`
(a file rewritten in place, phase W, D-074) and `library::put`. mdedit reads three kinds and writes
two: a record whose kind it does not write — `Kind::Rewrite`, today — is not put in the runs it
could undo. `open_runs` moves it into the newer-version list, the same list and the same words an
unreadable record gets ("Written by a newer version of mdedit", "Not shown or undone here"), and
`run_undo_ask`, `run_undo`, `run_show` and `run_finish` refuse it by name ("It is left as it is").
`Record::originals` is written empty by the two records this build makes, as the shared crate says.
**Why.** Phase W is being built elsewhere; a record of it must not be read as a split (its undo
would look for line ranges and a source that a rewrite's record does not have) and nothing here
may guess what undoing a rewrite means. The fallback is the one the app already has for records it
cannot read, so there is one way to say "a later version wrote this", not two.
**Overturned by.** Phase W landing here, which gives Rewrite its own show, undo and finish; or the
shared crate giving the kinds one table of what a build can do with each.
**From.** The owner's brief of 2026-11-23 (repin to shared `0984eed`, honest handling of Rewrite);
D-120.
## D-140 — 2026-11-23 — A rewrite of a file is R2's review, applied in place, the original in the record

**Decision.** "Rewrite them" runs one file at a time: the model's answer becomes R2's list of
changes over the whole file (not a new kind of review), and Apply writes `Hunks::compose` of the
ticked changes in place, in the file's own line endings. Before each file is written, the run's
record in `.runs` holds the file's original text, its digest and the digest written (D-076); undo,
from "AI runs…", puts an original back only while the file still holds what the run wrote, and
keeps a file changed since. A file changed between the request and Apply is refused, and the
review stays open with its list.
**Why.** D-074 and D-076 chose this; R2 gave the list, and the plan (5.6) says "edits in place
after the review, the original kept in the record". Reusing R2's review keeps one set of keys and
one meaning for Apply.
**What would change it.** The owner after using it; a review per file that must show side by side
in a document tab instead of the panel.
**Overturned by.** The owner.
**From.** DeepSeek Flash, building phase W, 2026-11-23.

## D-141 — 2026-11-23 — The task window sees names and numbers, never paths; pictures are never read

**Decision.** The engine is told each file's name, size, date, first heading and first 1,200
bytes (the digest of 5.6), numbered 0..n in the request; the answer's numbers are the window's
places, and no path is sent or written from the answer. A picture's bytes are never read; its name
is sent, and it is linked. A PDF, Word file or archive is never read either: File them links it by
name, and Split them and Rewrite them leave it out with its reason on the row. The JSON contract
is mdedit's (`task_ui`), not the engine's.
**Why.** The engine must stay free of what a task is (7.2), and a model that returns a path could
write anywhere; numbers cannot. Pictures in the protocol are phase V (D-078), not yet priced.
**What would change it.** Phase V: the engine reading pictures itself, `proto::VERSION` 2.
**Overturned by.** The owner.
**From.** DeepSeek Flash, building phase W, 2026-11-23.

## D-142 — 2026-11-23 — One request at a time, in the order the results are read

**Decision.** File them sends batches of 40 files, one request after the other; Split them one
plan per file, in the window's order, the next opening when a plan is written; Rewrite them one
file per request, at most 20 files a run, the next sent only when the previous file's review is
applied, discarded or copied. The engine could run several (5.6), but nothing here does.
**Why.** Rate limits, and the results are read in order; a rewrite's review is the user's
decision before the next file is touched.
**What would change it.** The owner asking for parallel requests (D-080 priced it); then the
window's batches would run together and results would still be merged in file order.
**Overturned by.** The owner.
**From.** DeepSeek Flash, building phase W, 2026-11-23.

## D-143 — 2026-11-23 — With the AI off the window still works, and Rewrite is disabled

**Decision.** File them composes the plan locally (every file under the section typed beside the
destination) and writes the links; Split them cuts at headings; Rewrite them is disabled with
"The AI connection is off" and "Open AI settings". Nothing is started, and "Show what is sent"
says so.
**Why.** 5.6, and the app's rule that the AI is off by default and nothing leaves the machine
unless a request is made.
**What would change it.** The owner.
**Overturned by.** The owner.
**From.** DeepSeek Flash, building phase W, 2026-11-23.

## D-144 — 2026-11-23 — "Show what is sent" parks the window in a read-only tab

**Decision.** The link opens the literal text of every request the window would send in a
read-only copy tab, headed by a line saying nothing has been sent by it, and parks the window;
"AI task on your files…" brings the window back with its files, instruction and ticks. It is
offered only while no request is out.
**Why.** 3.10 and 5.6: the owner can check exactly what would leave the machine; the request is
not made to show it.
**What would change it.** The owner preferring a panel over a tab.
**Overturned by.** The owner.
**From.** DeepSeek Flash, building phase W, 2026-11-23.

## D-145 — 2026-11-23 — A rewrite's record is this build's: listed, shown and undone, not a later version's

**Decision.** Phase W writes `rewrite` records, so the guard of D-134 stays only for a kind this
build still does not write (`markdown`, and any word from a later version): `open_runs`, the runs
list, Show the notes and Undo treat `Kind::Rewrite` as their own, with its originals and its undo.
The test that proved a later version's record is listed and refused now uses a record whose kind
word this build does not know, so the same behaviour is still proven; `Markdown` — main's kind,
which this build writes — is not used for it.
**Why.** D-134's fallback was right while Rewrite existed only on phase W's branch; with W on main
the record is read by the build that wrote it, and its undo (each original back while the file
holds what the run wrote) is what the owner asked for.
**What would change it.** A later version's record kind that this build must read before it knows
it; then the guard needs the same table for that kind.
**Overturned by.** The owner.
**From.** The owner's brief of 2026-11-23 (merge phase W onto main, remove Rewrite's guard).

## D-150 · 2026-11-23 · The AI step is a second stage of the import card, and it only names headings

**Decision.** "Sort a folder by AI." (5.7, phase 4) is not a second command and not a second
writer: it is two stages of the "Add a folder" card. **Ask the AI** asks for a scheme of at most 8
sections with at most 4 subsections each, which the owner can add to, rename and delete before
anything else is asked; **Sort N files** asks the AI to put each file under one numbered section
of that scheme. The answers become the same plan rows the folder plan has, with the AI's
sections, confidence and one-line reason; nothing is written until the owner ticks and presses
Add, which is 4a's own single write. The AI never names a path, a folder or a file: it names the
headings, and the import's writer puts the links under them exactly as it does for a plan by
folders. **Keep the folders** leaves the AI and returns to the folder plan, ticks and edits intact.
**Why.** The section headings are the one thing a model can judge from a digest, and the paths,
the library file and the write already have one tested owner. One card also means one place to
correct the scheme or the ticks, and an AI answer that is wrong can be changed rather than
undone after the fact.
**Overturned by.** The owner; or a sort that must write without being read first.
**From.** `docs/ai-library-plan.md` 5.7; D-078; the phase 4 brief.

## D-151 · 2026-11-23 · A folder sort sends a short digest per file, in batches, and nothing of the library

**Decision.** The scheme request carries one line per file: its path inside the chosen folder (at
most 200 bytes), its title (120) and the first 120 bytes of its text. The filing requests repeat
the path and title and send the first 1,200 bytes of the file (a start of about 2 KB with its
line), 40 files to a request. At most 500 files are sent in a run; the rest stay in the folder plan
and the card says how many. A request is capped at 200 KB, as a rewrite's; a scheme whose paths
and titles alone pass that is refused with the number, rather than cut silently. The library,
the settings and every other file are never sent. The engine makes the request (D-079); the editor
does not.
**Why.** 5.7's budgets: enough text to tell a recipe from a receipt, not enough to be the file;
one line per file so a batch can be numbered and answered per file; a cap on the run so a folder
of thousands does not become an unbounded bill. The 500 is the rate cap the owner set for the
library work (D-080's sibling rule), and 40 keeps a batch well inside a model's answer.
**Overturned by.** The owner; or a provider that prices a batch so differently that another size
is clearly right.
**From.** `docs/ai-library-plan.md` 5.7; D-079, D-080; the phase 4 brief.

## D-152 · 2026-11-23 · Unsure, out-of-range and left-out files land in Unsorted, unticked

**Decision.** A file's answer is a section number, a confidence from 0 to 1 and a one-line
`why`. A number the scheme does not have, an id that was not sent, a file the answer leaves out,
and a `why` or title the card cannot read all leave that file under **Unsorted**, unticked, with
the AI's reason shown dim; a section number out of range says the scheme does not have it. An
answer that cannot be read at all is a refusal for the whole batch: its files stay in Unsorted,
and the card says which request failed and why. **Tick only the sure ones** ticks what the AI
placed at 0.6 or more, never a file the group already lists; **Tick all** ticks every file the
group does not already list, including Unsorted. Confidence and `why` are shown and never written.
**Why.** A wrong guess must cost a tick, not a wrong link: the owner sees what the AI was unsure
about, and the files it could not place are still one click from being added under their
folders. 0.6 is the plan's line between "sure enough to keep" and "look at it".
**Overturned by.** The owner; or evidence that 0.6 ticks too much or too little.
**From.** `docs/ai-library-plan.md` 5.7; the phase 4 brief.

## D-153 · 2026-11-23 · A failed sort keeps what came, and Escape stops every request

**Decision.** The filing requests go out up to the connection's "Requests at once" (D-080), three
by default and one for a local model, and the card shows how many answered and how many are in
flight. A request that fails stops new ones; those in flight may finish, and the files they
answered keep their sections, so the card offers what it has and says what was not reached. The
scheme request failing, or an answer that cannot be read, ends that stage with nothing changed and
a **Try again** beside **Keep the folders**. Escape while a request is out cancels every request
and gives back the edited scheme, untouched. A request is sent by the engine as every AI request
is (D-079), and no request is made while the connection is off.
**Why.** A model that fails halfway must not throw away the half that worked, and an owner who
sees it going wrong must be able to stop it without losing the scheme they edited.
**Overturned by.** The owner; or a provider that cannot cancel a request (then the wait is said).
**From.** `docs/ai-library-plan.md` 5.7, D-080; the split-by-AI behaviour (DESIGN 76).

## D-154 · 2026-11-23 · "Requests at once" is a setting per connection, 1 to 8

**Decision.** **Requests at once** is a row on the AI rewrite page, a number from 1 to 8 with
steppers, stored per connection as `ai_parallel_<key>` in `settings.ini`; an empty value means
the default (3, or 1 for a local model). It is read when a sort starts, so a change applies to the
next run.
**Why.** D-080 asks for a number the owner can lower for a rate-limited key and the local model's
one request; per connection because a local model and a hosted one are not the same. The defaults
live in core next to `ai_parallel_default`, so the card and the tests agree.
**Overturned by.** The owner; or a provider whose limits are better read from its own answer.
**From.** D-080; the phase 4 brief.

## D-155 · 2026-11-24 · A plan is made only from a tab that holds what its file holds

**Decision.** "Split into notes…" refuses a tab that has not read its file again since another
program saved it: still loading, marked changed on disk, a file stamp that is not the one the tab
read, or, for a UTF-8 file, bytes that are not the tab's text. The toast says "{name} changed on
disk since this tab read it. Reload it first: the notes are made from the file on disk."
**Why.** Audit 4, A F1 (a release blocker): the notes were cut from the tab's text and the digest
taken from the disk, so a stale tab wrote notes of the old text and step 8 could put the newer
file in the Recycle Bin. Refusing costs a reload; guessing which text the owner meant could cost
the newer text.
**Overturned by.** The owner; or a plan that cuts its notes from the disk's bytes, not the tab's.
**From.** `docs/review-prompts/audit4/a-mdedit-core.md` F1; D-071.

## D-156 · 2026-11-24 · An undo that could not take everything out is "undo pending"

**Decision.** A record gets the state `undo pending` when an undo began and a link could not be
taken out of its library file, or the Recycle Bin would not take a note. Undo can be pressed
again and takes the rest out. Finish is not offered, and `runs::finish` refuses it. The run's row
in "AI runs…" says "partly undone".
**Why.** Audit 4, A F2 (D W4): a note the bin refused was left on disk, its line already gone,
the record said "undone", and Undo was refused from then on. The note was orphaned. A link that
could not come out marked the run `links pending`, the state of a run whose links never went in,
so Finish (offered for it by D-157) would have put links back into a run half undone.
**Overturned by.** The owner; or an undo that can always finish in one press.
**From.** Audit 4 A F2, A F3, D W4; D-064, D-070.

## D-157 · 2026-11-24 · A run whose links are pending is finished or undone from "AI runs…"

**Decision.** "AI runs…" offers Finish for a split or Markdown run that stopped, is still
writing, or has its links pending (`overlays::offers_finish`). When step 6 fails, the toast says
"The notes are written, but {file} could not be updated: {why}. AI runs can finish it or undo
it." This replaces the "Try again / Undo" that the plan's step table (4.3, row 6) named. The toast
has no buttons, and Finish is the "try again".
**Why.** Audit 3 C4, reopened as audit 4 A F3: the toast promised a Try again that nothing
offered, and Finish was offered only for a run that stopped, so a links-pending run could only be
undone.
**Overturned by.** The owner; or a toast with buttons (none of the app's toasts has one).
**From.** `docs/ai-library-plan.md` 4.3; audit 3 C4; audit 4 A F3.

## D-158 · 2026-11-24 · Undo keeps a note a tab holds with unsaved changes

**Decision.** Undo does not remove, or put in the Recycle Bin, a note that is open in a tab with
changes not saved (`recycle::SparingUnsaved`). The links are still taken out first, as always.
The note stays, the panel says "it is open in a tab with changes not saved: save or close it,
then Undo again", and the record is `undo pending` (D-156). Undo again takes the note out once
the tab is saved or closed.
**Why.** Audit 3 C6, reopened as audit 4 A F5b: the file went to the bin while its tab still held
the owner's edits, and the tab's next save would have made a stray file at the old path.
**Overturned by.** The owner.
**From.** Audit 3 C6; audit 4 A F5b; D-070.

## D-159 · 2026-11-24 · A file "Move the notes…" moves takes its place in the session with it

**Decision.** When "Move the notes…" moves a file, its entry in the recent files (in its order),
its caret place and its bookmarks follow it, as a rename's do, along with any tab open on it.
**Why.** Audit 4, A F11d: the tab followed but the session did not. The recent files then listed
a path that was gone, and the place and bookmarks were lost.
**Overturned by.** The owner.
**From.** Audit 4 A F11d; DESIGN 75 (`Docs::follow_move`).

## D-160 · 2026-11-24 · A question held for the page is dropped when the tab changes

**Decision.** In visual editing, a question the page asked while the pane held it back (the line
to place, a click's place) is given only while the document it was asked of is still in front
(`Visual::take_pending`). After a tab switch it is dropped, never asked of the new document.
**Why.** Audit 4, A F13: on the frame of a tab switch, the question held for the old document
was asked of the new one, before `follow_tab` cleared it. The new tab starts from its own caret
(DESIGN 72), so nothing is lost by dropping it.
**Overturned by.** The owner.
**From.** Audit 4 A F13; DESIGN 72.

## D-161 · 2026-11-24 · The library's writers keep a byte order mark, refuse what is not UTF-8, and never take the owner's `.tmp`

**Decision.** Every write of a library file by mdedit goes through
`mdshared_app::files::replace`. This covers the pane's writers through `library_attempt`, the
run's gate, "Add this file" and 4a's write to an existing group. `files::replace` uses a
temporary name of its own (`name.part`, then `name.<pid>.<n>.part`), keeps the file's
permissions, refuses a read-only file and leaves nothing behind when it fails.

The text is read by `library_text`:
- A UTF-8 byte order mark is set aside and written back.
- A file that is not UTF-8 (another code page, UTF-16) is refused with "is not UTF-8 text" and
  left as it is. The pane still reads and lists it.

Other rules:
- "Add this file" is shared `library::put::put_note`, mdview's writer (rule 8).
- The plan's preflight refuses a read-only group file, and one that is not UTF-8, before the
  first byte.
- "Edit a library file" makes `notes.md` with `files::create_new`, so it never writes the
  template over a file that is there.

The app's own files (the session, the macros, the saved prompts) stay on `write_atomic`.
**Why.** Audit 4, RB3 (D1, A F7, W3; audit 3 C9), F17 and F18:
- `write_atomic` wrote to `<name>.tmp`, a name the owner may use, and renamed it over the file,
  dropping its permissions.
- A BOM hid the group's heading from the writers: "Rename" did nothing without a word, and a new
  note dropped its `home:` line.
- A file in another code page would have been rewritten with every letter outside ASCII
  changed.
- A read-only group was found out only after the notes were on disk.
**Overturned by.** The owner; or library files that may be written in another encoding.
**From.** Audit 4 RB3, RB5 (D3), A F7, F17, F18; audit 3 C9; D-081 (shared first).

## D-162 · 2026-11-24 · A rewrite's record names files outside the library, and its undo names every file

**Decision.** A rewrite run's record holds the originals of files anywhere: a rewrite is run on
the owner's files, which are not in the library. D-072's confinement ("a record reaches no
further than the library folder does") therefore holds for the notes, the pictures, the group's
file and the folders a split or a Markdown run made. It does not hold for a rewrite's originals.
What guards a rewrite's undo instead:
- it puts a file back only while that file still holds what the run wrote (its SHA-256);
- it writes no path the record does not name;
- the question before it names each file it puts back: "Puts back the original of N files this
  run rewrote: …".

This narrows D-072 for rewrites; it does not replace it. **Waiting** for the owner.
**Why.** Audit 4, A F8: no entry said that D-072 does not hold for a rewrite. A rewrite cannot
be confined, because its files are wherever the owner keeps them. Its record therefore gives more
than write access to the library folder: whoever can write into a synced `.runs`, and knows a
file's exact bytes, can have "Undo this run" replace that file. The question did not name the
file, and now it does, so the owner sees what will be put back before it is done.
**Overturned by.** The owner; or rewrite records kept beside the files they rewrote.
**From.** Audit 4 A F8; D-072, D-074, D-076.

## D-163 · 2026-11-24 · No crash folder beside a settings file that names no folder

**Decision.** Crash reports go beside the settings file `MDEDIT_SETTINGS` names, in `crashes`,
only when the value has a folder in it. An empty value or a bare file name keeps no reports, as
a `--no-session` window or a shot keeps none.
**Why.** Audit 4, A F20: a bare `settings.ini` put `crashes` in whatever folder the program
started in, and an empty value put it in the current folder. Neither is a place anyone chose.
**Overturned by.** The owner.
**From.** Audit 4 A F20; CLAUDE.md rule 9; DESIGN 61.

## D-164 · 2026-11-24 · The question before a section goes grows with its words

**Decision.** "Take this section out of the library…" grows its card from the lines its question
wraps to, as the delete question does, from the same 196 floor. A card capped at the window's
height cuts its body at the divider rather than draw it into the buttons. Shot
`library-remove-long`.
**Why.** Audit 4, A F19: the question names the section, whose name can be as long as a file's,
and the fixed card ran its last lines through the buttons.
**Overturned by.** The owner, on looking at it (rule 6).
**From.** Audit 4 A F19; DESIGN 71's delete question.

## D-165 · 2026-11-24 · The library-folder check folds a `..` the disk cannot answer by its spelling

**Decision.** Whether a group's folder is the library folder (audit 3 A7) is decided by
`library_write::same_folder`:
1. Both paths go through `mdshared_app::paths::comparable`, which asks the disk where every part
   that exists leads.
2. Any `.` and `..` that remain are folded by their spelling. They can only follow a part that is
   not there, so no link can be crossed by folding them.

`home: Trip/..` is then the library folder on every system, whether or not `Trip` exists. This
does not touch D-072, which refuses any `..` in a record outright.
**Why.** Audit 4, A F14: the check compared text, so `home: Trip/..` passed. And on Linux and
macOS, `std::path::absolute` keeps a `..` that follows a missing folder, so `comparable` alone
still let it through there.
**Overturned by.** Shared `comparable` folding it (then the local fold goes).
**From.** Audit 4 A F14; audit 3 A7; D-072.

## D-166 · 2026-11-24 · "Find the file…" carries the note it was asked for

**Decision.** The answer of the file picker that "Find the file…" opens carries the note it was
opened for (`Picked::LibraryFile(Moving, …)`). The window no longer remembers which note a picker
is for.
**Why.** Audit 4, A F12: off Windows the picker answers later. Another "Find the file…" or a
re-read in between then wrote the found path into another note's link.
**Overturned by.** The owner.
**From.** Audit 4 A F12.

## D-167 · 2026-11-24 · A rewrite run larger than one record goes on in a second record

**Decision.** A record holds at most what undo reads back (`runs::RECORD_MAX`, 4 MiB). When the
next file's original would not fit (`runs::rewrite_fits`), the task window's record is closed as
done and the file begins a new record. A run then has one row in "AI runs…" per record, and each
row undoes its own files.
**Why.** Audit 4, RB2 (B2, D2): a run past 4 MiB wrote a record that could not be read back, so
none of the run could be undone. Two rows that each undo are better than one that cannot.
**Overturned by.** The owner; or a record format that holds more.
**From.** Audit 4 RB2, B2, D2; D-076.

## D-168 · 2026-11-24 · While a request is out, the task window keeps what it asked

**Decision.** While a request is out, the task window takes no key and no click that would
change what was asked: the task, the files, the prompt and the group stay as they were sent.
Stop, Cancel and the scrollbars still work. The answer is read as the task that asked
(`Asking.task`), not as the task the window shows. A window parked by "Show what is sent" comes
back as it was, with its task.
**Why.** Audit 4, B5 and B7: a click on the task switch while a filing request was out turned its
answer into a rewrite review, and a parked rewrite window came back as File them.
**Overturned by.** The owner.
**From.** Audit 4 B5, B7; DESIGN 83.

## D-169 · 2026-11-24 · A file review belongs to the window and the file it was asked for

**Decision.**
- **Discard and Copy result** leave the file as it was and untick it, and the run goes on with
  the next file (B3).
- **A review kept from a window since closed** writes its own file as a run of its own, done at
  once, and sends nothing; no other window's record takes it (B4).
- **Run**, while a kept review is waiting, shows that review again. **Run again** without its
  window keeps it (B10).
- **The file is read again when it is sent**, so a file edited after it was added goes as it is
  now (B12).
- **A rewrite that wrote nothing** leaves no record when the run ends (B6).
**Why.** Audit 4:
- Discard and Copy result asked for the same file again, so the window never moved on.
- A kept review applied later marked another window's file done and sent an empty instruction.
- From the waiting window the kept review could not be reached.
- An edited file went as its old text.
- An empty record listed a run that did nothing.
**Overturned by.** The owner.
**From.** Audit 4 B3, B4, B6, B10, B12; DESIGN 83.

## D-170 · 2026-11-24 · A rewrite counts what is ticked, needs an instruction, and cuts a digest on a character

**Decision.**
- The 20 files a rewrite takes are the ticked ones that can be rewritten. Unticking one frees its
  place, and a file the limit unticked is ticked again when the task changes (B13).
- Rewrite them with an empty box sends nothing, and the footer says "Rewrite them needs an
  instruction: type one, or pick a saved prompt." (B14).
- A file's digest for filing is cut at the last character boundary under `DIGEST_MAX` (RB1, B1).
**Why.** Audit 4:
- Unticked files counted against the 20.
- An empty instruction was sent, as the editor's own rewrite refuses it.
- A cut inside a character panicked, and the release build aborts on a panic (rule 11).
**Overturned by.** The owner.
**From.** Audit 4 RB1, B1, B13, B14.

## D-171 · 2026-11-24 · Every AI sort starts from the folders' plan

**Decision.** The import card keeps the folders' own plan (each file's sections, title, tick and
order) from before the first sort. Ask, Sort, a failure and **Keep the folders** all start from
it again, so "Keep the folders" gives back the folders' headings and ticks, not an earlier sort's.
Ticks changed on a sorted plan are dropped when the AI is asked again.
**Why.** Audit 4, B8: "Keep the folders" after a second Ask kept the first sort's sections, and
Add would have written headings the owner had just declined. The Failed stage's line, "the files
would still be added under their folders", was untrue in the same way.
**Overturned by.** The owner; or a sort that refines the last one rather than the folders.
**From.** Audit 4 B8; D-152, D-153. Made by the AI agent on `fix/audit4-ai`.

## D-172 · 2026-11-24 · A split answer belongs to the plan screen it was asked for

**Decision.** The answer of "Ask the AI…" on a plan is read only on a plan screen with the same
name and outline as the one that asked. An answer that arrives for another plan is dropped.
**Why.** Audit 4, B11: in "Split them", a plan written before its answer came opened the next
file's card, and the answer then cut that file with the first file's line numbers.
**Overturned by.** The owner.
**From.** Audit 4 B11; DESIGN 76. Made by the AI agent on `fix/audit4-ai`. The core's half is on
`fix/audit4`: a write cancels its plan's split that is still out, as `plan_close` does.

## D-173 · 2026-11-24 · Two section names are one heading when they differ in ASCII case only

**Decision.** In the AI sort's scheme, two section names are the same heading when they differ
only in ASCII case (`eq_ignore_ascii_case`), both where a twice-named section is dropped and
where the scheme is checked before "Sort N files". `Çay` and `çay` are two headings.
**Why.** Audit 4, B n1: the two places used two rules, so a scheme with `Çay` and `çay` was read,
then refused, until the owner renamed one. One rule, the one the library's reader uses, removes
the contradiction.
**Overturned by.** The owner; or a library reader that folds case beyond ASCII.
**From.** Audit 4 B n1. Made by the AI agent on `fix/audit4-ai`.

## D-174 · 2026-11-24 · "Requests at once" stays per connection, and a change of kind writes its default

**Decision.** "Requests at once" stays a setting per connection (D-154). When a connection's
preset is changed between a local model and a hosted provider, the new kind's default (1 or 3)
is written in its place. Adds to D-154; it does not replace it.
**Why.** Audit 4, B n4: a 5 set for a hosted service still applied after the preset was changed
to a local model, where the default would have been 1.
**Overturned by.** The owner; or the setting kept per preset.
**From.** Audit 4 B n4; D-080, D-154. Made by the AI agent on `fix/audit4-ai`.

## D-175 · 2026-11-24 · A Markdown note whose write makes nothing keeps its card and leaves nothing

**Decision.** In "Markdown note from a file" (phase 5), a write that started and made no note
counts as a failure. Examples: the name was taken by a file with other bytes, the folder could
not be made, the disk is full. The card stays with the AI's answer and says why. The run's
record, its log and the empty folders it made are taken away, so "AI runs…" does not list a run
that did nothing. A refusal that can pass on a second try (a tab saved, the AI turned on) keeps
the button. One that cannot (the source changed since its text was taken) disables it.
**Why.** Audit 4, C3: such a write lost the card and an answer that may have taken minutes, and
left a "done" record that made nothing. Shared `runs::write_of` still writes that record. mdedit
removes it until shared stops (D-180).
**Overturned by.** The owner; or shared not writing a record for a run that made nothing.
**From.** Audit 4 C3, C12; D-120. Made by the LIB agent on `fix/audit4-lib`.

## D-176 · 2026-11-24 · A note name taken while the AI answered gets the next free name

**Decision.** When the name a Markdown note was given on its card is taken by a file before the
write, the note gets the next free name (`name 2.md` …), as it would have had when the card
opened. It is never written over the file.
**Why.** Audit 4, C3: the answer can take minutes, and a refusal there threw it away.
**Overturned by.** The owner.
**From.** Audit 4 C3; D-075, D-120. Made by the LIB agent on `fix/audit4-lib`.

## D-177 · 2026-11-24 · A held note is held by what it is, and a moving drag takes no key but Esc

**Decision.** A press on a note row in the notes pane holds that note by what it is (its
`RowId`), not by its row's index, from the press to the release. Rows made again in between (a
finished read, a save) find it again. When it is gone, the release moves and opens nothing.
While a note is being moved, every key but Esc is swallowed. A drop beside the pane, at a row's
height, is on no row.
**Why.** Audit 4, C1, C2 and A F15: a key or a finished library read made the rows again during
a drag, and the release moved, or opened, whatever note then had the row's index. A drop over
the editor still moved the note.
**Overturned by.** The owner.
**From.** Audit 4 C1, C2, A F15; D-130. Made by the LIB agent on `fix/audit4-lib`.

## D-178 · 2026-11-24 · An import does not join a group of the same name with another home

**Decision.** "Add a folder to the library…" (4a) refuses a group that has the folder's name and
a `home:` other than the folder. The card names the group and its folder, and the write checks
again. This narrows D-132's "an existing group is joined" to a group whose home is the folder.
**Waiting:** the owner decides between refusing it and joining it with the card saying so. This
is the default until they answer. Decided, not built: the LIB agent's plan is to carry the
group's home in `Where`, refuse through `plan.blocked`, and check again at write.
**Why.** Audit 4, C4: such a group was joined silently, its notes went to the other folder's
group, and the card named the wrong folder. DESIGN 81 already said it is refused.
**Overturned by.** The owner.
**From.** Audit 4 C4; D-132; DESIGN 81.

## D-179 · 2026-11-24 · A file larger than the Recycle Bin holds is refused, not deleted for good

**Decision.** On Windows, before a file is handed to the Recycle Bin, its size is compared with
the bin's capacity on that drive (`MaxCapacity`). A larger file is refused with a reason, as a
drive with no bin is: undo keeps it and says why (D-156), and step 8 leaves the original where
it is.
**Why.** Audit 4, D4: Windows deletes for good a file larger than the bin can hold, and reports
it as recycled.
**Overturned by.** The owner; or a Windows call that refuses instead of deleting.
**From.** Audit 4 D4 (shared `platform/recycle.rs`); DESIGN 77. The refusal is tested; no real
bin quota was tried.

## D-180 · 2026-11-24 · What audit 4 leaves on purpose

**Decision.**
- **W11 is left.** It needs `jiff`, a new dependency, and rule 7 asks for the owner first.
- **W12 is left.** It cannot be checked on this PC.
- **W13 is kept.** The in-place button change stays, because both released apps draw it.
- **Two shared causes are left for the owner**, because changing them changes both apps:
  - a literal `%20` in a file name always reads as a space (C6);
  - `runs::write_of` marks done a run that wrote nothing (C3; mdedit works around it, D-175).
**Why.** Each one either needs the owner's word (a dependency, a change to both apps) or cannot
be verified here.
**Overturned by.** The owner.
**From.** `docs/review-prompts/audit4/PAUSED.md`; audit 4 report D.

## D-181 · 2026-11-24 · A row's menu closes when the rows under it are made again and its row is another

**Decision.** A row's menu in the notes pane can be left open while the rows are made again from
a finished read. It closes when the row at its place is no longer the row it was opened on (by
`RowId`), and stays open when the read left that row where it was (`App::library_build`, through
which every re-read makes the rows).
**Why.** Audit 4, A F16: the menu's items act on the row's index, so "Remove from the library"
took out the line of whatever note then had the index, with no question. Closing only when the
row changed keeps a menu the owner is reading from vanishing on every re-read.
**Overturned by.** The owner; or menus that carry what their row is, not its index.
**From.** Audit 4 A F16; DESIGN 71.

## D-182 · 2026-11-24 · A move between library files looks at the note's line first

**Decision.** "Move to…" and a drag between two library files read the note's line in its own
file before the new place is written. When that line no longer holds the note (the file changed
and the pane had not read it again), neither file is written, and the toast says "the note's line
in {group} has changed since the pane read it". The removal still checks again after the new
place is written. The line is still rewritten as `- [title](path)` in the new file (C12b, open:
keeping its own text needs a shared writer that inserts a given line, rule 8).
**Why.** Audit 4, C12a: the destination was written first and the source line checked second, so
a stale line number listed the note in both files, with the "half" toast. One read prevents it.
**Overturned by.** The owner.
**From.** Audit 4 C12a, C12b; D-130.

## D-183 · 2026-11-24 · An import refuses a same-named group kept in another folder, and joins one with no folder

**Decision.** "Add a folder to the library…" (4a) looks at a group that has the folder's name:
- Its `home:` is the folder picked, or a folder that holds it: the group is joined.
- It names no `home:`: it is joined, and the card's group line says "with no folder of its own".
- Its `home:` is another folder: the plan is refused, naming the group and that folder, and the
  card's group line names the group's own folder, not the one picked. The `home:` is read again
  at Add, so a group whose `home:` changed while the card was open is refused there too.

This replaces D-178's interim, which was decided and not built, with what is built. D-178's
question is still the owner's: they may have such a group joined with the card saying so.
**Why.** Audit 4, C4: such a group was joined silently, its notes went into the other folder's
group, and the card named the wrong folder.
**Overturned by.** The owner (D-178's question).
**From.** Audit 4 C4; D-178, D-132; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-184 · 2026-11-24 · An import leaves the library's own folder out, and says so

**Decision.** When the folder picked for "Add a folder to the library…" holds the library
folder, the walk leaves the library folder out (`library_left_out`), and the card's header says it
was left out.
**Why.** Audit 4, C5: picking the folder that holds the library offered the library's own
files, ticked, as notes. Added, a library file became a note of another group, and "Delete this
library file" then refused it.
**Overturned by.** The owner.
**From.** Audit 4 C5; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-185 · 2026-11-24 · An import leaves out a file whose link would not read back, and names it

**Decision.** A file whose line in a library file would not read back as that file (a `%20` in
its name, which the shared reader takes for a space) is left out of the import and named on the
card. The rest of the folder goes in.
**Why.** Audit 4, C6: one such name refused the whole folder at Add, without naming the file.
The reader's rule is shared, and changing it changes both apps (D-180), so the import works
around it.
**Overturned by.** The owner; or the shared reader keeping a literal `%20` (D-180).
**From.** Audit 4 C6; D-180; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-186 · 2026-11-24 · An import's walk is bounded, can be stopped, and waits its turn

**Decision.**
- The walk stops after 50,000 entries read (`MAX_READ`) or at a folder 64 deep (`MAX_DEPTH`).
  The plan of such a walk is refused with that reason, never written in part.
- "Add a folder to the library…" while a folder is being read stops that read, and the toast
  says so.
- A read that ends while Settings, another card, the AI panel, the task window or a dialog is
  open waits until it closes.
**Why.** Audit 4, C8 and C12h: the walk stopped only at 2,000 files taken, so a large tree with
few text files (a drive's root, a photo archive) was walked to the end. Nothing could stop it,
and its card opened over whatever was on screen when it ended. Its depth had no bound, and a
stack overflow on its thread would abort the app (rule 11).
**Overturned by.** The owner; the bounds if a real library outgrows them.
**From.** Audit 4 C8, C12h; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-187 · 2026-11-24 · An import's new group file is written once, whole

**Decision.** A new group's library file is made in one exclusive create (`files::create_new`)
holding the dry run's text: its heading, its `home:` and its links. A file that took the name
meanwhile is left alone, and the import is refused. There is no second write and no
`remove_own_file`.
**Why.** Audit 4, C9: the file was made with its heading and `home:`, and the links went in by a
second write, so a crash between the two left a group with no notes. `remove_own_file` covered
only a refusal.
**Overturned by.** The owner.
**From.** Audit 4 C9; D-161; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-188 · 2026-11-24 · An import refused at Add says why in its footer and keeps its button

**Decision.** When Add is refused at the write (a group file open with unsaved changes, a group
whose folder is elsewhere, a line that would not read back), the card stays open, the reason is
in its footer, and the button stays on. A second press can pass once the cause is gone.
**Why.** Audit 4, C4 to C9: the card kept what Add was refused with, and its comment said the
footer drew it, but nothing drew it, so Add seemed to do nothing. The refusals C4 and C6 added at
the write needed a place to be said.
**Overturned by.** The owner.
**From.** Audit 4 C4 to C9; DESIGN 81. Made by the LIB agent on `fix/audit4-lib`.

## D-189 · 2026-11-24 · A Markdown note refused at the write can be written on a second press

**Decision.** This extends D-175 and D-176 from the start of the write to its own refusals. In
"Markdown note from a file", every refusal at the write except "the source has changed" comes
back as a failure that can pass (`note_write_failed`). Examples: the links would not read back,
a tab holds the group with unsaved changes. The card stays with the AI's answer, the reason is in
its footer, and the button stays on. Only a changed source disables the button for good
(`note_write_refused`). A run that made no note still leaves no record (D-175), and a name taken
while the answer was out still gets the next free name (D-176).
**Why.** Audit 4, C3 and C12: `note_write_refused` disabled the button for good, also for a
refusal that could pass on a second try, so the answer could not be written.
**Overturned by.** The owner.
**From.** Audit 4 C3, C12e; D-175, D-176; DESIGN 82. Made by the LIB agent on `fix/audit4-lib`.

## D-190 · 2026-11-24 · The scheme's preview says what can be done at each stage

**Decision.** In "Sort a folder by AI" (phase 4), the last line of the preview beside the scheme
depends on the stage. While the scheme is shown (`Scheme`) it says "Rename, add or delete before
the files are sent". While the files are being sent (`Filing`) it says they are being sent and
that Stop brings the scheme back to change.
**Why.** Audit 4, the review of `import-folder-ai-sorting`: the line told the owner to change the
scheme at a stage where nothing could be changed.
**Overturned by.** The owner.
**From.** Audit 4; DESIGN 84. Made by the LIB agent on `fix/audit4-lib`.

## D-191 · 2026-11-24 · A rewrite record is measured in its longest state

**Decision.** This extends D-167. Whether a file's original still fits in a rewrite's record
(`runs::rewrite_fits`) is measured with the record in the longest state word it can be closed
with (`State::longest`), not the state it has when the file is added. A record that fits when
it is written then still reads back after any later state: done, stopped, undone, or an undo
that was refused (`undo pending`).
**Why.** The review of the audit 4 fixes, S1: the record was measured as `writing`. One that just
fit grew 5 bytes past `RECORD_MAX` when an undo was refused and closed it as `undo pending`, and
it could no longer be read, so Undo was gone for that run: the failure RB2 was about.
**Overturned by.** A record format that holds more, or a state word longer than the margin.
**From.** The review of the audit 4 fixes, S1; D-167; audit 4 RB2.

## D-192 · 2026-11-24 · Undo leaves what a later run names

**Decision.** Undo of a run leaves a note or a picture the run marked as its own when a run
started later names it in a record that is not undone. Its line stays too. The undo question
says how many ("2 files are a later run's and stay."), and the report lists them under "A
later run's, kept", each with why (`UndoPlan.later`, `UndoReport.later`). Only the records named
as started later are read, and not a rewrite's or a move's, which make no notes.
**Why.** The review of the audit 4 fixes, S2. A F9 marks the notes whose names are free as the
run's in its first record. A run that died before writing them left that mark; a later run of
the same plan then found the names free, wrote the notes and ended done. The dead run's undo
took them, and the later run's record said done with nothing on disk.
**Overturned by.** The owner; or records that know which run wrote a file by its digest.
**From.** The review of the audit 4 fixes, S2; audit 4 A F9 (D W5); D-069, D-070.

## D-193 · 2026-11-24 · A run's record keeps what its links did, and undo gives that back byte for byte

**Decision.** A run's record keeps, for each library file its links went into, the text the file
held before the run's first add and the digest of the text its last add left (`Record.added`).
It is kept only when the file holds exactly those links added to that text, and only while the
record still reads back with it. While the file still holds what the run left, undo puts the
text from before back, byte for byte: its blank lines, its line ends, a missing last newline
and a byte order mark as they were (`runs::with_removals_added`). A file changed since is undone
line by line, as before. A writer's gate opts in (`Gate::remove_links_added`, whose default is
the old `remove_links`); mdedit's does.
**Why.** The review of the audit 4 fixes, S3: C11's fix took out one blank line after the link,
right for one shape of file only. An owner's blank line at the end was eaten, a link put above a
heading left its blank, and a file with no final newline gained one. Recording what the add did
is exact for every shape.
**Overturned by.** The owner.
**From.** The review of the audit 4 fixes, S3; audit 4 C11; rule 8 (the old function stays for a
caller that does not opt in).

## D-194 · 2026-11-24 · The split's guard stays, with a test of its own

**Decision.** This keeps D-172. `split_asked_here`, which reads a split's answer only on the plan
screen with the name and outline it was asked for, stays, although every way a plan leaves the
screen now stops its split first. It has its own test, which answers a split asked for one
document while another's plan is open.
**Why.** The review of the audit 4 fixes, T2: after the merge the core's cancel stopped the
split before the answer came, so the guard could be made always true with every test passing.
Taking it out would leave one path between an answer and the wrong document's lines; the guard
costs one comparison.
**Overturned by.** The owner.
**From.** The review of the audit 4 fixes, T2; D-172.

## D-195 · 2026-11-24 · "File them" writes the group's file as every library writer does

**Decision.** This extends D-161 to the AI task window. "File them" asks `library_file_free` first,
so it is refused while the group's library file is open in a tab with changes not saved: the
file is not written, the window stays for the owner to save and press Add again, and the toast
says why. It reads the file through `library_text`, so a byte order mark is kept and a file that
is not UTF-8 is refused and left as it is.
**Why.** The review of the audit 4 fixes, W1: it read with `read_to_string` and wrote with
`files::replace`, and never asked whether a tab held the file. The tab's next save then met a
file changed on disk.
**Overturned by.** The owner.
**From.** The review of the audit 4 fixes, W1; D-161; audit 4 RB3.

## D-196 · 2026-11-24 · A long name gets a short temporary, and UTF-16 is found behind a UTF-8 mark

**Decision.** This extends D-161.
- `files::replace` gives a file whose name is too long to carry `.part` a short temporary of its
  own beside it, so such a file can still be replaced.
- `files::utf16_marked` finds a UTF-16 mark after a UTF-8 one too. Shared `put_note` and
  mdedit's `library_text` both use it, so a file that begins `EF BB BF FF FE` is refused as
  UTF-16.
**Why.** The review of the audit 4 fixes, its RB3 and RB5 nits: a name of 251 characters or more
could not be replaced on Windows (the old `.tmp` had the same limit one character later), and
the UTF-16 test looked at the raw bytes, so a UTF-8 mark hid the UTF-16 one.
**Overturned by.** The owner.
**From.** The review of the audit 4 fixes, nits RB3 and RB5; D-161.

## D-197 · 2026-11-24 · One way to make the rows again, and one library-folder check

**Decision.** This extends D-181 and D-165.
- Every rebuild of the notes pane's rows goes through `App::library_build`. A rebuild that takes
  a name box out first takes the row of an open menu before the box goes.
- `note.rs`'s two checks of a note's group compare by `library_write::same_folder`, as every
  other check of the library folder does.
**Why.** The review of the audit 4 fixes, its A F16 and A F14 nits: seven direct
`ui.library.build` calls were left, so D-181's "every re-read" was not true, and taking a name
box out moves every row under it. `note.rs` still compared with `same_path`, which `home:
Recipes/..` passes.
**Overturned by.** The owner.
**From.** The review of the audit 4 fixes, nits A F16 and A F14; D-181, D-165.

## D-198 · 2026-11-24 · What the review of the audit 4 fixes leaves

**Decision.**
- **B5 is left.** A drop or the picker's answer still adds files while a request is out. The
  files are appended, so every index the request holds stays right, and what was asked does not
  change; D-168 keeps the task, the prompt and the group, which would change it.
- **RB5's stamp is left.** A write of the same size inside the clock's step is not seen. It is
  the stamp every caller uses.
- **RB2's cost is left.** `rewrite_fits` serialises the record once per file, on a click of
  Apply, not on launch, a key or a scroll.
- **D4 without `MaxCapacity` is left.** Windows' default share is not a fixed number to check
  against, and the files that go to the bin are text files far below any drive's share.
- **mdview's E5, E7, E8 and E12 nits are left**, with their reasons in mdview's `HANDOFF.md`:
  the first Ctrl+P after a read resolves the notes on the UI thread (1.6 ms for 400); a refused
  tick keeps the page still once (a protocol change); the zoom view's scale rule and the Notes
  switch a frame late are as decided.
- **Two test-only switches** stand in for what no test can stage on disk: shared's
  `runs::DIES_AT` (A F9), a constant false in a build, and mdedit's `plan_write::REFUSE_LINKS`
  (the review's T4), compiled into the tests only, which refuses the write of a run's links as
  a race would.
**Why.** Each is either a cost off the paths the budgets measure, a guess, or a change to both
apps' protocol.
**Overturned by.** The owner.
**From.** `docs/review-prompts/audit4/FIXES.md`, "The review of the fixes".

## D-199 · 2026-11-24 · A place put back with word wrap never opens past the end

**Decision.** When a file's place is put back (opened again, or at launch from the session) with
word wrap on, the top is lowered on the first layout until the last row is no higher than the
view's bottom, as without wrap. It is done once: scrolling by hand with wrap still goes on until
the last row is at the view's top (section 24), and nothing else about the place changes.
**Why.** The owner: a 119-line file reopened with its last line halfway up the window and empty
space below. A place saved in a shorter view (a split, a smaller window) was put back as it was,
because only the layout without wrap clamps the top. Clamping every wrapped frame instead would
take away the scroll past the end that wrapped scrolling has had since phase 4.
**Overturned by.** The owner; or the owner asking that wrapped scrolling stop at the end too, which
would make the one-shot fit the clamp of every frame.
**From.** The owner's report and screenshot, 2026-11-24.

## D-200 · 2026-11-25 · A fourth task, Write notes, writes notes from pictures and text

**Decision.** Write notes writes one or many Markdown notes, in as many groups and sections as needed, with the pictures copied into `pictures\` in each note's folder and embedded and described in it. Pictures are sent only by this task, only after a button that says so. Completes D-078.
**Why.** The owner: give it images and have it make markdowns, multiple or single, in as many trees as needed, with the pictures linked inside.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-201 · 2026-11-25 · Look, then arrange

**Decision.** The pictures are looked at four to a request (the model says what each shows); the notes are arranged in a separate text-only request that places pictures by number. The app writes every picture path; the model never does. Arrange again sends no picture.
**Why.** The owner chose the recommendation: any number of pictures, a failure costs four, a retry sends none.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-202 · 2026-11-25 · A picture's file name is sent, never its folder

**Decision.** With each picture its file name goes, never a folder or path.
**Why.** The owner chose the recommendation: names tell the model the order.
**Overturned by.** The owner, if names prove private.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-203 · 2026-11-25 · The picture limits are settings, with the plan's defaults

**Decision.** 100 pictures a run, 4 per request, 1568 px on the long side (2576 for small print), 3.5 MB each as sent are defaults the owner can change in Settings > AI, as are the other per-run limits of the AI tasks (files per request, the rewrite's 20 files and 200 KB). Each is clamped to a safe range.
**Why.** The owner: configurable, and other similar things configurable too, with the recommended defaults.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-204 · 2026-11-25 · File them never files a picture

**Decision.** A picture is never a library entry of its own: File them leaves pictures out, with a row that points to Write notes. Replaces D-050 and the listed-beside-it half of D-079.
**Why.** The owner called a picture listed as itself not useful, and chose the recommendation.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-205 · 2026-11-25 · New notes are reviewed as whole notes

**Decision.** Write notes' review shows the proposed tree and each note as it will read (and as Markdown), with ticks and renames, not change by change.
**Why.** There is no before to compare; the owner chose the recommendation.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-206 · 2026-11-25 · What is sent is a card

**Decision.** For the task window, Show what is sent is a card in the window, each picture as it goes then each request's text, with Open the text in a tab.
**Why.** The owner chose the recommendation.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-207 · 2026-11-25 · One command, AI task...

**Decision.** AI task on this file... and AI task on your files... become one command, AI task...; the document in front is the first line of the window's Add menu, never added by itself. AI task on this file... stays only where the pointer names a file (a tab's menu, a pane row). A note, a section or a group of the Notes pane has the AI task in its own menu; a section or group means every note under it.
**Why.** The owner reported the two commands as doing the same thing and chose the recommendation.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-208 · 2026-11-25 · Selecting several rows waits

**Decision.** Ctrl and Shift selection in the Notes pane and the Files pane is not built until the owner asks after using one row.
**Why.** The owner chose later.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-209 · 2026-11-25 · File them copies files in by default

**Decision.** File them has Link them, Copy them in and Move them in; Copy them in is the default. A file's pictures inside its own folder travel with it, links kept; others are linked where they are.
**Why.** The owner asked that Markdown files be copied or moved like pictures, and chose copy as the default.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-210 · 2026-11-25 · Undoing a move in may write outside the library

**Decision.** Undo of Move them in puts each file back at its recorded path only, only while that path is free, only the bytes the run moved. A named exception to D-072.
**Why.** Without it a move cannot be undone; the owner said yes.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-211 · 2026-11-25 · After a run, the first written note opens with its preview

**Decision.** After a task writes notes the first opens in a tab with the preview; a rewritten file that is open is re-read at once; a setting turns the opening off.
**Why.** The owner reported no preview after an AI task and chose the recommendation.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-212 · 2026-11-25 · The engine speaks protocol 2 and shrinks pictures

**Decision.** proto::VERSION becomes 2 with images in a run; the engine reads, resizes and strips metadata from each picture itself with the jpeg-encoder crate (approved by the owner, D-078's condition); the copies in the library are untouched. mdedit reads the engine's version and sends no picture to an engine of version 1. HEIC, AVIF, TIFF and SVG are not sent.
**Why.** The owner said yes to phase V and the crate.
**Overturned by.** The owner.
**From.** The owner's answers to `docs/ai-pictures-plan.md` section 18, 2026-11-25.

## D-213 · 2026-11-25 · A Claude Code run loads no MCP server

**Decision.** Every Claude Code run of the engine, text or pictures, adds `--strict-mcp-config` (with no `--mcp-config`) to `--tools ""`, so the model has no tool at all, not even the MCP servers of the user's own Claude Code configuration.
**Why.** Phase V0 found that `--tools ""` turns off the built-in tools only: the run's `init` line listed about fifty MCP tools from the user's configuration. The engine's design has always been that a run can only answer with text. With the flag the same picture was read the same way and no tool was listed.
**Overturned by.** A Claude Code release where `--tools ""` covers MCP tools, or where the flag goes away.
**From.** `docs/measurements/2026-11-25-v0-pictures.md`.

## D-214 · 2026-11-25 · The task window's settings are a page of their own, "AI tasks"

**Decision.** D-211's choice ("After a run, open": first note and its preview, first note only,
nothing) and D-203's three limits (files in one filing request 1 to 200, default 40; files in
one rewrite run 1 to 100, default 20; the largest rewrite 10 to 2,000 KB, default 200) are a
third AI page, "AI tasks", between AI rewrite and Updates. The picture limits join it with V3.
A split opens its first note and leaves the preview as it was; a Markdown note from a file opens
with its preview; File them opens nothing and puts the Notes pane on its first line.
**Why.** On AI rewrite the four rows made the page 33 px taller than the default window, where
every page must fit (the settings layout test); a page of their own also says they belong to the
task window, not to the rewrite of the open document. The split rule is the plan's (4.4).
**Overturned by.** The owner, by looking at the shots `settings-ai-tasks`.
**From.** Phase O of `docs/ai-pictures-plan.md`.

## D-215 · 2026-11-25 · Copy them in: the copies, their record and their undo

**Decision.** THE FILES on "Copy them in" (D-209) copies each file into the folder its group and
section give it, before the library's lines are written; the lines lead to the copies. A file
inside the library's folder or the group's home is linked where it is. A name taken by other
bytes gets `-2` and on; the same bytes are linked and not written again. The run's record is a
new kind, `copies`: undo removes a copy of any extension only while it is what was written and
no library file lists it, and a picture copy only while its original is unchanged where it was.
If the lines cannot be written, the copies are taken away at once. The plan face says "copied in"
or "linked where it is" on each row; the picture count is in the report, not on the row.
**Why.** The plan's rules (4.3, section 10), with nothing of the owner's changed. Counting the
pictures on the row would read every Markdown file at each draw.
**Overturned by.** The owner, by looking at the shots `task-files-copy` and `task-files-link`.

## D-216 · 2026-11-25 · A script in the library opens as text

**Decision.** A note of the library whose file is of a kind that runs (`.sh`, `.js`, `.bat`,
`.ps1` and the rest of `PROGRAMS`) opens in a tab when it is text, like any text file; only a
program's bytes, or one that cannot be read, are shown in its folder. Nothing is ever started.
This replaces phase F's rule (DESIGN 85, 2026-11-25) that showed every such file in its folder.
**Why.** Fable's review of the milestone: before phase F a click opened a script in a tab, and
the plan (section 14) says everything but pictures and documents "opens in a tab as now". A
tab runs nothing.
**Overturned by.** The owner.

## D-217 · 2026-11-25 · A copy stays while its original is gone

**Decision.** Undo of "Copy them in" removes a copy of a file only while the record names the
file it was copied from and that file is where it was with the digest it had; otherwise the
copy and its line stay, as a picture's copy already did. The record says so in `"copied"`.
Folders made above the group's home are not the record's. This adds to D-215, whose undo
removed a copy whenever it was the bytes written and nothing listed it.
**Why.** Fable's review of C1: the owner may have deleted or changed the original after the
copy was made, and then the copy is the only one; undo is the one thing that deletes.
**Overturned by.** The owner.

## D-218 · 2026-11-25 · What Move them in moves, and what it leaves

**Decision.** Move them in is a copy, then the original to the Recycle Bin, never a rename. An
original stays (copied only) when it is on another drive, changed since it was copied, listed by
a group, or linked to by a library note outside the library's folder and the group's home; a
picture stays when another file beside it or listed by the library shows it. Library notes inside
that reach are rewritten to lead to the copy; nothing else on the disk is looked for, and the
footer says so. Undo follows D-210.
**Why.** Every step can be undone or leaves both files: a copy that failed half way never loses
the original, the bin holds what was taken, and a note undo could not give back is never changed.
**Overturned by.** The owner.

## D-219 · 2026-11-25 · Move them in: a picture follows its files, a tab's unsaved work is never moved

**Decision.** Replaces nothing; tightens D-218 after Fable's review of C2. A picture goes only
when every file of the run that shows it goes. A file or a library note open in a tab with changes
not saved is never moved or rewritten, by the move or by its undo; what such a note links to stays.
A move whose record could not be read back is a copy. Undo names each file it puts back, puts back
only a file of its copy's kind whose copy the record made, and keeps a copy that a note it kept
still leads to.
**Why.** Each of these left a file showing or leading to nothing, wrote under an open tab, or let
a record name any file anywhere for undo to create.
**Overturned by.** The owner.

## D-220 · 2026-11-25 · Move them in leaves an original the library already lists

**Decision.** Tightens D-218 and D-219. A file of a move whose very bytes the library already holds and lists is not moved: its original stays where it is, and so does the picture it shows. The toast says "the library lists the same file already: left where it is". The rest of the run moves.
**Why.** Fable's re-review of C2: such a file gets no copy from the run, yet its original went, and the record named a copy the record never made. `Reach::of` then refused the whole record, so no file of the run could be put back.
**Overturned by.** The owner.

## D-221 · 2026-11-25 · Pictures go to Claude Code; Codex waits for one try by hand

**Decision.** Written as D-214 on the engine's branch and numbered again when it was merged, since D-214 was taken. Claude Code is sent pictures as stream-json image blocks on stdin, the text last. The engine can send Codex pictures (`--image` per file, then `-- -`), but the window offers Codex no pictures until one made-up picture has been read through it by hand. The two APIs are sent the documented shapes; each is proven the first time a key is used.
**Why.** V0: Claude Code read "V0 TEST 42" exactly. Codex's account was over its usage limit, so no model saw the picture; and Codex does not refuse a missing image file before the turn, so the engine checks its own files first. No API key was available to the session.
**Overturned by.** A by-hand try that fails (that connection is offered no pictures, plan section 6), or one that works (Codex is offered them).
**From.** `docs/measurements/2026-11-25-v0-pictures.md`.

## D-222 · 2026-11-25 · The engine keeps its own picture readers, and its Codex folders are swept by a run

**Decision.** For phase V1, the engine keeps its own BMP reader instead of moving the editor's DIB reader into `mdedit-core`, as plan section 7 said. It also has its own base64 writer of a dozen lines. A Codex run with pictures first removes picture folders that earlier runs left in the temp folder (`mdedit-ai-pictures-*`, older than six hours); the plan said this would happen when the engine starts. D-220's toast reads "the same file is in the library already: left where it is", because the run's own line may be the one that lists it (Fable's third look at C2).
**Why.** The engine must not depend on `mdedit-core`, which brings ropey, regex and the rest into a program that only talks to providers. Neither the BMP reader nor the base64 writer needs a new package. Sweeping when the engine starts would put file work on every start, for a folder that only Codex runs make. Six hours is far longer than any run.
**Overturned by.** A shared crate that both programs can depend on lightly.

## D-223 · 2026-11-25 · A note's body keeps live only what the app wrote again

**Decision.** Replaces the line-by-line cleaner of DESIGN 91 (phase V2). On a line of a note's body, only three things written by the model stay live:
- a fence at the line's first column, whose lines go as they are;
- a code span that closes on its own line;
- the pictures and links the app writes again from checked parts.

Every other `[`, `]`, unclosed backtick, `!` before a link, and `<` is escaped, so a link reference definition is never one. Indented lines are read like any other. A link's address is one plain token, with no title. A link's words are escaped whole. The work is linear in the line. A picture's name escapes `#`, `?`, `%` and `\` in its address. "One per picture" numbers a title on a 40-character base, at most 101 times. The arrange request is given a picture's whole text on one line.
**Why.** Fable's review of V1 and V2. A parser reads blocks and paragraphs, not lines, and six inputs it found put a remote picture or a tag live in a note. Among them: an indented line under a list, `!!`, nested words, a definition, an address with a space, and a backtick or fence that spans lines. Two long titles alike looped for ever. A line of brackets took time in the square of its length.
**Overturned by.** A CommonMark parser in the build to check against. Its test-only use was refused under rule 7 for now, so each case is tested by its exact output.

## D-224 · 2026-11-25 · What is kept of a picture is listed, not what goes

**Decision.** Replaces the details lists of DESIGN 90 (phase V1). When "Remove location and camera details" is on:
- **JPEG:** keeps APP0, APP2's colour profile and APP14; every other APPn, every comment, and anything after the end of the image goes.
- **PNG:** keeps its image, colour, transparency, density and animation chunks; any other chunk goes.
- **GIF:** loses its comments and application blocks (but the loop count) and what follows its end.
- **An animation whose blocks cannot be walked:** refused, with the reason and the option to untick.
- **An animated PNG:** goes whole like a GIF, never flattened to its first frame.

**Why.** Fable's review of V1. A phone's motion-photo video and a second picture's EXIF followed a JPEG's end. Content credentials and unknown chunks were kept. GIFs were never stripped. An unreadable animated WebP was sent as it came.
**Overturned by.** The owner.

## D-225 · 2026-11-25 · `sent` is said as the request leaves; "no pictures" is the server's own words

**Decision.** Replaces the order of DESIGN 90.
- **`sent`:** the engine says it when the sender lets the request go: the HTTP request is made, or the CLI process has started. It is never said for a run that failed first.
- **"This model does not read pictures":** said only for a 400 or 422 whose server says, in its own words, that the model takes no images. The model's and the host's names are not read. A refusal of one picture (too large, a format) keeps its message. The server's words stay in the sentence.
- **Codex picture folders:** swept also when the engine starts, on a thread of its own. Their names carry a counter.

**Why.** Fable's review of V1:
- a run with no model chosen had a `sent` record of pictures that never went;
- a host named `images…`, a model named `…-vision`, or "image too large" read as no vision;
- a killed engine's folder waited for a next Codex run.

D-222's reason against sweeping at start (file work on every start) is met by the thread: the greeting does not wait for it.
**Overturned by.** The owner.

## D-226 · 2026-11-25 · Write notes: what a run keeps, and the text files it does not read

**Decision.**
- **Looks kept.** A picture's look is kept for the window's next Send while the instruction is
  the same and, when "Write out the text" is on now, it was asked with it. Otherwise it is asked
  again. "Try it again" after either changed starts the run anew.
- **A look's answer that leaves a picture out** fails that picture (its own batch, to try again
  or go on without); one that names none fails its batch whole. No batch without a picture is
  sent.
- **Text files** take no part when no request reads them: with the AI off (the pictures alone
  make the notes) and with One per picture. Their rows say so; the button and the summary do not
  count them; text files alone with the AI off are refused with the reason.
- **"One note per picture instead"** after a failed arrange applies to that window, not the
  setting.

**Why.** Fable's review of V3: a second Send arranged with no picture, the batches a failure kept
from leaving were lost, looks asked without the text were reused for a run that wanted it, and
the button named files no request read.
**Overturned by.** The owner.

## D-227 · 2026-11-25 · A pasted picture is a temp file that goes with its window, and is always copied

**Decision.** Ctrl+V adds the clipboard's picture only on Write notes and only when the clipboard
has no text (a spreadsheet's cells offer both; the text goes to the field). It is saved under
`%TEMP%\mdedit-pasted\` because the engine reads pictures from a path. It is removed when the
window closes, and any left older than a day (a crash) when a picture is pasted. A note never
links one where it is: it is copied beside the note even with Copy off.
**Why.** The plan held it in memory until the write, but the engine needs a file; Fable's review
of V3 found the files were never removed.
**Overturned by.** The owner.

## D-228 · 2026-11-25 · The plan of Write notes lives in its window, for now

**Decision.** Replaces, for this release, plan section 15's "Plan ready" waiting in the Notes
pane. Esc and Back on the plan card go back to the task window, whose button reads "Review the
plan". Closing the window throws the plan away: Cancel or Esc on a window that keeps one says so
once, and closes the second time. "Arrange again…" keeps the plan before it until the new one is
read, and gives it back if the request fails or is stopped. Its instruction is its own; the
window's, which the looks were asked with, is not changed. The throw-away button is "Discard",
with Back beside it.
**Why.** A plan outside its window would outlive the window's pasted pictures and its looks;
keeping it in the window is the smaller change. Fable's review of V4 found the plan lost on a
failed "Arrange again…" and the looks thrown away by its instruction.
**Overturned by.** The owner asking for "Plan ready" in the Notes pane.

## D-229 · 2026-11-25 · "What is sent" for Write notes is a card, and a picture's wholeness is said once

**Decision.** On Write notes, "Show what is sent" is a card over the window with a tab per
request: each look's pictures as sent and its text word for word, the arrange's text with the
sections. "Open the text in a tab" is kept. The other tasks keep the text tab. "A picture is
sent whole: everything visible in it, a password or a face included." is said by the first window
of Write notes with a picture and the AI on, once ever (`ai_pictures_told`), in a band above the
button.
**Why.** Plan section 13: pictures cannot be shown in a text tab, and what a picture gives away
is not in its file's name.
**Overturned by.** The owner.

## D-230 · 2026-11-25 · A run of Write notes is a record of its own kind, and undo keeps what a kept note shows

**Decision.** Shared `runs.rs` gains `Kind::Notes` (written "notes", an addition: no other kind
changes). Its undo checks no source file; a copy goes only while it is the bytes written, its
original (when it names one) is there unchanged, and no note undo kept shows it, decided from the
kept notes as they read at undo. A pasted picture's copy names no original. Every planned copy is
in the record from its first save, and each folder before it is made. Further:
- with Copy off, a picture on a network share is copied, as a pasted one is, never linked by a
  `file:///` address that would not lead to it;
- a note path already taken refuses the run (split's "already there" is not used);
- a failed copy leaves a line in its note saying so;
- when no note was written, or a pasted picture's copy failed, the window stays open.

**Why.** V5 first recorded a notes run as a Markdown run with a faked source, so undo refused
when the owner changed the first copy and could break a kept note's picture; Fable's review of V4
and V5 found a crash during the copies left files no record owned, a pasted picture lost when its
copy failed, and a share's pictures linked wrongly.
**Overturned by.** The owner.

## D-231 · 2026-11-25 · The release carries its full notes as an asset for Hub

**Decision.** From the next release the `publish` job copies the release text (the file the
GitHub release body is made from) to `release-notes-<version>.md`, checks it is at most 64 KiB,
passes `-NotesFile release-notes-<version>.md` to `tools/write-hub-txt.ps1` and uploads it as the
seventeenth asset. `tools/write-hub-txt.ps1` is copied again from Hub at `13f418f` (fixes: the
5.1 `-FilesJson` read, notes limited in bytes, relative paths with a space, matching the Rust
parser). `hub.txt` keeps its one-line `notes`.
**Why.** Hub's release-notes page fetches the full notes from the `notes.file` asset named in
`hub.txt`, so it can show more than the one line.
**Overturned by.** Nothing yet. Replaces nothing; it adds to D-098.
**From.** The owner's request for Hub, 2026-11-23 (written then as a D-102 on the branch
`hub/notes-file`, renumbered when merged); merged on the owner's word, 2026-11-25.

## D-232 · 2026-11-25 · One animator for the window; menus fade in as they open, closing is instant

**Decision.** mdedit takes up shared's motion (shared `main` `48eb3ce`). One `Animator` per window
(`bins/mdedit/src/motion.rs`): `compose` begins and ends its frame, and the deadline it gives is a
timer in `timers` that is cleared when it fires; nothing moving, no deadline, no frame. Whether
anything moves is decided in `Motion::policy` alone: never in a shot or a test, never with the
Animations setting off (D-233), and otherwise as the system asks (`motion_reduced`, read and
watched with `watch_motion_reduced` (called on a short helper thread, since it can wait
up to 5 s for its hidden window) from the first menu that could fade, not at launch, and read
again when the window gains the focus).
A menu, context menu or submenu fades in and drops 6 px into place by `anim::document::MENU`
(167 ms, decelerating), the one place its timing is set; closing stays instant, and the word
completion list is never animated. While a menu enters, a frame that only moves it puts back the
pixels that were under the menus and draws the menus on them, so only the menus' presence bounds
are drawn and presented; a frame where anything else changes draws everything under them, as
before. The fade blends with the frost key (`Painter::set_frost_key`), so a menu over frosted
chrome fades as the compositor shows it. The menus' damage is their `presence_bounds()` in place
of `rect().inset(-20)`; the completion list keeps the old bounds.
**Why.** STATE's "In hand": the menu open fade first, with the budgets measured before and after
(`docs/measurements/2026-11-25-menu-fade.md`). The watch is a thread and a hidden window, so it
waits for a menu.
**Overturned by.** The owner, on looking at it; or a second thing that moves, which joins the same
animator with a group of its own.

## D-233 · 2026-11-25 · An Animations setting, on by default

**Decision.** Settings › Appearance gains one switch, "Animations" (`animations` in
`[preferences]`, on by default): off, every motion is instant, by the same path as a shot
(`Policy::Never`). The system's wish for less motion still makes it instant while the switch is
on. One switch, no setting per kind of motion. Its help says "Menus fade in as they open. Off, or
when the system asks for less motion, nothing moves." and wraps at 520 px.
**Why.** The owner (2026-11-25, through the coordinator): "ADD one setting to mdedit:
'Animations', a single on/off toggle in Settings, ON by default"; "One toggle only, no per-kind
settings." D-232 had left the switch to the owner.
**Overturned by.** The owner.

## D-234 · 2026-11-25 · The dependency changes of the pin at shared main 48eb3ce are accepted

**Decision.** Moving the shared crates from `ac9fde1` to `48eb3ce` changes `Cargo.lock` by two
things and no more: a new package `libloading 0.9.1` (registry, depends on `cfg-if` and
`windows-link`), which `mdshared-fetch` now pins exactly (`=0.9.1`, shared `31d9602`), with
`libloading 0.8.9` kept for the crates that ask for it; and a dependency edge from `mdshared-text`
to `zune-jpeg`, a package already in the lock (`mdview-render` and `mdedit-ai` use it). Every other
change in the lock is the shared crates' `rev`. The Windows release exe went from 10,045,440 to
10,066,944 bytes (+21,504) with the pin alone, every shared change included; the menu fade and the
setting add 32,256 more (10,099,200).
**Why.** The owner (2026-11-25, through the coordinator), on these two changes: "accept". Rule 7
asks for a new dependency to be priced; this one comes with shared, not from mdedit.
**Overturned by.** The owner.

## D-235 · 2026-11-25 · Menus enter in 117 ms; the watch starts once the window settled; a shot can stop a menu part way in

**Decision.** The menus' entrance is `Motion::tween(117 ms, fluent::DECELERATE)` (`MENU_IN` and
`MENU` in `bins/mdedit/src/motion.rs`, the one place), in place of `anim::document::MENU`'s
167 ms that D-232 used; the drop and the curve are unchanged, closing stays instant. The
reduced-motion watch (`watch_motion_reduced`, still on its helper thread) starts in
`about_to_wait`'s settled block, once the first frame is out and only when motion may run, in
place of D-232's "from the first menu that could fade" (which stays as the fallback when the
setting was off at settle). `--menu-fade-ms MS` (with `--shot` and `--menu`, at most 1000 ms)
renders a menu part way in, its clock stepped 16 ms at a time: the shots `menu-main-fade` and
`menu-main-fade-dark`. The release exe of the branch is 10,103,808 bytes: +58,368 over main
(10,045,440), +36,864 over the pin alone (10,066,944); D-234's 10,099,200 was an earlier build of
the branch.
**Why.** The owner (2026-11-25, through the coordinator), on 117 ms against 167: "this is
better". The settled watch: Fable's review of the branch, so the system's answer (Linux's portal
on its helper thread) is in before the first menu, and nothing is added to the first frame. The
shot: the owner approves by looking, and a menu at rest does not show the fade.
**Overturned by.** The owner.

## D-240 · 2026-11-25 · Settings opened from the task window hides it until Settings closes

**Decision.** "Open AI settings" from the AI task window (or its plan card) hides the window while Settings is open: it neither draws nor takes a key, a click or the wheel, and keeps all its state. When Settings closes the window comes back with the connection, its name and the limits read again, and its pictures measured if the AI is on now.
**Why.** The hand-driven run of 2026-11-25 (finding 1): Settings was drawn under the window, which took the clicks, so Settings looked dead and only Esc got out. Hiding the window is the smaller change in the overlay order, which another branch is also changing.
**Confirmed.** The owner, 2026-11-25: "Yes, keep them".
**Overturned by.** The owner, preferring Settings drawn over the dimmed window.

## D-241 · 2026-11-25 · Esc in the task window leaves a field first, and says once what closing drops

**Decision.** In the AI task window, Esc in a field with words in it (the instruction, the section, the new group's name) leaves the field; an empty field is no work to lose and Esc goes on as below. Then Esc stops a request, closes a list, and, on a window that holds files or words, says once in the window what closing drops ("Esc again closes the window, and the 3 files and the instruction in it go with it."); any other key or click takes that back, and the next Esc closes. Cancel closes at once. A kept plan of Write notes still says its own warning (D-228). This replaces DESIGN 83's "Escape stops it first, then a second Escape closes".
**Why.** The hand-driven run (finding 2): Esc in the group-name box, whose hint says "Esc leaves it", closed the whole window and lost the files and the instruction. Asking once was chosen over keeping the setup for the next open because the window has no way to remove a file, so a setup kept for ever would come back unwanted.
**Confirmed.** The owner, 2026-11-25: "Yes, keep them".
**Overturned by.** The owner, if the setup should be kept for the next open instead.

## D-242 · 2026-11-25 · Write notes goes on only with something to make notes of; One per picture instead is for that plan

**Decision.** After a failed look, "Go on with N" counts the pictures looked at (kept from an earlier Send too) and those still to send; it is offered only when that is more than none or a text file takes part ("Go on with the text only"). No arrange request is sent with no look and no text. A note is made only of a picture that was looked at. "One note per picture instead" after a failed arrange makes that one plan one note per picture: the window's How many and the setting stay as they were, so a text file keeps its tick. This replaces D-226's last point (it applied to the window). The plan card counts the requests answered apart from those that failed.
**Why.** The hand-driven run (findings 3, 9, 19): "Go on with 0" sent an arrange of nothing, which failed, and "Try it again" then asked only the arrange again, so the run was stuck; the window's How many changed silently and unticked the text file; a failed request was counted as answered.
**Overturned by.** The owner.

## D-243 · 2026-11-25 · Back on a rewrite's review; a split plan closed unwritten keeps its file ticked

**Decision.** A file's review in the task window (Rewrite them) has Back: the review goes, nothing is written, the file stays ticked and the run waits for Run; the files rewritten before it stay so. Discard is unchanged. A split's plan opened from the window and closed without writing (Cancel, Esc) brings the window back with the file still ticked; the plan card itself is shared and keeps the word "Cancel", which acts as Back.
**Why.** The hand-driven run (finding 4): Rewrite's Discard on the last file ended the run and closed the window, and Split's Cancel came back with the file unticked; neither had a way back to the setup as it was.
**Confirmed.** The owner, 2026-11-25: "Yes, keep them".
**Overturned by.** The owner.

## D-244 · 2026-11-25 · The task window says its messages in itself, reopens on its last task, and grows

**Decision.**
- What the window says about something done in it ("Choose the group…", "Stopped.", a group that could not be made, a write refused, the kept plan's warning, a pasted picture) is a line over the foot of its list while it is open, not a toast; the next key or click takes it away. A message said as the window closes stays a toast.
- "AI task…" opens on the task the window was on when it last closed (`ai_task` in the settings; File them until then). "AI task on this file…" and the Notes pane keep their own rules.
- The card grows with the window: 200 px of the window either side and 48 above and below, from 880 × 704 up to 1240 × 1000.
- Write notes' Files… lists pictures with the text ("Pictures and text"); the other tasks keep "Text and code".
- "Show what is sent" for the other tasks stays a text tab (D-229), and closing that tab brings the window back. Its first line says "would send" before any request and "sends for the files ticked now", with the count made, after.
**Why.** The hand-driven run (findings 5, 6, 7, 10, 11): toasts far from the dialog, a window always on File them, a small card in a big window, pictures hidden by the dialog's filter, and no way back from the tab but the command.
**Confirmed.** The owner, 2026-11-25: "Yes, keep them" (the last task remembered, File them the first time; the card up to 1240 x 1000).
**Overturned by.** The owner.

## D-245 · 2026-11-25 · The task window's button and its words

**Decision.** The primary button reads "Make the plan for N files" (File them and Split them, the AI on or off), "Rewrite N files", "Add N to the library"; with no file it has no count, is off, and the footer says why ("Tick a file to take part, or add one with Add…"); "Add to the library" is off with no group, saying "Choose the group the files go to first.". On the plan face, files that went and were not placed are under NOT PLACED; files no request took are under NOT SENT (LEFT OUT when nothing was sent), each row saying why. The header no longer says that nothing is opened in a tab, the lone "WHAT TO DO" is gone, "Show what is sent" moves beside Add… when the footer's buttons leave it no room, Options is drawn last and inside the card, and a line count is singular for one.
**Why.** The hand-driven run (findings 8, 12 to 18, 20).
**Overturned by.** The owner, by looking at the shots.

## D-246 · 2026-11-25 · After Fable's review of the task fixes

**Decision.**
- Back is on a file's review only while the window it came from is open or parked. A review kept by Esc and shown again after its window closed has no Back; Back reached anyway keeps the review and says why, so its answer is never dropped.
- Esc's warning agrees in number ("the file in it goes", "the 2 files in it go", "what is typed in it goes"). A key or a click other than Cancel takes back Cancel's kept-plan warning too, so the next Cancel warns again.
- Out of the fields (after Esc left one), a character typed goes into the instruction, and Enter runs nothing: it puts the keyboard back in the instruction, where the next Enter runs the task as before.
- Messages name the window's button as it reads ("“Rewrite 1 file” asks for it again"), not "Run".
- A rewrite run that ends remembers its task as Cancel does (D-244). Settings closed over the window reads the saved prompts again, and a text file kept without its text for the largest rewrite then is read again.
- Close others and Close all bring the window back when they close the tab of "Show what is sent", as Close does.
- After a failed look the footer says "Request N of M failed.", numbered out of the run's requests as the summary counts them (the looks and the arrange), and "or go on without it" only when going on is offered. A file left out unticked says "unticked" with the AI off, "unticked: not sent" with it on.
- In a narrow window (520 px) the line under the title takes shorter words before it is cut, and stops short of "Show what is sent" when that is in the header; "Write notes" is "Notes" on the task switch when THE FILES needs the room. An empty Saved prompts says so right under its label, on two lines when one is too short. The notice bar keeps inside the list in a low window.
**From.** Fable's review of f/task-fixes (VERDICT: FIX), items 1 to 16.
**Why.** Each was a way the first fixes could still drop work, say something untrue, or be cut at 520 px.
**Overturned by.** The owner, by looking at the shots.

## D-247 · 2026-11-25 · A folder added to the AI task window is walked whole

**Decision.** A folder added to the AI task window is walked for its whole tree by `import::walk_every`, with the library import's rules and bounds: a dot name, the hidden attribute, `target` and `node_modules` are left out, a link to a folder is not followed, and a walk stops at 50,000 entries read or 64 folders deep. Unlike the import walk it takes every file kind and reads nothing: a picture, a PDF or any other file is probed by `task_probe` as before. The folder's own files come first, then each subfolder's, by name, case-insensitively, and a file already in the window is not added twice. One add brings in at most 2,000 files (`task_ui::FILES_MAX`); a walk stopped at that cap, at the entries or at the depth says so in the window's notice. This replaces the doc comment that "a folder dropped on it is walked one level".
**Why.** The owner's report of 2026-11-25: the window found only the files directly in a folder added to it, and files in its subfolders were never found.
**Overturned by.** The owner.

## D-248 · 2026-11-25 · A folder added to the task window is read on its own thread, and Esc stops it

**Decision.**
- A folder added to the AI task window (dropped on it) is walked and probed on one `mdshared_app::job::Job` thread, never on the UI thread: a big tree, a network share or a cloud folder (whose text a read downloads) cannot freeze the window. The probe is a pure function of a copy of what it reads — the window's limits, the load options and the library's note paths — so the thread touches nothing of the window. A single file added stays inline, and a thread that cannot be made reads the folder inline.
- While it runs the window says "Reading <folder>…" over the foot of its list. Esc stops it and nothing of it is added; closing the window and parking it behind "Show what is sent" stop it too, and a stopped job hands nothing back.
- The walk's cap is the room left in the window (2,000 files less what it holds), and it counts only files the window does not hold: a folder added again adds nothing and does not say "Stopped". A later add that stops nowhere takes an earlier "Stopped…" away.
- The walk is given the library folder, which it leaves out when the folder walked holds it (audit 4, C5).
- Files are told apart by one key per path — the parts `same_path` compares, folded as it folds them — in a `HashSet`, not one `same_path` per pair; and a walk for the window no longer clones a section path per file.
**Why.** The review of `9e15a66`: the walk and up to 2,000 probes ran on the UI thread with no cancel, so a large tree, a network share or a OneDrive folder froze the window with Esc dead; the cap counted files already in it; the library folder was not left out; and the dedup was one allocating comparison per pair.
**Overturned by.** The owner.

## D-249 · 2026-11-26 · A folder add of more than 200 new files asks before anything goes in

**Decision.** A folder add to the AI task window that brings more than 200 new files adds none of them when its read ends: the window asks on its notice line over the foot of the list — "Add N files from <folder>?", or "from <k> folders" for one drop of several — with "Leave them out" and "Add them". "Add them", or Enter, adds all of them, ticked, as an add does; "Leave them out", or Esc, adds nothing and the question goes, and Esc does not close the window. 200 or fewer new files go in at once with no question. Closing the window, or parking it behind "What is sent", drops a held add. The threshold is `task_ui::ASK_FILES` (200), beside `FILES_MAX`.
**Why.** The owner (2026-11-25): "ask before anything is in, if it's possible and not disruptive or slows it down. otherwise ask above 200." The read runs on its own thread (D-248), so the count of new files is known before anything is added: asking costs nothing and holds nothing up.
**Overturned by.** The owner.

## D-250 · 2026-11-26 · A big folder add is counted first and asked about before any file is read

**Decision.**
- A folder add is now two steps. The job walks the folder and counts the files that are new to the window and to a question already standing, and reads no file's content; at `task_ui::ASK_FILES` (200) or fewer it carries on to the probes in that same job, as before, and more are returned as paths for the question. "Add them" then reads them on a job of its own, with the bar's "Reading…" line; "Leave them out" adds nothing and not one of the files was read.
- winit sends one `DroppedFile` per path. The window gathers a pass's paths (`App::task_batch`) and the event loop's `about_to_wait` flushes them into one read, so a drop of several folders is one read and one question ("Add N files from K folders?", K counting only folders that brought something new). A drop that arrives while a read runs waits in `App::task_queue` and is read after it: neither set is lost, and the question covers both. A drop while the question stands is walked and folded into it, so a small add cannot slip in past the question.
- Every path that ends or replaces the window (close, Cancel, a rewrite run's end, parking behind a plan or behind "What is sent") goes through one helper, `App::task_add_forget`, which stops the read and drops the queued paths, the held paths and the question; and a read's result is applied only to the window whose id it was started for.
- The window's room is `FILES_MAX` less what the window holds and what the question holds, and a folder is not walked past it: a full window says it left the rest of the folder out.
- Enter and Esc answer the question only when no dropdown, menu or field has the key first; while the question stands the main button is drawn off and runs nothing, so "Make the plan" cannot leave the held files out silently.
- A folder the walk cannot read at all is named: "Could not read <folder>.".
- "Leave them out" is drawn as an ordinary button; only "Add them" is filled.
**Why.** The review of `d02eb83..8ab6b3f`: the question came after up to 2,000 files had been read, which is the cost the owner said should be avoided if the ask can come first; two `DroppedFile` events lost the first folder; a run's end left a read and its question behind; a split parked the window with its read running; the room ignored the held files; keys went to the question before the window's own menus; a single file cleared the "Reading…" line; an unreadable folder said nothing.
**Overturned by.** D-251, in part: a fold read that is still running is no longer overwritten by the answer, and nothing it finds is lost.


## D-251 · 2026-11-26 · One read at a time, and every folder speaks

**Decision.**
- "Add them" while a read still runs does not start the probes: the answer waits in `App::task_answer`, the read's own result is taken first, and the probes start when it ends. A read started while the question stood is a *fold* read (`TaskAdd::fold`); a "Leave them out" that comes before it ends sets `App::task_declined` and its result is dropped. The bar keeps its "Reading…" line while a read runs, beside the question.
- "Leave them out" also drops the queue. A stop (Esc while reading) drops the paths waiting on the question and the answered set too, and says how many.
- Notes are a list, not one line: what a walk could not read ("Could not read <folder>.") and where it stopped are both kept, from every folder of the add. A folder that brings nothing new says "Nothing new in <folder>." rather than adding nothing in silence.
- The room is checked when single files are added too, and again as files go in; a file dropped by name out of the folder a question holds is taken out of that set, so it is counted once and the question's count falls.
- The probes of an answered set that cannot get a thread run in the window with the walk's notes, and clear the question.
- D-249 stands exactly as written; the overturn is recorded here.
- The junction test makes a real junction (`mklink /J`) and a directory symlink has a test of its own, each saying why when the system refuses; the cap test's name says the window tells what it left out.
**Why.** The review of `8ab6b3f..7470c91`: an answer before a fold read ended overwrote that read's job and lost the folder; a stop left the question's paths behind; one note replaced another; single files and the answered set skipped the room; a declined question could still see its read's files added; a test's plain Enter had been changed to an answer.
**Overturned by.** The owner.

## D-252 · 2026-11-26 · A file added again is not one left out, and one question at a time

**Decision.**
- A single file's add counts the files it would bring — those the window does not hold already, each once — and only then compares that with the room: a file added again says nothing about a cap. The same holds when the window is parked and "AI task on this file…" brings it back.
- The question is refreshed, when a file is added by name, only if it is already on screen; and when the last file it held is added, it goes.
- A probe job starts with no folded question behind it (`task_fold` cleared) and takes any decline mark away when its result arrives, so a stale mark can never silence a later drop.
- While answered files wait or are being probed, the main button is drawn off, and `task_primary` and `task_run` do nothing: no run starts with those files left out.
- Notes are per folder: a folder that brings nothing new says so itself, even when another folder of the same read brought files; a held folder dropped again under its question stays silent (the question accounts for it), and a folder the walk could not read is not also said to have brought nothing.
- The no-thread branch of the probes goes on to the queue and the decision after it applies them.
**Why.** The review of `4d94e91`: a re-added file was counted as a file left out; stale fold/decline marks could silence a drop; the plan could run while answered files were out; "Nothing new" was said of a held folder and lost when an earlier folder spoke; an emptied question stayed on screen.
**Overturned by.** The owner.

## D-253 · 2026-11-26 · A stop ends the probes, and what is left of a question at 200 comes in

**Decision.**
- Esc during the probes of an answered set stops them like any other job: `task_probing` goes, the bar's line clears with "Stopped…", and the main button is live again. "Make the plan" then plans what the window holds.
- Files taken by name out of the folder a question holds lower its count; when 200 or fewer are left they are read and added at once, as any set of that size is, and the question goes with them. Above 200 the question stays and its count follows.
**Why.** The review of `4103067`: a stopped probe job left `task_probing` set, so the plan stayed off with no reason; and a count under the threshold still stood on screen as a question, which D-250's rule does not allow.
**Overturned by.** The owner.

## D-254 · 2026-11-26 · An answer waits merged, and is never replaced

**Decision.**
- An answered set waiting for a running read is put where it waits by one helper, `App::task_answer_put`, which merges into a set already there: its paths once each, its notes, its folder count and its first folder name. Every path that answers a set while a read runs goes through it, so a later answer — "Add them" or a set that fell to the threshold — adds to the waiting answer and cannot replace it.
- "Leave them out" drops the question it is asked of, and the queued paths that were folded into it, but not a set already answered: an answer is a promise the read's end will keep.
**Why.** The review of `4903067`: with an answer waiting and a read still running, a held set that fell to the threshold called the probe start, which wrote over the waiting answer, and the folder it held was lost in silence.
**Overturned by.** The owner.

## D-255 · 2026-11-25 · Shared pinned at f45a71c; the menus take shared's 117 ms and the local override goes

**Decision.** The shared crates move from `48eb3ce` to shared `main` `f45a71c`. `Cargo.lock`
changes by the shared `rev` alone: no crate added, removed or bumped. `motion::MENU` is
`anim::document::MENU` as it is, which now enters in 117 ms decelerating
(`document::MENU_ENTER`); D-235's local `MENU_IN` and its tween go. What a menu draws is the
same: every shot is byte-identical to `main`'s, `menu-main-fade` and `menu-main-fade-dark`
included, but for the four `runs*` shots, which draw the clock.
**Why.** D-235 said the 117 ms belonged in shared at the next pin move (rule 8); shared took it
up (`f6a1497`). The pin also brings what the rest of the motion close-out is built on
(`anim::Stack`'s replace and revive, `Tooltip::hover_at`, the paged form in motion, the turning
disclosure).
**Overturned by.** The owner; or a pin move that changes the lock beyond the shared `rev`.

## D-256 · 2026-11-25 · Toasts rise in and leave of themselves; a status replaces, only one-shot confirmations stack

**Decision.** The toast is drawn through shared's `anim::Stack` (`Motion::toasts`, asked on every
frame in the group `toasts`): it rises 8 px and fades in, and fades and sinks out when its time
is up, by `anim::document::TOAST` (167 ms each way, set in `motion.rs`). What a message does is
said where it is set:
- `Docs::set_toast`, the default and nearly every caller: the message **replaces** the toasts
  showing (`Stack::replace_newest`): the newest one takes the new text at once and keeps its
  presence and place, so a readout said again under key repeat never flickers, and a progress
  turning into its result is one toast; the other toasts go at once (`Stack::remove`). With none
  showing, it comes in.
- `Docs::confirm_toast`, a one-shot confirmation that is an event of its own: it **stacks** under
  the toasts showing (`Stack::show`), and the same text said again keeps its one toast (brought
  back if it is leaving), never a second. The callers: File path copied, Path copied (Notes
  pane), Copied the result (AI review), the crash report copied, Image saved as … (both pastes),
  Renamed to …, the macro saved, a note added to the library.
- `Docs::clear_toast` takes every toast away at once (`Stack::clear`).
At most three are kept, the leaving ones counted (`with_max(3)`, `with_max_drawn(3)`); each
stands `overlay::TOAST_H` and 8 px above the one under it, on a whole device pixel, and one that
would reach above the text area is left out, never the bottom one. A toast's time (2.5 s) counts
from the frame that takes it in. Under `Policy::Never` (a shot, a test, the setting off, reduced
motion) a toast comes and goes at once, as before; one toast at rest is the pixels of before.
The redraw holds each toast's `presence_bounds()`.
**Not yet.** The owner decided (2026-11-25, through the coordinator) that when toasts stack, the
new one waits for the older ones' lift to finish before it enters ("New waits for the lift").
It is asked of shared's `anim::Stack`, not hand-rolled here; until shared has it, the new toast
enters while the ones above lift. It is wired when shared lands it.
**Why.** The motion close-out's M-B (the coordinator, 2026-11-25): "A status REPLACES by default
… Only one-shot confirmations that are separate events STACK". mdview made the same split.
**Overturned by.** The owner.

## D-257 · 2026-11-26 · The toasts wait for the lift; a status sweeps the leaving ones; a repeat goes to the bottom

**Decision.** D-256 stands, with these changes, and the shared crates are pinned at `535ad4c`
(D-255 named `f45a71c`; DESIGN 96 said `48eb3ce`):
- **New waits for the lift.** The toasts' stack is built with `Stack::with_wait_for_lift()`
  (`motion::toasts`), so a toast pushed onto others stays out until they have lifted, which is
  the owner's "New waits for the lift". Shared's own delay still applies when nothing animates
  (`Policy::Never`: a shot, a test, the setting off, reduced motion), where the toast would
  arrive 167 ms late with nothing moving. That is shared's bug, fixed by its PR 24, not worked
  around here; the test that proves it (`with_no_motion_two_confirmations_are_both_there_at_once`)
  is `#[ignore = "needs shared PR 24"]` until the pin moves past it.
- **A status takes every other toast away at once**, the ones still playing their exit
  included: the list of the last frame names them, `current` does not. It then replaces in
  place, or comes in when nothing was shown.
- **A confirmation said again that is not the newest moves to the bottom** (taken out and shown
  again), so the one the user just triggered is the one in sight, even in a short window.
- **The newest toast is drawn last**, over the shadow the one above it throws.
- **Who stacks** gains: "Saved as …" for a saved AI prompt, "The picture on the clipboard is
  added.", a note moved, and a group deleted. Everything else replaces.
- A toast's 2.5 s counts from when the message was **set** (`Docs::put_toast`), not, as D-256
  said, from the frame that takes it in; what is left of that time runs on the frame's clock. A
  message already past its time when a frame takes it in shows nothing (tested).
- Settings › Appearance's "Animations" help says "Menus fade in and toasts rise in and out. Off,
  or when the system asks for less motion, nothing moves." (D-233's text named the menus only),
  and still fits every Settings page at 520 px.
The toast shots render on the animator's hand-moved clock (`shot_toasts`), since a toast pushed
onto another waits for its lift before it enters; `toasts-stacking-*` shows the newcomer part way
in after the lift (`--motion-ms 200`), and `toast-repeated-*` the first said again, at the bottom.
**Why.** The review of the toast branch (the owner, 2026-11-25/26): the owner's "New waits for
the lift" was left as "asked of shared", and three faults in the stack were found — a status
leaving the leaving toasts fading, a repeated confirmation lost in a short window, and the new
toast drawn under the shadow above it. Rule 2 asks for a test per behaviour.
**Overturned by.** The owner; or the pin that carries shared PR 24, which would un-ignore the
test above.

## D-258 · 2026-11-26 · A repeat keeps the newest toast as it is; a status over a waiting toast stands at once

**Decision.** Two corrections to D-257's stack, from the review of `3424963..ff53b65`
(D-257's own words — "that is not the newest" — already said the first; its code did not):
- **A confirmation said again keeps the newest toast where it is** when it is the newest: the
  same key, its presence at 1, only its time reset (`Stack::show`, which revives the toast it
  finds). Only one standing higher is taken out and shown again, at the bottom. Removing and
  re-pushing even the newest gave it a new key and started its presence from 0: pressing Copy
  path twice made the toast at rest vanish and rise again, and with toasts above it, it waited
  for a lift that never moved, so under a key repeat it stayed nearly invisible.
- **A status that takes the place of a toast still waiting for its lift stands there at once.**
  The stack gives the wait up (`replace` clears it), but the animator keeps the delay it was
  first given for that name: a new motion for an unchanged target is ignored (`Animator::track`).
  So the toast is put at presence 1 through `Animator::set` for the frame the status arrives —
  not by `revive`, which was tried and does not clear it (the test still showed presence 0.0).
  This is a real behaviour of the status, not a workaround for the `Policy::Never` bug.
Two tests are now `#[ignore = "needs shared PR 24"]`:
`with_no_motion_two_confirmations_are_both_there_at_once` (D-257) and its short-window sibling
`the_one_toast_a_very_short_window_shows_is_there_at_once`, both failing only because shared
keeps the wait with motion off. The picture a paste adds is kept by `App::notes_add_picture` so
that its toast can be tested without a clipboard.
**Why.** The owner (2026-11-26, on the review of the toast branch): "a repeat removes and
re-pushes even the NEWEST toast… Fix: move a repeat to the bottom only when it is not the newest
shown toast", and "a status shows in place at once".
**Overturned by.** The owner; or shared PR 24, which would un-ignore both tests.

## D-259 · 2026-11-26 · The snap covers only a toast still waiting for its lift

**Decision.** D-258's second correction is narrowed: a status puts the toast it takes over at
presence 1 **only when that toast is still waiting for its lift**, meaning the one `Stack::show`
pushed onto a stack that already held something. `Motion::toast_waiting` holds that key; a toast
that came onto an empty stack, or one already coming in, keeps rising from where it is when a
status takes it over. Presence 0 on the last frame is not the test: a toast on its first frame
is at 0 too, so a status set a frame after a status with no toasts under it used to jump in
without a rise. Two tests hold it (`a_status_taking_over_a_rising_toast_lets_it_keep_rising`: on
the first frame, and part way in), and both fail if the snap is made unconditional.
**Why.** The review of `3afc7e0` (the owner, 2026-11-26): "A toast that came onto an empty stack
is also at 0.0 on its first frame… Fix: snap only a key that was really pushed with a wait."
**Overturned by.** The owner; or shared learning to tell "waiting" apart from "coming in".

## D-260 · 2026-11-26 · The snap needs both the key and nothing on screen, and a repeat keeps the wait

**Decision.** Two more corrections to D-259's condition, from the review of `3cebea0`:
- **A repeat of the waiting toast leaves `Motion::toast_waiting` alone.** `Stack::revive` no
  longer waits, but it does not touch the animator, whose delay for that name runs on; clearing
  the key there meant a status taking the toast over sat at nothing until the rest of the 167 ms
  passed. Only a real push sets the key now.
- **The key must also still be at nothing on the last frame.** A toast past its wait is coming in:
  the status lets it go on rising from where it is, rather than standing it up at once. Both
  conditions are read from `Motion::toast_waiting` and the last frame's list (`t == 0`).
- `pushed_onto` goes: the status takes away every toast the last frame held, so when no toast is
  the newest the stack is empty and the push that follows waits for nothing. A
  `debug_assert!(self.toasts.is_empty())` says so in debug builds.
Two tests hold it: `a_repeat_of_a_waiting_toast_leaves_the_status_standing_at_once` (fails with the
key cleared on a repeat) and `a_status_lets_a_toast_past_its_wait_go_on_rising` (fails without the
`t == 0` half).
**Why.** The review of `3cebea0` (the owner, 2026-11-26).
**Overturned by.** The owner; or shared telling a toast's wait apart from its rise.

## D-261 · 2026-11-26 · Shared PR 24 lands in the pin: the two tests come back

**Decision.** The pin moves to `09b01c1` (through `8d35a07`, PR 24). `Stack::frame` now asks for
the wait for the lift only while the animator animates, so with nothing moving (a shot, a test,
the setting off, reduced motion) a stacked toast is there on the frame it is pushed. The two
tests left `#[ignore = "needs shared PR 24"]` by D-257 and D-258 are un-ignored and pass:
`with_no_motion_two_confirmations_are_both_there_at_once` (all three ways of having no motion)
and `the_one_toast_a_very_short_window_shows_is_there_at_once`. No workaround was needed for this
pin and none was removed: the status's `Animator::set` snap (D-258) is not the same fault — with
motion on the animator keeps a name's delay after `Stack::replace` gives the wait up, and
`a_status_takes_the_place_of_a_waiting_confirmation_and_shows_at_once` still fails without it.
**Why.** The owner (2026-11-26), after D-260: "Move the shared pin … Un-ignore the tests marked
needs shared PR 24. They must pass now."
**Overturned by.** The owner; or shared dropping `wait_for_lift`.

## D-262 · 2026-11-26 · Tooltips fade in, and their wait counts from the pointer's rest

**Decision.** M-C, tooltips: a tooltip fades in (`document::TIP`, a plain short fade where the eye
already is) and is gone at once, with nothing asked for after it. The wait before it counts
**from the pointer coming to rest**, not from entering the control: the owner's choice, so a
pointer crossing a row of buttons shows no tips at all until it stops. mdedit's own `Tip` is
replaced by shared's `Tooltip<Hit>` (`Tooltip::waiting` beside `shown`, `hover_at`, `press`,
`deadline`, `tick`), its 500 ms in `document::TIP_DELAY`. With motion off nothing changes: the
presence is 1 on the first frame and the tip is drawn by `Bubble::draw`, the pixels of before.
`--tip-ms MS` renders a shot of a tip part way in on the shot's clock.
**Why.** The owner (2026-11-26), after the pin move: "M-C, tooltips: tooltips fade in, with the
delay measured from resting … Under the Animations setting, motion off must draw exactly as now."
**Overturned by.** The owner; or a Windows' `SPI_GETMOUSEHOVERTIME` read, if tips should follow
the system's own delay.

## D-263 · 2026-11-26 · A pointer move that changes nothing about the tooltip costs nothing

**Decision.** `App::update_tip` keeps `Ui::tip_point`, the control and pointer place it was last
given, and returns at once when both are unchanged: no text from `chrome::tooltip` and no clone.
A move within one control still goes through `Tooltip::hover_at` (one `String` and one clone) so
the wait starts again from the rest. Measured at 200 ns a move within a control and under the
clock's tick when skipped, seven runs, the method and the figures in
`docs/measurements/2026-11-26-tooltip-moves.md`.
**Why.** The review of `019d91b` (the owner, 2026-11-26): "Measure the per-move cost now that
update_tip runs on every CursorMoved … If it can be avoided cheaply (for example, skip when the
hit and position are unchanged), do so."
**Overturned by.** The owner; or a profile showing the skip is not worth its two comparisons.

## D-264 · 2026-11-26 · M-D: the Settings form and the tree's chevrons move

**Decision.** M-D, from the owner's close-out brief: the Settings dialog draws with shared's
`Form::draw_animated` (a switch's knob slides, a chosen segment slides, hover fills and the
scrollbar fade), named `SETTINGS`; every folder row's disclosure turns with
`glyph::draw_disclosure_animated_with` by `motion::DISCLOSURE` (shared's 167 ms `MOVE`), inside
the group `SIDEBAR`. Both are D1 groups: a frame whose group is due damages the part it draws
(all of the window for the form; the Files region for the tree), and a frame that draws
something else calls `keep_group(SIDEBAR)` so a turn goes on. With motion off — `Policy::Never`,
the setting off, reduced motion — nothing moves and the pixels are those of before. New shots:
`--settings-ms` and `--tree-ms` (`settings-switch-*`, `tree-chevron-*`, 60 ms, both themes).
**Why.** The owner (2026-11-26): "M-D (Settings, chevrons): `settings::pages::Form::draw_animated`
… Tree chevrons through `glyph::draw_disclosure_animated_with` … Use D1 groups, and keep_group on
frames that skip the pane", under "quick, quiet motion".
**Overturned by.** The owner; or shared changing `DISCLOSURE_MOTION`.

## D-265 · 2026-11-26 · A scroll and a leaving pointer take the tip away, and the move costs what it is

**Decision.** Three corrections to M-C (D-262, D-263) from the review of `8279ff9`:
- **A wheel scroll hides the tooltip**, as a key does and as DESIGN 96 said it did (`App::wheel`
  called nothing). A test holds it.
- **`Ui::hide_tip` forgets what the tip was pointed at** (`tip_point = None`), beside taking the
  tip away, and `CursorLeft` and every other hiding call use it: coming back to the same control
  at the same place arms the tip again with its whole delay, where the skip D-263 added would
  have left it waiting for a deadline that had gone by (it showed at once, or not at all).
- **The measurement was wrong and is remeasured.** D-263 said "one `String` and one clone"; the
  warm path is one `String` from `chrome::tooltip` and **two** clones in `Tooltip::hover` (its
  memory of the earlier frame, and its "what shows changed" comparison) — three allocations a
  move. And the first measurement timed every call with `Instant::now()`, whose step on Windows
  is about 100 ns, so it reported 200 ns and "0 ns" when the truth is 215 ns and 25 ns: the new
  one times a batch of 200,000 moves and divides. Seven runs:
  `docs/measurements/2026-11-26-tooltip-moves.md`.
**Why.** The review of `8279ff9` (the owner, 2026-11-26): "A mouse-wheel scroll doesn't hide the
tip … Set `tip_point = None` on CursorLeft and whenever the tip is hidden … the measurement doc
and D-263 say 'one String, one clone', but it is two clones (three allocations a move) … Re-measure
by timing the whole batch and dividing."
**Overturned by.** The owner; or a tooltip that keeps its place across a scroll on the owner's word.

## D-266 · 2026-11-26 · M-E, part D4: the title row's hovers fade

**Decision.** The title row draws with shared's `chrome::draw_tab_animated`,
`draw_win_button_animated` and `draw_new_tab_button_animated` in place of the plain functions:
a quiet tab's hover fill and its close button, a caption button's fill (red for Close, its glyph
white) and the new-tab button's fill fade by `document::HOVER` (shared's `FADE`, 83 ms linear).
They are one damage group, `TITLE`: a frame whose group is due damages the title row, a frame
that skips it calls `keep_group(TITLE)`, and with motion off the pixels are those of before
(`with_motion_off_the_title_row_is_the_plain_drawing`). The title row is named by its document
id for tabs and by its hit otherwise, so a tab that moves keeps its fade. The bar's buttons
(`Ctx::fill_for`) stay instant, as the owner's brief did not name them.
Shared's `t == 0` hover-flash fix (#31, in the pin) is what makes the fade start from the rest
look; nothing in shared changed for this part.
**Why.** The owner's M-E item (2026-11-26): "M-E (title row, X3, popups): `chrome::draw_win_button_animated`,
`draw_tab_animated`, `draw_new_tab_button_animated` (D4; shared #31 fixed the t == 0 flash at
09b01c1)".
**Overturned by.** The owner; or the bar's buttons being brought under motion too.

## D-267 · 2026-11-26 · M-E, part X3: a menu's hovered row, the palette and the bars move

**Decision.** A menu's rows draw with shared's `Menu::draw_in_animated` (the hovered row's fill
fades by `document::HOVER`, 83 ms linear) in the group `ROWS`; the command palette draws with
`Palette::draw_presence` at `Motion::palette_t` (117 ms decelerating between composes) and is
damaged by its `presence_bounds()`; the anchored language list stays instant. The four notice
bars draw through `notice::draw_sliding` at a presence each. `notice::bar_height` gives the
layout and the hits the same visible height. Popup damage is `presence_bounds()` for both menus
and the palette. The completion popup stays instant. With motion off nothing moves and the
pixels are those of before. Shots: `--motion-clock MS`, which lets a shot animate from its
first frame and then steps the clock by hand (`menu-row-hover-*`, `palette-in-*`,
`{update,crash,stale,rename}-sliding-*`).
**Why.** The owner's M-E item (2026-11-26): "X3: `Menu::draw_in_animated` for the hover row,
`Palette::draw_presence`, `notice::draw_sliding`/`bar_height`; popup damage by
`presence_bounds()`, never `rect.inset(-20)`; the completion popup stays instant." Under the
owner's rule: quick, quiet motion; menus open in 117 ms; close instantly.
**Overturned by.** The owner; or shared changing `HOVER`/`MENU_ENTER`.

## D-268 — 2026-11-26 — Keep Settings motion across early frames; correct D-264

**Decision.** This corrects D-264 and the description in `8ab68f1`. The paged form animates
switches and selected segments, unselected category highlights and open dropdown rows. It
does not animate general control hover fills, draw a form scrollbar, or transition between
pages. Switching pages or closing the dialog immediately discards the old controls' motion.
Frames that skip the open form keep `SETTINGS` and its earliest pending redraw so 16 ms
frames cannot defer it indefinitely. Start the Settings shot's clock with the old and new
knob positions registered before advancing it.
**Why.** M-D review: early frames dropped live tracks, the switch shot could capture the
endpoint, and the implementation was described as the other Settings form.
**Overturned by.** The owner; or the shared paged form taking on different motions.

## D-269 — 2026-11-26 — Dismissing a painted tooltip requests a frame

**Decision.** Corrects D-265: a wheel event dismisses the tooltip even on a path that otherwise
does not redraw. `App::hide_tip` requests an erasing frame only for a shown tip, including one
still fading in. Middle-clicking a tab dismisses its tip before asking to close the tab. A
window event test verifies that `CursorLeft` still clears the same-position shortcut.
**Why.** Review of `a6b51cf`: clearing the state alone could leave an old bubble on the screen.
**Overturned by.** An input path that owns all tooltip repaint requests.

## D-270 — 2026-11-26 — Keep the title paint deadline; animate only a visible hover

**Decision.** Refines D-266: keep both `TITLE` and its earliest redraw on skipped frames, as for
Settings in D-268. The active tab draws plain instead of scheduling an invisible fade. It is
the quiet tab's hover fill and label that fade; the close button appears immediately. Tests
check intermediate pixels and damage on a quiet tab next to the active one, and compare
mdedit's motion-off title output to plain caption and tab drawing.
**Why.** Review of `9b7551f`: the tests had missed skipped frames, the quiet tab's animation,
and the app's motion-off path.
**Overturned by.** A shared title-row API that owns scheduling and damage.

## D-271 — 2026-11-26 — Only notices that arrive after the first paint slide

**Decision.** Refines D-267: any update, crash, stale-tab or rename notice already present on
the first paint gets its full strip immediately. Before that paint, layout-only passes reserve
the same strip. With motion off, a later notice also occupies its full strip immediately.
A rename offer that comes back with its tab returns at full height, not as a new entrance.
The anchored language list and closing a bar or palette remain instant.
**Why.** The X3 review found startup repaints before the system's motion preference was read,
a 32 px gap between layout and paint, and a replay on tab switches.
**Overturned by.** An explicit change to startup or notice motion.

## D-272 — 2026-11-26 — Keep the Files pane's original paint deadline

**Decision.** Extends D-268/D-270 to `SIDEBAR`: a frame that skips the Files pane keeps the
chevron tracks and the original paint deadline. Hiding the pane drops both.
**Why.** Repeated 16 ms frames could move the reported deadline forward without painting the
turn.
**Overturned by.** Shared scheduling that preserves the deadline itself.

## D-273 — 2026-11-26 — Pin `1588e0f` before M-F

**Decision.** Move D-261's five workspace references from `09b01c1` to `1588e0f`. Do not
move the viewer pin or activate a new feature in the pin commit. L1 opts in separately.
**Why.** The owner requested the pin already used by mdview, with shared's cancellation of
waiting cascade changes (PR 40). See `docs/measurements/2026-11-26-motion-mf-pin.md`.
**Overturned by.** A later deliberate shared pin move.

## D-274 — 2026-11-26 — Let shared own the open submenu path

**Decision.** Main and text menus with children use `submenu::Cascade`; menus without
children, including completion, keep their plain path. The root retains its own anchor.
Shared measures and places the submenu beside the opening row and owns the pointer's 300 ms
rest. Escape and Left use `keys_cancel_wait(true)` before any synthetic navigation key.
**Why.** L1 replaces duplicate placement and dwell code. A pointer move on its way to the
submenu must not close it, and a key must act on the open path rather than a waiting change.
**Overturned by.** A different shared navigation or menu-placement contract.

## D-275 — 2026-11-26 — A scrollbar on the plain preview

**Decision.** Draw and hit-test the shared scrollbar on any overflowing embedded
preview, not just when the page fills the text area for visual editing.
**Why.** L3 gives the split preview the same page clicks and thumb drag already used
in visual mode. These point at the scrollbar, not at the rendered text; scrolling
continues to synchronize the editor.
**Overturned by.** A change to the embedded preview's scrolling contract.

## D-276 — 2026-11-26 — Keyboard focus in Files and Functions

**Decision.** The Files and Functions shortcuts give their pane the keyboard; press the
same shortcut again to close it. Arrow and paging keys move its cursor, Enter activates
the row, and Escape or a click gives up pane focus. The keyboard ring uses the shared
focus drawing and fades under Animations; when motion is off it changes on the first paint.
The toolbar and menu commands still toggle the pane.
**Why.** A keyboard cursor is different from the active file or the function at the
editor caret. Showing that distinction gives the panes keyboard access without changing
what a pointer-only user sees.
**Overturned by.** A different keyboard navigation contract for the left pane.

## D-277 — 2026-11-26 — Restore a window only on its saved monitor

**Decision.** Keep the legacy `geometry` value and save a separate shared `window_state`
value for monitor-aware placement. Restore the position through `window_state::restore`
only if the saved monitor's name, position and size match a current display. Otherwise
leave the position unset for the OS. Old sessions without monitor identity retain the
title-row reachability check.
**Why.** A missing monitor is not a reason to move the window to another display's corner.
The extra setting preserves enough information to distinguish a missing monitor from a
reachable point, without breaking sessions for earlier builds.
**Overturned by.** A change to the saved monitor identity or placement contract.

## D-278 — 2026-11-26 — Close the submenu after a rest on root padding

**Decision.** Clarifies D-274. Asked what a 300 ms rest on the root menu's padding
should do to an open submenu, the owner answered: “Close it”. Keep the current
behavior of shared `submenu::Cascade` and mdview: crossing the padding does not
close the submenu immediately, and entering the submenu before 300 ms cancels the
pending close.
**Why.** The existing test
`the_pointer_reaches_the_submenu_across_the_padding_and_another_row` was changed on
purpose in `a35a7a0` to match. Its new assertions document the intended behavior:
the submenu stays open before the deadline, closes at the deadline if the pointer
rests on padding, and stays open if the pointer reaches the submenu in time.
**Overturned by.** A new decision from the owner about padding dwell.

## D-279 — 2026-11-26 — Fade in the Settings window, not its pages

**Decision.** The owner's clarification was “I meant settings menu window should fade
in when I open it”. Fade the dim and Settings card together over the menu's 117 ms
entrance. Closing and page changes have no transition. Opening it again after closing
starts a new entrance; asking while it is already open keeps its current presence.
Animations off or reduced motion draws the whole dialog at once, as before.
**Why.** Match the reviewed mdview behavior and keep Settings as quick as the menu
that can open it. For now the entrance uses a temporary whole-window snapshot on each
paint of the fade, as mdview does; making that cheaper remains open.
**Overturned by.** A new decision about Settings transitions.

## D-280 — 2026-11-26 — Crossfade light and dark from the last painted frame

**Decision.** Use shared `Painter::snapshot` and `Snapshot::crossfade` for a
170 ms linear blend on an explicit theme change or a desktop change in System.
The first paint takes no snapshot. The fade holds one previous theme frame; a
new flip releases it before copying the currently blended frame. Above
2560 × 1600 pixels the palette snaps to limit private memory. It also snaps
with backdrop enabled (the pinned blend accepts only one frost key), with
Animations off or reduced motion, or when there is no compatible painted
frame. Size changes release the image immediately; same-size notifications
keep it. Layout-only passes do not retain or take one.
**Why.** Match the reviewed mdview transition without putting a capture on the
launch path. When the blend finishes, it releases the snapshot and stops
requesting frames.
**Overturned by.** A change to the requested transition or shared's blend contract.

## D-281 — 2026-11-26 — The theme cap is a snapshot limit, not a memory budget

**Decision.** Corrects D-280: 2560 × 1600 limits only the pixels copied for one
theme snapshot. It does not bound total private memory. If Settings opens during
a theme fade, a Settings backing copy can coexist with the retained theme copy.
The measured overshoot of the 30 MiB private-memory budget has not been accepted;
the owner's word is needed before accepting it or changing the theme copy.
**Why.** Both effects exceeded the budget in the Windows transition samples,
even at 1280 × 800.
**Overturned by.** The owner's decision on the active-memory budget and the theme copy.

## D-282 — 2026-11-26 — Accept the brief theme crossfade memory overshoot

**Decision.** On 2026-11-26 the owner said: “Accept the brief overshoot”.
Keep D-280's 170 ms light/dark crossfade and its full-window snapshot. The
crossfade may take private memory above 30 MiB only while it runs; the
snapshot is freed as soon as the fade ends. This resolves the pending
decision in D-281 without changing its snapshot-only cap.
**Why.** Windows sampled about 31.4 MiB during the fade at 1280 × 800 and
100% scale. The overlap with the Settings entrance remains unmeasured.
**Overturned by.** A new owner decision on the crossfade or its memory budget.

## D-283 — 2026-11-26 — Close the menu without losing the theme fade

**Decision.** Refines D-280: when a theme flip and an overlay dismissal land in
the same frame, compose once in the old palette with the live overlays, then
capture that clean frame and crossfade normally. Do not present the cleanup
pass separately. If an overlay closes during an already-running fade, drop the
snapshot and finish the flip instantly rather than trying to reconstruct the
old frame. Motion-off and other snap paths do not run the extra pass.
**Why.** A palette or menu used to choose a theme must close immediately without
making the switch instant. This keeps one retained theme snapshot and does not
change D-282's memory exception.
**Overturned by.** A change to the owner's menu-close or theme-motion rules.

## D-284 — 2026-11-27 — Build the preview and its engine from the same toolkit pin

**Decision.** Replaces D-273's toolkit pin and the viewer pin recorded in D-108. Move all
current shared crates to `7fd559f` together. The default preview uses the toolkit renderer;
the optional external comparison build speaks `MDVPREVIEW7`. Keep `mdshared-app-106` at its
historical revision for the old updater manifest test. Build the `mdview-engine` binary from
the same toolkit checkout as the renderer. The packaged engine goes beside the real editor
executable; on Linux packages and the tarball, `bin/mdedit` links to `lib/mdedit/mdedit` so
mdedit and mdview do not claim the same engine path. No search in parent folders or beside an
installed mdview; the renderer accepts an explicit absolute `MDV_ENGINE` override.
**Why.** The renderer now lives in shared, and this pin brings preview input and engine
discovery hardening, bounded work and vertical-only font hinting. Shared pins
`regex-syntax = 0.8.11`; the old locked `regex-automata 0.4.19` requires `0.8.12` or later.
Move `regex-syntax` from `0.8.12` to `0.8.11` and `regex-automata` from `0.4.19` to `0.4.18`
in the editor lockfile, matching the toolkit lock.
**Overturned by.** A deliberate toolkit pin or packaging contract change.
**From.** The renderer migration brief and the owner's approval of both patch downgrades.

## D-285 — 2026-11-27 — Pin the external preview helper and reject dirty engine sources

**Decision.** Refines D-284. The external preview hands the viewer the validated absolute
`MDV_ENGINE` value (the packaged sibling if there is no override). If that path is missing or
the override is relative, do not start the viewer. The comparison workflow checks the viewer's
resolved renderer revision first. Engine build scripts reuse only a clean source checkout.
**Why.** A viewer with older lookup rules must not be allowed to supply an unchecked helper,
and a matching Git revision is not proof that the working tree matches it.
**Overturned by.** A change to the supported external preview or release build contract.
**From.** The renderer migration review and follow-up brief.

## D-286 — 2026-11-27 — Find a co-installed viewer in mdedit's Linux prefix

**Decision.** After the explicit `MD_SISTER_MDVIEW` override, check `lib/mdview/mdview`
and then `bin/mdview` under the prefix of mdedit's real executable. Use the toolkit's
`find_in` to validate each candidate, then fall back to normal toolkit discovery. Use the
same discovery to offer and open the viewer. D-284/D-285's engine lookup is unchanged.
**Why.** Co-installed Linux packages should find each other even with the prefix off `PATH`.
This mirrors mdview's Edit in mdedit discovery (`3429250`).
**Overturned by.** A shared toolkit API that supplies the same discovery order.
**From.** The owner's decision on the renderer re-review's Linux lookup finding.

## D-287 — 2026-11-27 — The toolkit's font hinting is accepted

The move to toolkit `7fd559f` brings vertical-only hinting (toolkit #49), which changes glyph
edges in every shot. The owner approved it: "text rendering is great on other apps, mark it
fine." The shot goldens are regenerated from it.
**Why.** The owner looked at the hinting in the other apps and is happy with it.
**Overturned by.** The owner finding text worse in mdedit itself.
**From.** The owner, 2026-11-27.

## D-288 — 2026-11-27 — Defer the hosted Mac self-update test for 1.6.0

**Decision.** Keep the `mac-look` self-update test, but make only that step non-blocking.
Do not change the Mac build or release jobs.
**Why.** The hosted Mac runner hung in the self-update test, and macOS is not a primary target.
**Overturned by.** A verified hosted self-update run and the owner's decision to require it again.
**From.** The owner, 2026-11-27.

## D-289 — 2026-11-27 — Release 1.6.1 on toolkit 48eedb8

**Decision.** Move every live toolkit pin from `7fd559f` (D-284) to `48eedb8`, the toolkit's main
after its full review (#61 to #67), and release it as 1.6.1 together with mdview 1.2.1.
`Cargo.lock` gains no package: `mdshared-app` gains a direct edge to `libc` (on unix) and
`mdshared-text` one to `skrifa`, both already in the lock. The test-only `mdshared-app-106` pin stays at `49de4ec`.
**Why.** 1.6.0 shipped without the toolkit's panic and hang fixes, and the app aborts on a panic.
The authenticated single-instance hand-over needs both apps on the same toolkit.
**Overturned by.** A toolkit regression found in 1.6.1.
**From.** The owner, 2026-11-27: "make a new release against the latest shared."

## D-290 — 2026-11-28 — The owner accepts the toolkit's new edges to libc and skrifa

**Decision.** The direct edges D-289 brought in, `mdshared-app` to `libc` (on unix) and
`mdshared-text` to `skrifa`, are accepted under rule 7. Both crates were already in `Cargo.lock`,
so no package was added.
**Why.** Rule 7 asks before any new dependency; D-289 took them in on the release word alone.
**Overturned by.** A later toolkit pin that makes either crate cost a package or launch time.
**From.** The owner, 2026-11-28: "it's ok".

## D-291 — 2026-11-28 — Release 1.6.2 on toolkit 84c0fc8, with the toolkit's screens on their pointer routes

**Decision.** Move every live toolkit pin from `48eedb8` (D-289) to `84c0fc8`, the toolkit's main
with `FieldInput` (#68) and the cancel of a lost press (#69), and release it as 1.6.2 with mdview
1.2.2, together with app PRs #14 (a lost focus ends every drag; the bar's boxes on
`textfield::Pointer`) and #15 (CLAUDE.md, using the toolkit). The toolkit deprecates the
palette's `press` and `pointer_move` and the plan screen's `press` and `pointer`, so both move to
their pointer routes (`pointer_press`, `pointer_motion`, `pointer_release`, `secondary_press`,
`key_with_menu`, `text_deadline` and `tick_text`), which gives their text fields the run of
clicks, the drag past an end and the edit menu, in English. `App::end_held` also calls the
palette's, the plan screen's and Settings' `cancel`. Settings keeps its `press` route, which is
not deprecated. While the palette's edit menu is open the whole window is under it in the overlay
bounds, because the toolkit gives no bounds for that menu. No package is added to `Cargo.lock`.
**Why.** The owner: merge the PRs and make a point release, after the toolkit's PRs. With the
fields' new behaviour visible, the owner chose to port before releasing rather than release on
`48eedb8` or silence the warnings.
**Overturned by.** A toolkit accessor for the edit menu's bounds (then the window-sized bound
goes), or the owner's look at the shots.
**From.** The owner, 2026-11-28: "merge the prs for both apps and make another point release",
"wait for shared prs", and the choice "Port, then release".

## D-299 — 2026-11-28 — The five AI tasks are named for what happens to your files

**Decision.** The task window's switch reads Write them up, File them, Cut into notes, Edit each
and File its parts; in a narrow window Write up, File, Cut, Edit and File parts. They were Write
notes, File them, Split them and Rewrite them, and the fifth is new (D-292), not part of phase R.
This replaces those three names wherever an earlier entry uses them (D-140 to D-145, D-168 to
D-170, D-200, D-205, D-226 to D-230 and D-242 to D-246 among them), including D-246's narrow
"Notes" and its quoted rewrite button, and the sentences of D-143, D-170 and D-245 that say
the task names on screen. D-143's disabled button still reads "The AI connection is off".
Nothing else in those entries changes. The stored words
stay: the code's `TaskKind`, `ai_task` in the settings, the `kind:` line of a saved prompt, and
the kinds of the records. The new task's stored word will be `parts`. **Waiting for the owner
to look at the shots.**
**Why.** The owner chose them: each says what happens to the files; File them and File its parts
are a pair, whole files and pieces of a note; "Cut" keeps the AI task apart from the command
"Split into notes…", which needs no AI; "Edit each" says each file is changed where it is, after
its review. Nothing saved breaks, because no stored word moves.
**Overturned by.** The owner, by looking at the shots.
**From.** The owner, 2026-11-28; `docs/ai-organize-plan.md` section 2 and phase R.

## D-292 · 2026-11-28 · File its parts is a fifth task, not a rewrite mode

**Decision.** Issue #16 is answered by a fifth task, "File its parts": take from one note
and file into existing ticked notes. Edit each keeps one file to a request (D-142); "Let it
add to notes I already have" stays D-079's, for pictures. With the AI off the task is disabled
as Edit each is (D-143); it makes no plan without a request. **Waiting for the owner's look
at the shots.**
**Why.** The owner said yes to the bounded task. A rewrite would let a model rewrite
every note whole, and matching headings without a request would miss loose lines.
**Overturned by.** The owner.
**From.** `docs/ai-organize-plan.md` 2, 3.10 and the owner's answers 1 and 2; issue #16.

## D-293 · 2026-11-28 · The answer moves line ranges and may word one heading line

**Decision.** An answer supplies `parts`: `from`, `to`, `note`, optional `under` and `heading`,
`confidence` and `why`. The app alone moves whole source lines and determines a safe heading's
level and position. The proposed words are at most 80 characters on one line, without controls,
invisible marks or addresses, and Markdown-escaped. Matching folds case, punctuation, blanks and
English and Turkish plurals; a matching existing heading is reused. Parts can share a proposed
heading. Its own marked row starts ticked, takes F2 to rename, and unticking it keeps its parts
at the fallback placement. One review link can untick all headings; there is no request switch.
Proof limits the added bytes to source lines, those headings, and separator breaks. This extends
D-030 as the split's title does. **Waiting for the owner's look at the shots.**
**Why.** The owner asked for headings in the first cut. The words are visible and editable; no
note body text is ever the model's.
**Overturned by.** The owner, or new headings that prove wrong often enough to be noise.
**From.** `docs/ai-organize-plan.md` 3.3–3.6 and answers 4, 9–11; D-030, D-089.

## D-294 · 2026-11-28 · Whole source and destination outlines go in one request or none

**Decision.** Send the instruction and numbered source lines, with the destination notes'
numbers, names (not paths, D-141), and outlines. At the 200 KB cap fall back to headings only;
if it still does not fit, refuse with both sizes, as the owner chose. No batching; D-080's
request concurrency does not apply. **Waiting for the owner's look at the shots.**
**Why.** Separate groups of destinations could claim the same lines. A two-stage design
like D-151's waits for a real group over the cap.
**Overturned by.** A real group that needs the two stages.
**From.** `docs/ai-organize-plan.md` 3.2, 3.9 and answer 6; D-141, D-151.

## D-295 · 2026-11-28 · A line leaves the source only after its note is filed

**Decision.** Tick whole parts. Check the request's snapshots before starting; a file
changed since it was read refuses the entire run (D-140). Write notes first, then remove
only the parts whose note was written or already held them with verified bytes. The owner
chose "Take the lines out" by default; "Leave it whole" never writes the source. A separate
heading tick writes a heading only with a ticked part under it. The report names each
participating file and puts Undo next to Close. **Waiting for the owner's look at the shots.**
**Why.** A line may exist in one or both places, but no partial failure should leave it in neither.
**Overturned by.** The owner preferring to leave the source whole by default.
**From.** `docs/ai-organize-plan.md` 3.6–3.7, 4.6, A4 and answer 3.

## D-296 · 2026-11-28 · Unsure and unplaced parts stay in the source

**Decision.** Confidence under 0.6, missing confidence, or a reference to a line that is
not a heading comes unticked. Lines not assigned to a sent note stay under STAYS IN.
A duplicate cannot be added a second time: verified duplicate lines can only be taken
out of the source. **Waiting for the owner's look at the shots.**
**Why.** D-152: a wrong guess should cost a tick, not a wrong write.
**Overturned by.** The owner, or evidence that the default ticks too much or too little.
**From.** `docs/ai-organize-plan.md` 3.4; D-152.

## D-297 · 2026-11-28 · One parts record; only undo the notes with the source safe

**Decision.** A new shared `Kind::Parts` record holds the originals and digests in one
4 MiB-capped file. Over cap refuses before all writes, where independent rewrites can
continue in another record (D-167). To check that cap and make the run recoverable,
save the source and every participating original up front. This is an exception to
D-076: a crash before `save_parts_outcome` leaves originals of not-yet-written notes in
the record. That is safe for undo, which recognizes original bytes and does not put them
back. Saving the actual outcome drops failed notes and records the source's new digest
before writing it. Undo restores the source first or verifies it still holds its own
original; otherwise it restores no notes. A destination changed since is kept. Name the
paths even outside the library (D-162); older builds recognize only a newer kind (D-134).
**Waiting for the owner's look at the shots.**
**Why.** Undoing the notes without the source could lose moved lines.
**Overturned by.** The owner, or a record format with more room.
**From.** `docs/ai-organize-plan.md` 3.7–3.8; D-076, D-134, D-162, D-167, D-230.

## D-298 · 2026-11-28 · The filing contract is shared; its card stays in mdedit

**Decision.** `mdshared_app::parts` owns the request, parsing, range checks, composer and
proof, beside the existing split behavior. The editor wires the task, its `hunks_ui` card
(D-081), writes, and toolkit record and undo. No dependency is added. The owner also
approved the files switch on its own row at 520 px and Stop for the existing tasks in
this work (B1); B2 and B4 follow, and task segment keyboard focus (B3) is separate.
**Waiting for the owner's look at the shots.**
**Why.** Rule 8: the contract needs the shared split's block scanner; the card needs
the editor's comparison and input.
**Overturned by.** The owner.
**From.** `docs/ai-organize-plan.md` 6 and answers 7–8; D-081 and D-301.

## D-300 — 2026-11-28 — Every AI task uses the window's tooltip

**Decision.** A task segment's tip says what happens to the files, what is sent, and when
review happens. With the AI off it says so instead. The task window uses the same
`Tooltip` as the title row, with the same rest delay, instant neighbour and press
suppression. Only these longer tips use the toolkit's wrapped bubble. Keyboard
segment tips wait for the segment focus stops in B3; A2 adds focus only to the two
source controls. **Waiting for the owner to look at the shots.**
**Why.** The owner asked for tips with the names. One model means one set of dismissal
rules; a long tip can be read without cutting off its privacy and review information.
**Overturned by.** The owner after looking at the shots.
**From.** `docs/ai-organize-plan.md` 3.11, question 13 and phase T2.

## D-301 — 2026-11-28 — The parts card previews checked text and shares the rewrite change list

**Decision.** Use toolkit `a8ee3b2` (PR #89) for File its parts' final contract on its integration
branch. This replaces D-291's runtime pin on that branch only; the historical updater test pin
stays. The card is mdedit's (D-298). Its part and heading ticks are on the list,
never the comparison. Composer line numbers, not the text diff, mark the AI's words. Below
900 px the file comparison has its own Back to parts link; Esc still parks the whole review.
When nothing is ticked, the footer says so and omits Apply. **Waiting for the owner's look.**
**Why.** A part can change two files, and adjacent parts can share a hunk. A heading asks
separately whether to add words that are not the owner's. The narrow card has room for either
list with its full controls, not both.
**Overturned by.** The owner looking at the shots. The final API ties each source cut to a proved
destination receipt, without changing the review's controls.
**From.** `docs/ai-organize-plan.md` 3.6, 4.3, 6, 7 and 10 A6; the owner's phase-5 brief.

## D-302 — 2026-11-29 — Field edit menus repaint by their own bounds

**Decision.** Move `f/parts-run` to toolkit `1fe58d6`, replacing D-301's `a8ee3b2` on that
branch. The command palette puts its query box's edit menu in the overlay bounds by
`Palette::edit_menu_bounds`, instead of the whole window. While a heading is renamed on the
parts card, typing, the caret and its edit menu repaint the card's body only, unless the menu
last drawn reached past that body; then, and on entering or leaving a rename, the frame is
whole.
**Why.** A whole window drawn for each caret blink or menu row costs frames for nothing the
eye sees. Tests compare every such frame with a full redraw at three sizes and two themes,
including a menu that spills past the card's footer at 520×400.
**Overturned by.** A stale pixel seen under a menu, or a toolkit menu that paints outside the
bounds it reports.
**From.** Toolkit roadmap L21 (PR #92), asked for by this work.

## D-303 — 2026-11-29 — File its parts' footer line beside its buttons; toolkit `e7342ff`

**Decision.** File its parts' footer line goes beside the buttons, as every task's does,
whenever it fits there; only a longer one keeps the two rows that line had before. Move
`f/parts-run` to toolkit `e7342ff`, which adds the Windows same-file check (#95), replacing
D-302's `1fe58d6`.
**Why.** The owner, looking at the window: "bottom text and buttons are misaligned". A short
line such as "Choose the note to take from first." sat in the first row with the buttons
below it. With #95, `start_parts` refuses a note hard-linked to the source on Windows too.
**Overturned by.** The owner looking at the window again.
**From.** The owner's look at the test build, 2026-11-29; toolkit PR #95.


## D-304 — 2026-11-30 — Toolkit `7613c96`; a release build reads `MDV_ENGINE` and `MDEDIT_UPDATE_MANIFEST` because `main` says so

**Decision.** Move the toolkit pin from `e7342ff` to `7613c96`. `main` calls `mdview_render::allow_engine_env()` (embedded-preview build) and `mdshared_app::updater::allow_manifest_env()` once, before the crash handler, the window and any preview pane, because since toolkit `addac76` a release build reads `MDV_ENGINE` and the update manifest variable only after the program allows it. `MDEDIT_UPDATE_MANIFEST` therefore keeps working in release builds (docs/CODE.md, `tests/mac-update.sh`), as before the pin; decided by the apps session (mdapps), 2026-11-30; the owner was told and did not object.
**Why.** The embedded pane's renderer reads `MDV_ENGINE` in this process (`preview_pane.rs`), and the build without it starts `mdview --preview-server` with the variable set (mdview allows it in its own process). Without the calls a release build would ignore the variable and the pane would show placeholders for formulas and diagrams; the Mac update trial would ignore its manifest. The toolkit's reason for the rule, a variable left in the environment choosing what is downloaded or run, still applies to a stray variable set for a program that did not opt in.
**Overturned by.** The owner asking for the variables to be debug-only, in which case `tests/mac-update.sh` and the preview tests need another way to name them.
**From.** Toolkit commit `addac76` (ROADMAP R3); the apps session's brief for this pin.

## D-305 — 2026-12-11 — No signing of updates or binaries

**Decision.** The update manifest is not signed, and the binaries get no code signing on any
platform. The updater keeps checking each download against the SHA-256 in the manifest, fetched
over HTTPS.
**Why.** The owner (2026-12-11), on z.ai's audit, findings S-01 and R-01: "signing will never be
done." The audit's case: the hash comes from the same place as the file, so a compromised release
account or an intercepted TLS connection could serve a matching, hostile update.
**Overturned by.** The owner only.
**From.** `mdedit-mdview-code-audit-2026-12-11.md` (z.ai), sections S-01 and R-01.

## D-306 — 2026-12-11 — Library sync over WebDAV is a third allowed network use

**Decision.** Besides its own updates and the AI, mdedit (and mdview, on the shared library) may
talk to one WebDAV server the owner names, to sync the library folder. It is off by default; the
request is made off the launch path; the password is kept in the system's credential store. The
design is Fable's, and the owner looks at it before it is built.
**Why.** The owner (2026-12-09): "basic library sync. I'm thinking of webdav, nothing too
complicated"; (2026-12-11) "Allow, show design".
**Overturned by.** The owner; or a design that cannot keep it off the launch path or keep a
conflict from losing a file.
**From.** `docs/work-plan-2026-12.md`, phase 3.

## D-307 — 2026-12-11 — Inside a library group, a file's age replaces its group name

**Decision.** A library item inside a group no longer repeats the group's name beside it; it
shows how long ago the file changed ("2 h", "3 d"). Search results, which mix groups, keep the
group name. Both apps; built in the toolkit.
**Why.** The owner's note: "remove these redundant library names next to item. replace it with
something useful, or remove entirely"; on 2026-12-11 the owner chose the file's age.
**Overturned by.** The owner's look at the shots.
**From.** The owner's issue note `apps/mdedit.md`; `docs/work-plan-2026-12.md`, phase 3.

## D-308 — 2026-12-11 — An unticked new note leaves its lines in the source

**Decision.** When File its parts proposes a new note and the owner unticks it in the review,
the lines that would have gone there stay in the source note, unchanged. No "unsorted" note.
**Why.** Fable's advice in `docs/ai-tasks-next-plan.md` (question 2); the owner chose it on
2026-12-11. Nothing moves that the owner did not tick.
**Overturned by.** The owner.
**From.** `docs/ai-tasks-next-plan.md`, section 10.

## D-309 — 2026-12-11 — Sync may use plain `http://` on the home network

**Decision.** The sync server may be `https://` anywhere, or `http://` to this PC, a private
address (192.168.x, 10.x, 172.16–31.x, fd00::/8) or a name ending in `.local`, `.lan` or
`.home`, with a warning under the address that the password travels unencrypted on the home
network. A name that resolves to a public address is refused. The AI keeps its own stricter rule
(`https://` or this PC). Extends D-306.
**Why.** The owner's answer to `docs/sync-plan.md`'s question 2 (2026-12-11): Stalwart over
`https://` and a NAS at home over `http://`, with home names counted as home.
**Overturned by.** The owner.
**From.** `docs/sync-plan.md`, section 9.

## D-312 — 2026-12-11 — The AI task window keeps a history of the instructions run

**Decision.** The instruction box of the AI task window gets a ▾ at its right end that opens the
task's last instructions run, as approved in the owner's mock-up: RECENT and the task's name, at
most ten lines newest first with "today", "yesterday" or "28 Nov" beside each (no dates in a
window 600 px wide or less; the mock-up said 520 px, and the owner decides at the end), then
"Save this one…" and "Clear this list". A line is added when a run sends a request
(Cut into notes: when the plan's request goes out), never while typing; a repeat moves to the
top. A click or Enter fills the box and runs nothing;
Alt+Down opens it from the box, Up and Down move, Esc closes, Delete takes the highlighted line
out. The pointer lights a line up but never moves the keys' line, so "Save this one…" saves the
line the keys are on, or the newest; it has no key of its own. A window too short for the whole
list shows as many lines as fit, inside the window and off the box, its foot always seen, and
one line at least (below the 520 x 360 minimum window it may cover the box); the keys and the
wheel move through the rest, and a resize keeps the keys' line in view. Each task kind has its own list, kept in `prompt-history.txt` beside `ai-prompts.md` in the
settings folder (one line each: kind, seconds, the escaped text), read only when the list opens
and before each change, written whole with `settings::write_atomic`; a damaged file reads what it
can, a file over 512 KiB reads as empty (a full history of the longest instructions in
four-byte characters is about 392 KiB, so one this code wrote always reads back). Settings › AI › AI tasks has "Keep a history of
instructions", on by default; off, nothing is recorded and the box has no ▾. "Save this one…"
appends the line to `ai-prompts.md` with its task's `kind:` line, through the same code as the
instruction panel's Save prompt, and the window says the name it was saved under; it does not
open Settings or the prompts file. A lost window focus closes the list and lets go of a press.
The list is drawn by the window, as its Add and destination menus are: at the current toolkit
pin (`7613c96`) `menu::Menu` has no heading row and no two-link foot. A newer toolkit has heading
rows, so the list may move to it when the pin moves (`docs/work-plan-2026-12.md`); the foot is
still missing there. Dates use the local clock's offset from
UTC: `GetTimeZoneInformation` on Windows (the `Win32_System_Time` feature of the `windows-sys`
already used; `Cargo.lock` gains no package), `localtime_r` on macOS and Linux (the `libc` already in
both builds; on Linux it becomes a direct dependency, and `Cargo.lock` gains no package), asked
only when the list opens; no program is started for it.
**Why.** The owner, looking at the mock-up, 2026-12-01: "exactly how I imagined". The same
instruction is typed again run after run; saved prompts are for the ones worth naming.
**Overturned by.** The owner asking for the history to be kept elsewhere, for longer, or shared
across tasks.
**From.** The owner's approved mock-up, 2026-12-01; Fable's two reviews of PR #24, 2026-12-11.
## D-311 — 2026-12-11 — Settings waits in front of a review; it never takes one away

**Decision.** Settings opened while an AI review is on screen (the editor's rewrite review, Edit
each's file review, File its parts' review, Write them up's card, the plan screen, the import,
move and note cards, or the task window itself) hides it until Settings closes, and it comes back
as it was: its ticks, scroll, renames and result. The one exception is the task window's own
setup, which Settings closing reads again as before: its saved prompts list scrolls to the top
and a `blocked` line is cleared. Settings is always in front; nothing behind it is drawn or takes
a key or a click, and a press held on it when Settings opens is let go. Changes that would make a
review wrong are met where they happen rather than by dropping it. The library folder cannot be
changed while anything holds a plan or run made for it, open or out of sight (the task window,
open or parked; the filing review; a plan screen or card; a plan Escape kept; the plan behind the
split panel; a file's review, shown or kept): the row is off, with "Finish or close the AI task or
plan first.", and a change that comes anyway, such as a folder picker's late answer, is refused
with a toast. Run again with the AI turned off says it cannot and keeps the result. "Edit…" for
the saved prompts keeps a review as Escape does, and is off while its tab would open under the
task window, a plan or a card. Replaces nothing; fixes the "known to be wrong" line of STATE.
**Why.** A review holds a paid answer. `ai_open_settings` dropped the AI panel, so the window's
"Open AI settings" and AI › Settings… threw away the editor's and Edit each's reviews; the plan
screen and the cards were drawn over Settings and took its clicks, so a click meant for
Settings could press a button of the plan under it (the import card's own Settings link opened
Settings behind the card). Refusing the library row was chosen over a note on the review: a plan
written into a folder other than the one it shows, with its run record in yet another library,
cannot be made right by a warning.
**Overturned by.** The owner, or a review that needs the library folder changed mid-plan.
**From.** `docs/work-plan-2026-12.md` phase 1, item 5; `docs/ai-tasks-next-plan.md`, "Missed".


## D-310 — 2026-12-11 — Toolkit `0251158`, the newest `main`; nothing new taken yet

**Decision.** Replaces D-304's toolkit pin: every live `markdown-shared-rs` crate in the root
`Cargo.toml` moves from `7613c96` to `025115840dfb3050946cc5b34efef3e86595a197`, the toolkit's
`main` on 2026-12-11 (925 commits, its pull requests #118 to #355). The move only moves the pin:
the build gave no deprecation warning and no break, and none of the new pieces is taken here
(they are phase 1, item 2 of `docs/work-plan-2026-12.md`); in particular `updater::Guarded`
(#309) is not, so the updater's writes stay unlocked until then. `mdedit-ai`'s `image-webp`
moves from `=0.2.4` to `=0.2.5` with it, to stay the renderer's copy. The other packages new or
moved in `Cargo.lock` follow from the toolkit's exact pins: `notify` 9.0.0 (with `xxhash-rust`),
`notify-types` 2.3.1, `regex-syntax` 0.8.12 (past D-284's 0.8.11), and `mdshared-ui`'s new
direct dependency `unicode-normalization` 0.1.26 (with `tinyvec`): two packages, their exe cost
not isolated, part of the exe's +345 KiB. `mdshared-ui` also names `icu_properties` directly
(already in the lock through `parley_data`), and `objc2-app-kit` gains an edge to
`objc2-core-foundation` (macOS, no new package). The test-only pin `mdshared-app-106` at
`49de4ec` stays: the release still publishes the format-1 manifest that copies up to 1.0.6 read,
and that test reads it with their reader (it keeps `notify` 8.2.1 in the lock for the tests
only).

What reaches mdedit without opting in, and so ships with this pin:

- **Undo of AI runs trusts only records signed by this account on this computer** (toolkit
  I14). The signing key is `%LOCALAPPDATA%\mdshared\runs.key` (with `runs.key.lock` and
  `runs.key.failures` beside it; on macOS and Linux in the user's config folder), made the
  first time a record is signed or checked, whatever `MDEDIT_SETTINGS` says. A record signed
  with another key, made on another PC or under another account (a library in OneDrive used
  from two PCs), is refused whole, every kind of run, Split included. A record without a
  signature, which is every run 1.7.1 and earlier recorded, is undone only where everything
  undo would create or replace lies inside the library folder. So 1.7.1-era runs lose undo of:
  "Move the notes…" and "Move the library" (a move without a signature is never undone),
  "Move them in" whose originals were outside the library, and a Rewrite or File its parts of
  files outside it. The owner learns it only on pressing Undo (`app/plan_write.rs` around
  1076, `app/moving.rs` around 223, 276, 292): "AI runs…" does not mark such runs beforehand.
- **A focused text row in Settings** (the paged form: Font, Library folder, the AI rows and the
  API key) draws an accent border all round with a 2 px inner glow, in place of the grey
  border and the accent bar along its foot (#169). Shots `settings-field-focus`, `-dark`.
- **Updates**: the Windows updater swaps the exe in one rename (#310); a Linux AppImage is
  swapped in one exchange (#311); a macOS bundle is checked, locked and swapped in one step,
  refusing a translocated or read-only copy, and a manifest's stated size is checked before
  the hash (#120); a cargo-built exe is never offered an update (#168, #197).
- **Split into notes and File its parts** no longer open a code block on three backticks with
  a backtick after them (#167), and file a tight list item by item (#142).
- **Linux AppImage**: its desktop entry gains `TryExec=` and is rewritten once at the first
  launch after the update (#339).
- The fetcher refuses a local address even through a proxy (Linux, macOS; #147); the field edit
  menu's wheel turns the right way when the menu overflows (#291); the Settings API key row,
  a secret row, wipes the text it lets go of (#294).
- Italic text in a face without an italic now slants (#238). The preview's italic drew the same
  on this PC before and after (its faces have an italic); not checked on Linux or macOS.

Every one of the 724 shots before this pin is byte-identical but the nine that draw the clock
or the checkout path.
**Why.** Phase 1, item 1 of the work plan (the owner, 2026-12-11): the list-item fix (#142), the
security, tray and updater fixes, and the toolkit's new pieces to adopt next.
**Overturned by.** A regression found on the new pin that the toolkit cannot fix additively.
**From.** The toolkit's `docs/CHANGES.md` from `7613c96` to `0251158`; pull request #32's table
and Fable's review of it.

## D-313 — 2026-12-11 — Pull requests wait for Apple Silicon only; one branch per phase

**Decided.** The `ci` workflow runs the Intel Mac job (`macos-15-intel`) only on a push to `main`
or `f/macos` and by hand, not on a pull request, as the toolkit's own CI already does. A pull
request needs Linux, Windows and Apple Silicon. When GitHub's macOS queue is stuck, the same
steps run on the owner's MacBook at the exact commit, and a pass there counts. Each phase's
reviewed changes are merged together onto one branch and pull request, so CI runs once per batch
and the release notes stop conflicting between pull requests; each change still has its own
builder, branch and Fable review.
**Why.** The owner, 2026-12-11, asked whether waiting on CI per pull request was a waste: GitHub
queued the Intel runner for 1.5 hours or more on every run, and each merge made the next pull
request conflict in `docs/release-notes/1.8.0.md`, restarting that wait.
**Overturned by.** An Intel-only failure that reaches `main` and costs more than the waits saved.
**From.** The owner's yes to both, 2026-12-11; the toolkit's `ci.yml` (`macos` matrix).

## D-314 — 2026-12-11 — Toolkit `ce0a195`: frosted menus and long-line colours, both opt-in

**Decision.** Replaces D-310's toolkit pin: every live `markdown-shared-rs` crate in the root
`Cargo.toml` moves from `0251158` to `ce0a195568db937bee836fa49721000bef936e16`, the toolkit's
`main` later on 2026-12-11 (34 commits: #349, frosted menus and the joined menu bar, landed as
`fde6d96`; #358, long-line colours; #359, cargo builds told from installs; #357, a `cargo audit`
workflow). Its `docs/CHANGES.md` has four entries in that span. Three are opt-ins with no
behaviour change for a caller that does not ask: `LineHighlighter::long_lines` (taken at once,
D-315), `Look::glass` with `under_changed` (frosted menus), and `MenuStrip::joined`; neither menu
opt-in is taken here, they wait for phase 1, item 2. The fourth, #359, is a fix that reaches
mdedit on Windows: `updater::installed_files` now also takes cargo's lock file in a `release` or
`debug` profile folder as the mark of a cargo build, so an exe run from `target/release` whose
target folder has no `CACHEDIR.TAG` (cargo writes none when `build.build-dir` sends the
intermediates elsewhere, as on this PC) no longer acts as an installed copy: it no longer cleans
update leftovers beside itself at launch, checks for updates or is offered one. That is
intended. Installed copies are unchanged. No item was deprecated, and the build and clippy (`-D warnings`) gave no
warning. `Cargo.lock` changes only the nine `mdshared-*` entries: no third-party package is new
or moved (the toolkit's own lock moved `serde_json`, `url` and `form_urlencoded`, which mdedit's
lock does not take from it), and `sha2` stays at 0.11.1. At `36b55c0`, every one of the 750
shots is byte-identical to the old pin's but the eight `runs*` shots, which draw the clock; #359
changes only the updater and was checked with the full suite again at `ce0a195`. Measured at
`36b55c0` on Windows, seven interleaved runs each, `tools/compare-builds.py`, the PC busy with
other builds (CPU 34% before, 66% after): first frame `sample.rs` 90.7 to 82.5 ms (medians;
ranges 77 to 119 and 77 to 126), `100mb.txt` 171.3 to 161.6 ms; idle private memory 27.7 to 27.7
MiB and 133.7 to 133.8 MiB; keystroke and scroll level within the noise. The exe grows from
11,258,880 to 11,319,808 bytes (+60 KiB, +0.5%). The test-only pin `mdshared-app-106` at
`49de4ec` stays, for D-310's reason.
**Why.** The work plan's phase 1, item 4: the long-line colours the owner asked for are in the
toolkit from #358, and the frosted menus of #349 are to be adopted in item 2.
**Overturned by.** A regression found on the new pin that the toolkit cannot fix additively.
**From.** The toolkit's `docs/CHANGES.md` and commits from `0251158` to `ce0a195`.

## D-315 — 2026-12-11 — Long lines are coloured, up to 50,000 characters, on the worker

**Decision.** mdedit's highlight worker makes every highlighter with
`LineHighlighter::new(..).long_lines(LONG_LINE_CHARS)` (toolkit #358, D-314). A line over the
language's limit, 200 characters of Markdown or 1,000 of code, which stayed plain until now, is
coloured in pieces of up to 10,000 characters up to its first 50,000; the rest of it is plain.
The cost stays on the worker: the first time the line's spans are asked for (about 2.5 to 4.5 µs
a character for code, 0.1 to 1.6 µs for Markdown, 10 to 20 ms for the first line of a long
Markdown paragraph), then kept until an edit reaches the line or the theme changes. The worker's
doubling slices (8 ms up to 2 s for a view, 2 ms up for the minimap) need no change: a try
stopped by its deadline keeps what it made, the next try at the same lines goes on from there,
and every try colours at least one line, so a request always ends and the worker never spins;
when nothing is asked it sleeps on its channel as before. The UI thread never colours. Its one
new cost, the number of spans, is bounded by taking for each drawn chunk only the spans that
reach into it (`chunk_spans`): typing on a file of 300 lines of 5,000 characters of minified
JavaScript had a keystroke p50 of 4.8 ms with the lines plain, 8.6 and 10.0 ms coloured
without it, and 4.4 ms with it (single runs). Measured with `tools/compare-builds.py` against
the pin alone, seven interleaved runs, wrap off (five with wrap on), on a 282 KB Markdown file
whose 600 paragraphs are each one line
of 210 to 900 characters and on that JavaScript file: keystroke p50 0.92 to 1.19 ms and 3.16 to
4.35 ms, p95 1.52 to 1.93 and 4.76 to 6.58 ms; scroll p50 1.00 to 0.99 and 3.67 to 3.84 ms,
p95 1.48 to 1.73 and 5.08 to 6.19 ms (the JavaScript file's scroll p95 was over the 4 ms budget
before, drawing its long lines plain; with wrap on every figure is under 3 ms). Idle private
memory 30.4 to 34.6 MiB and 21.0 to 38.6 MiB: the spans of the lines shown, kept by the worker,
the view and the layouts. First frame 97 to 122 ms and 103 to 129 ms: the first frame waits up to
80 ms from launch for the first screen's colours (`COLOUR_WAIT`), which a screen of long lines
now uses up before it is drawn plain, the colours following. A 3.8 KB note of twelve long
paragraphs goes from about 90 to about 118 ms and from 29.7 to 33.2 MiB, which is what
`fixtures/sample.md` costs on either build (115 to 120 ms, 37 MiB). `sample.rs` and the 100 MB
file have no long lines and are unchanged. The exe does not grow.
**Why.** The owner, 2026-12-07: a long line loses its colours (a Markdown line of 210 characters
went plain); the work plan's phase 1, item 4.
**Overturned by.** The owner finding the first frame of long-paragraph notes, or the memory of
files of long lines, too costly: then the first frame stops waiting for colours when a line on
screen is over the limit, or the cap is lowered.
**From.** The toolkit's `docs/features/highlight-long-lines.md` at `ce0a195`; the measurements
above, made on builds at `36b55c0`, whose highlighter and drawing are the same.

## D-316 — 2026-12-11 — The first frame does not wait for long lines; the minimap leaves them plain

**Decision.** Amends D-315; its long-line colours stay. The first view request of a newly
opened document is answered twice by the worker: first with every line over the language's
limit (200 characters of Markdown, 1,000 of code) left plain, the runs of lines between them asked
for one by one so that the long lines are passed over at no cost (`Colored::partial`), then in
full. The first frame's wait for colours (`COLOUR_WAIT`, 80 ms from launch) ends at the first
answer, so the other lines are coloured in it and the long lines a moment later, plain until then;
colours move no glyph, so nothing shifts (test `colours_coming_late_move_no_glyph`). A `--shot`
and the idle trace wait for the full answer. If the first answer is not ready within 100 ms the
worker makes the full one at once. The minimap's answers always leave long lines plain: it draws
a line's first columns, and their colours cost the worker what the view's cost for a window of
many lines (on the 1.5 MB JavaScript file below, with the minimap on, the worker had not finished
after 4 s; now it is idle after about 1.2 s).
Measured against the pin alone (`ce0a195` without D-315), `tools/compare-builds.py`, interleaved,
the PC busy with other builds (CPU 51 to 83%): the 3.8 KB note of twelve long paragraphs, first
frame 89.0 and 93.5 ms (medians of eleven; ranges 83 to 111 and 84 to 132; D-315 alone gave about
118 ms); `sample.rs` 81.7 and 85.3 ms (eleven; 79 to 98 and 80 to 156; no code on its path
changed); `sample.md` 121.4 and 117.3 ms (seven). Idle private memory: `sample.rs` 27.6 and
27.4 MiB, `sample.md` 36.7 and 35.1 MiB, the note 29.9 and 32.0 MiB, the JavaScript file 21.1 and
38.6 MiB.
**Memory, where it goes.** It does not go to the kept spans of long lines, and no cap of them
brings the note under 30 MiB. The worker holds 0.03 MiB of long-line spans for the note (counted
with the allocator of `tests/perf.rs`). The 2 MiB are the Markdown grammar's inline rules, which
syntect compiles the first time a line uses them: the same note wrapped at 140 characters, with
no long line, takes 33.2 to 34.0 MiB on the old pin `0251158` and on the pin alone. Any note with
inline markup on short lines is over 30 MiB on every build since before this change; the budget
as measured, on `sample.rs`, holds. For the JavaScript file (300 lines of 5,000 characters), the
idle figure is the same at 1280 x 400, 1280 x 800 and 2000 x 800 (38.7 to 39.0 MiB), so it does
not grow with the lines shown. Counted in the worker alone: about 10.8 MiB of grammar (syntax set
and compiled rules) once its long lines are coloured, where the same code in lines of 180
characters costs the process 7.7 MiB on the pin alone; 3.2 MiB of long-line spans kept by the
highlighter for a request of 135 lines (246,773 spans), and as many again in the view's window
while those lines are shown; the rest is heap kept by Windows from the colouring's peak. With the
minimap on, the file takes 6.4 MiB more than with it off (the pin alone: 0.2 MiB more); the
worker's heap does not grow on the minimap's request, and this was not explained.
**Why.** A change that breaks a budget is not merged (CLAUDE.md, rule 1): D-315 alone put the
first frame of such a note at about 118 ms.
**Overturned by.** A flicker of plain long lines that the owner minds, or the toolkit giving a way
to ask for a range with its long lines left plain (then the runs between them need not be asked
for one by one).
**From.** The measurements above; `the_first_frame_does_not_wait_for_long_lines_and_colours_them_after`,
`the_first_answer_leaves_long_lines_plain_and_the_full_one_follows`,
`a_minimap_answer_leaves_long_lines_plain`.

## D-317 — 2026-12-11 — macOS updates fail rather than leave no app (`exchange-required`)

**Decided.** On macOS `mdshared-app` is built with its `exchange-required` feature, by a
target-specific entry in `bins/mdedit/Cargo.toml`. A bundle update that the volume cannot swap in
one step (`renamex_np(RENAME_SWAP)` refused, as on a FAT or some network volumes) stops with an
error and the installed bundle in place, where the default falls back to two renames with a moment
in which no app exists at the installed path. The user reads "This disk cannot swap the new mdedit
in as one step, so it was not updated and your mdedit is unchanged." Windows and Linux builds are
unchanged: the feature is only turned on under `cfg(target_os = "macos")`.
**Why.** The owner (2026-12-07): an update that cannot swap the app in one step fails and leaves the
installed bundle. Updates on such volumes fail instead of working; that is the price, and it is
chosen.
**Overturned by.** Reports of updates refused on volumes people really use mdedit from.
**From.** The toolkit's `docs/features/selfupdate-unix-exchange.md`; the survey row of
2026-12-06 (#311). Not built or run on macOS here: only the Windows build and tests ran; the entry is
checked by `cargo metadata` and by `cargo tree --target x86_64-apple-darwin -e features`.

## D-318 — 2026-12-11 — Correction to D-314: pull request #38 also moved two third-party packages

**Decision.** D-314's sentence "`Cargo.lock` changes only the nine `mdshared-*` entries … `sha2`
stays at 0.11.1" is untrue for pull request #38 as merged. That pull request also moved two
third-party packages, `sha2` 0.11.1 → 0.11.3 and `regex-automata` 0.4.18 → 0.4.19, the bumps from
dependabot's #36. `ureq` 3.6.0 was left out on purpose: it would move rustls to aws-lc on Linux.
**Why.** The review of #38 compared the lock the merge produced with `main`'s and found the two
third-party moves, which D-314's line, written from the branch's account of its own diff, had
passed over. A decision is never edited; a wrong one is corrected by a new entry that names it.
**Overturned by.** Nothing: this entry is the record of #38's lock and stands until it moves
again.
**From.** The ChatGPT Pro review of #38; `git diff 15862a3^1 15862a3 -- Cargo.lock`.

## D-319 — 2026-12-11 — Library sync over WebDAV is not built; replaces D-306 and D-309

**Decision.** mdedit and mdview do not sync the library over WebDAV. D-306 (sync as a third
allowed network use) and D-309 (plain `http://` on the home network) no longer stand: the apps'
network uses stay their own updates and the AI. A library kept in step across computers is a
library folder pointed at a folder another program syncs (a cloud drive, Syncthing, a NAS share).
Phase 3 item 5 of the work plan is dropped; `docs/sync-plan.md` is kept as a record.
**Why.** The owner (2026-12-11): "defer webdav, since pointing the folder to whatever accomplishes
the same thing. so pretty much scrapped." It was 10.5 of the plan's remaining days and its one
open design stop, and it would have added a third network use and a stored password.
**Overturned by.** The owner; or a need a synced folder cannot meet (for example a clash a sync
program resolves by losing the library list).
**From.** The owner's answer of 2026-12-11 on speeding up the work plan.

## D-320 — 2026-12-11 — Frosted menus: every popup but the completion list, a new copy only when what is under it is drawn anew

**Decision.** Takes up D-314's frosted menus (toolkit `menu::Glass`, `Glass::DEFAULT`). Every
popup of the window is frosted, not only the text, tab, notes and bar menus the work plan names:
the status strip's two menus and the find box's menu too, so no two menus of the window look
different. The word completion list stays opaque: it opens again on each letter typed, and each
opening would take a blur inside the keystroke. Menus a card draws itself (the notes plan's, the
task window's, Settings') stay opaque; they are not popups. Under high contrast every menu is
opaque; the system's setting is read when the window gains the keyboard, not at launch.
A menu takes its blurred copy when it opens, and again only when what is under it, or within the
blur's reach of it, was drawn anew: a region whose content changed, the caret's lines when they
are within reach, a whole-window frame, a dialog or Settings under it. A frame that only lights
a row lays the copy down again. While any menu is open the caret is held still, shown, and does
not blink (no blink deadline); it blinks again when the menu closes. So no blink frame draws the
text under a menu again. With motion on, the frame a menu arrives on takes the copy again
at its place (one more blur per opening), so the menu at rest is the pixels of one that did not
fade in.
Measured with `menu_glass_cost` (release, one thread, drawn and not presented, median of 41, the
PC busy with other builds), the text menu over code at 1280 x 800 logical:

| Scale | Menu | The frame that opens it | A frame at the caret's blink time | A frame that lights a row |
|---|---|---|---|---|
| 1 | opaque | 1.67 ms | 0.01 ms | 1.61 ms |
| 1 | frosted | 4.00 ms | 0.03 ms | 1.71 ms |
| 1.5 | opaque | 3.59 ms | 0.03 ms | 3.57 ms |
| 1.5 | frosted | 8.82 ms | 0.03 ms | 3.68 ms |

The caret column is a frame composed at the blink's time with the caret held: nothing is drawn
again (before the hold it was 3.87 ms at scale 1 and 8.41 ms at 1.5, frosted, about twice a
second while the menu stayed open). The app draws no such frame at all, having no blink deadline
while a menu is open. So only the frame that opens a menu is at the 4 ms scroll-frame budget at
scale 1 and over it, twice, at scale 1.5, once per opening. The scroll frame
itself, the keystroke, the first frame and idle memory are not touched: nothing is blurred while
no menu is open, and no copy exists then.
**Why.** The owner asked for frosted menus (2026-12-11). One look for every menu; the completion
list's cost would fall on typing.
**Overturned by.** The owner finding the opening frame's cost too much at 1.5, or wanting the
caret to blink under an open menu (then 8.4 ms a blink at 1.5, frosted), or a menu that should
stay solid.
**From.** The toolkit's `docs/features/menu-frosted.md` at `ce0a195`; `app/menu_glass_tests.rs`.

## D-321 — 2026-12-11 — The bar's buttons are the tabs of their menus, in place of a joined menu bar

**Decision.** The work plan's "the menu bar joins its open menu as a tab
(`MenuStrip::joined(true)`)" (the owner: yes, 2026-12-11) is taken as the bar's drop-downs, since
mdedit has no menu bar of titles: its menus open from the bar's buttons. "⋯" (the main menu),
Recent, AI edit, and the Preview button with its arrow (one tab) are drawn as the tab of the menu
they open, with the toolkit's `Menu::draw_join_under` and `draw_join_over`, the pieces
`MenuStrip::joined` is made of. Those menus now hang flush from their button (they stood 4 px
below it) and fade in place with their tab, without the 6 px drop. The format bar's Markdown menu,
the status strip's menus and the menus a menu opens stay apart. A menu taller than the room under
its button is pushed up over the bar, as before, and drawn apart; the main menu is, in a window
under about 830 px tall.
**Why.** The owner's yes to the joined look; mdedit's own bar is where its menus hang.
**Overturned by.** The owner wanting a menu bar of titles (then `MenuStrip::joined`), or the old
look for the bar's buttons.
**From.** The toolkit's `docs/features/menu-strip-joined.md` and `menu_join.rs` at `ce0a195`;
`app/menu_join_tests.rs`.

## D-322 — 2026-12-11 — The Menu key and Shift+F10 open the text's menu at the caret, the tab's when there is no text

**Decision.** The Menu key, or Shift+F10 with no Ctrl and no Alt (the toolkit's
`keys::opens_context_menu`), pressed where no box, pane, list or the preview page takes it, opens
the text's menu under the caret's line while the text has the keyboard, and otherwise (a tab not
read yet, visual editing with no block open) the active tab's menu under its tab, both with their
access-key underlines. The menu's first row is not lit, as the notes pane's menu by key is not.
**Why.** The toolkit survey of 2026-12-02: a keyboard user could not reach Cut, Copy, Paste, the
AI items or Close tab. The window has no keyboard place on the tab strip, so the tab's menu by key
can only be the one left when the text has none.
**Overturned by.** A keyboard place for the tab strip (then the key opens the menu of the tab that
has it).
**From.** The toolkit's `docs/features/menu-key.md` at `ce0a195`; `app/menu_key_tests.rs`.

## D-323 — 2026-12-11 — Toolkit `2fe67cb`: new notes from File its parts, and library sorts, both opt-in

**Decision.** Replaces D-314's toolkit pin: every live `markdown-shared-rs` crate in the root
`Cargo.toml` moves from `ce0a195` to `2fe67cbd8fd5492382b2a7a852de3c214df223a5`, the toolkit's
`main` after #364 (13 commits: #362, the catalogue's sibling pins; #363, library sorts, ages and
the manual order; #364, File its parts may make new notes). Its `docs/CHANGES.md` has two
entries in that span, both opt-in: `parts::parse_new`, `SYSTEM_NEW` and `runs::start_parts_new`
(taken at once, the next decision), and `library::order`, `library::times` and `fmt::age`
(not taken here; phase 3's library work takes them). The one behaviour change reaches no record
mdedit writes today: `Record::from_json` reads a version-2 parts record, and `parts_sentence`
and the parts undo question say more only for such a record. No item was deprecated; the build
and clippy (`-D warnings`) gave no warning. `Cargo.lock` changes only the nine `mdshared-*`
entries (the two `mdshared-app` entries trade places, sorted by revision): no third-party
package is new or moved. All 788 shots are byte-identical to `ce0a195`'s but `dialog-recent`,
which shows the folder the shots were run from (the after run was taken from a copy of the
tree). Measured on Windows, seven interleaved runs, `tools/compare-builds.py` on `sample.rs`,
the PC busy with other agents' builds: first frame 92.8 to 108.4 ms (medians; ranges 82.3 to
121.1 and 79.8 to 125.1, overlapping: noise, as no launch-path code changed), idle private
memory 27.4 to 27.6 MiB, keystroke and scroll level within the noise. The exe grows from
11,367,424 to 11,383,808 bytes (+16 KiB).
**Why.** The work plan's phase 4, N3: the new notes of File its parts are in the toolkit from
#364. The library builder of phase 3 pins the same revision.
**Overturned by.** A regression found on the new pin that the toolkit cannot fix additively.
**From.** The toolkit's `docs/CHANGES.md` and commits from `ce0a195` to `2fe67cb`.

## D-324 — 2026-12-11 — File its parts makes new notes, each worded by one title line

**Decision.** Extends D-293, as `docs/ai-tasks-next-plan.md` section 3 drafted it (its D-306 and
D-307, never entered under those numbers). The window asks with the toolkit's `SYSTEM_NEW` and
reads the answer with `parse_new`: a part may give `new`, a new note's title, where no ticked
note fits. The model's words reach a file as one cleaned title line, shown and renamable, and,
cut down by the toolkit, as the file's name; the rest of the note is the source's own lines.
File its parts runs with no note ticked: only the source is sent, the button reads "Make the
plan for new notes", and the list's heading says every part goes to a new note (D-308's
"cutting by topic"). The source's folder is listed once when the plan is made, names only and
at most 100,000; a name it has gives a row that cannot be ticked, with the reason, and nothing
is numbered. On the card a new note is a row of its own with its own tick: unticked, its lines
stay in the source (D-308). Apply counts the parts that move, not the ticks. The write makes
each note with `files::create_new` beside the source, never over a file, and marks it made in
the record; a note that cannot be made, or is made and cannot be marked, keeps its lines in the
source and the report says so. When the library lists the source, the made notes' link lines go
into the same library file and section, through the window's library gate, before the sent
notes are written; a refused line leaves the notes made and unlisted, with a warning. Undo of a
parts run now uses the Recycle Bin, as every other undo does, and keeps a note a tab holds with
changes not saved; the toolkit removes a made note only after the source is back and only with
the run's own bytes in it. The undo question names the new notes it removes first.
**Why.** The owner, on a wiki dump: "Bullets that match no existing file go into a new file named
for their topic, one per topic"; the owner's go for phase 4 (2026-12-11). Undo through the bin:
undo now deletes files for this kind too, and every other kind's deletions go to the bin (D-071).
**Overturned by.** The owner; or new notes that prove to be noise.
**From.** `docs/ai-tasks-next-plan.md` 3.1 to 3.9; D-030, D-071, D-293, D-297, D-308; toolkit #364.
## D-325 — 2026-12-11 — An open menu closes when the window loses the focus or changes size

**Decision.** Every popup menu closes when the window loses the focus and when its content size
changes (a resize that keeps the size keeps it). It is not re-placed from the moved bar button,
tab or caret, nor kept with its look changed.
**Why.** The review of #49 (F9, F10): a bar menu kept its anchor and tab when a wider window
moved "⋯", and a frosted menu left open across a focus loss kept its glass after high contrast
was turned on meanwhile (D-320 says opaque). A system menu closes in both cases, so closing is
what a user expects, and one rule covers every menu's anchor (bar buttons, tabs, status fields,
the caret), where re-placing would need each anchor found again, and a way to move a placed menu
that the toolkit does not offer.
**Overturned by.** A menu that must outlive a focus change (none now), or the toolkit's own menus
re-placing themselves on a resize.
**From.** `app/menu_review_tests.rs` (`a_new_window_size_closes_the_menu_hung_from_the_bar`,
`losing_the_focus_closes_the_menu`).


## D-326 — 2026-12-11 — Edit each asks one file ahead

**Decision.** Replaces D-142's "Rewrite them one file per request, the next sent only when the
previous file's review is applied, discarded or copied"; the rest of D-142 (File them's batches,
Cut into notes one plan at a time) stands. Edit each now has a request out for the file after
the one in front while that one is asked for or reviewed: one ahead, never more, always the file
whose turn is next, so requests still go out in the window's order and every review is shown in
it. The ahead request's answer is held, never shown or written before its turn; at its turn its
review opens at once, an error it got is said then and not before, and one still out is waited
for as any request. Every file is still reviewed before it is written. The ahead request reads
its file again, as the file in front is (audit 4, B12), and its review is of what was sent and
checked against those bytes: a file changed on disk since is refused at its review, with the
reason, as any file changed under a review, and Run again asks for it as it is now. Refusing,
not asking again by itself, is the cheaper of the two: no request is spent until the owner
asks. Stop, closing the window, a switch of task, the end of the run, and Settings closed with
the AI off or another connection, model or effort cancel the ahead request through the engine,
and its answer, if it still comes, is not read; the run's record holds only what was written,
and Stop says the file asked ahead was not written. An ahead request asked with another
instruction or connection than the one its turn would use is cancelled and the file asked
again. Back from a review keeps it: the run is only paused. A request ahead that comes back
rate-limited is not shown: its file is asked again at its turn, and the window asks one file
at a time from then on. The engine needed no change: it runs each request on a thread of its
own (`mdedit-ai`'s `handle`), and still reports a 429 as `rate` with its wait, retrying nothing.
**Why.** The owner (2026-12-11): Edit each asks for the next file while the current one is
reviewed, always on, no setting; `docs/ai-tasks-next-plan.md` 4.4 "Missed: ask one file ahead".
Its cost: a run stopped, closed or switched has spent at most one request more than before, for
a file it never shows (D-080 priced parallel requests; this is one ahead, not three).
**Overturned by.** The owner; or rate limits making two at a time worse than one in practice.
**From.** D-080, D-142; `docs/ai-tasks-next-plan.md` 4.4 and question 8.
## D-327 — 2026-12-11 — A note's row shows its age where its folder was; the search names the group

**Decision.** D-307 as built in mdedit. In the Notes pane a note row shows, dimmed at its right,
how long ago its file changed (`fmt::age`: "now", "5 min", "2 h", "3 d", "4 mo", "2 y"), where it
showed the name of the folder the note is in, which was most often its group's own folder (the
"redundant library names" of the owner's note). A group row keeps the folder its new notes go in.
A pane narrower than 210 px shows neither, as it did the folder. Two notes of one title in one
group keep their folders, which tell them apart where two equal ages would not. A note not on
disk shows nothing beside its warning icon. The times are never read on the event loop: a re-read
on the worker takes them with the library, and a read on the event loop (the first list, which
is on the launch path when the pane comes back, and the read after a write) takes the library and
its sort only, the times following from a thread a moment later (measured: taking them there cost
the first frame 42 ms with 312 notes). A frame only looks them up; a save of a listed note
looks at that one file again (`Times::refresh`). An age is worked out when a frame is drawn, so an
idle window shows the age it last drew: no timer is added (no CPU at idle). The "Notes library"
list keeps its group headers while its query is empty; once a query is typed the headers go, so
each note's hint then starts with its group's name ("Personal › Money").
**Why.** The owner's choice of 2026-12-11 (D-307). The twins' folder and the narrow pane keep two
older tests' behaviour (`two_notes_with_the_same_title_are_told_apart_by_their_folders`, the
pane-width test).
**Overturned by.** The owner's look at the shots `library-sort-*` and `library-search`.
**From.** `docs/work-plan-2026-12.md`, phase 3, item 3; toolkit #363. On the toolkit pin
`2fe67cb` (D-323), the shots at the old pin `ce0a195` and at `2fe67cb` before this work were
compared byte for byte: all 787 were identical but the ten `runs*` shots, which draw the clock;
the exe grew 16 KiB with the pin alone.

## D-328 — 2026-12-11 — The library's sort is chosen in the Notes head and kept in `library.ini`

**Decision.** A sort button left of the Notes head's plus opens a menu of the toolkit's five
sorts, "Name", "Last changed", "Last opened", "Created" and "Manual", the one in use ticked. The
choice is written to `library.ini` in the library folder, beside the group files, with the
groups' dragged order (the toolkit's choice: it travels with the folder, and mdview reads the same
file; a line in each group file would rewrite the owner's Markdown to move one group). The pane,
and the "Notes library" list, show the library in that order (`order::arranged`). The folder
watch that looks at the group files every 800 ms while the pane shows looks at `library.ini`'s
stamp too, and reads the sort again when another window or mdview changed it. A library with no
`library.ini` is in the manual sort, groups by file name and notes as written: as every library
read before. The sorts order the notes inside each section, and the groups; sections keep the
order they are written in. Under a time sort a group goes by its newest note, notes and groups
with no time go last, and every sort is stable on the manual order (all the toolkit's).
**Why.** The work plan's phase 3, item 2 (the owner's go, 2026-12-11).
**Overturned by.** The owner's look at `library-sort-menu`; a wish to keep the sort per computer
rather than per library.
**From.** Toolkit #363, `docs/features/library-sort-ages-manual.md`.

## D-329 — 2026-12-11 — Opening a listed note is written in the library's `opened.ini`

**Decision.** When a tab opens a file the library lists (`App::open`: the pane, the "Notes
library" list, Recent, the Open dialog, a drop), the open is written in `opened.ini` in the
library folder (`times::record_open`: newest first, at most 1,000 lines, shared with mdview),
on a thread of its own since it ends in an fsync (4 to 5 ms), and the times held know it at once,
so "Last opened" shows it without a read. A file the library does not list writes nothing. A tab
restored by the session at launch is not recorded: the library is not read then. A log that
cannot be written loses that one open and says nothing. Opening a note is the first thing that
writes into the library folder without the owner editing the library.
**Why.** The "Last opened" sort needs the opens, and both apps show one library: the toolkit keeps
the log in the folder, separate from `library.ini` so its frequent writes never put the chosen
order at risk.
**Overturned by.** The owner preferring opens to stay out of a synced folder.
**From.** Toolkit #363.

## D-330 — 2026-12-11 — "Created" is the file's birth time, which a save on macOS and Linux renews

**Decision.** The "Created" sort goes by the file system's creation time. On Windows mdedit's
saves keep it (they replace the file with `ReplaceFileW`). On macOS and Linux a save writes a new
file and renames it over the old one, which gives the note a new creation time, so there
"Created" reads as the last save from mdedit. Where the system keeps no creation time at all, it
is the last change. Not changed here.
**Why.** The toolkit's finding (#363): the only fix would be a save that keeps the old file's
birth time, which macOS and Linux do not offer for a rename.
**Overturned by.** A save on those systems that writes in place, if one is ever wanted for other
reasons.
**From.** Toolkit #363, `library/times.rs`.

## D-331 — 2026-12-11 — In the manual sort, notes and groups are dragged between rows

**Decision.** Extends D-130 (a note dragged onto a group or a section). In the manual sort (and
so in any library with no `library.ini`) a held note is also dropped between two rows: in the
top or bottom quarter of a row, an accent line marks the gap, and the note's line is written
just above the note under the gap (`move_note_before`; from another file `add_note_before` there
first, then its line taken out of the old file, the order `library_move` always kept), or at the
end of the section above it. The middle half of a row is still "into its heading", as in every
sort. A group row is dragged too, only in the manual sort, by halves between groups; its place is
written in `library.ini` (`Order::move_group`), no group file is touched. Sections are never
dragged. No gap is offered where nothing would move. Escape and a lost press (focus gone) put
it back with nothing written. In the other sorts a drag is what it was.
**Why.** The work plan's phase 3, item 4 (the owner, 2026-12-09): the order is kept in the
library itself and travels with the folder. Keeping a row's middle as "into the heading" keeps
the drag the owner already knows, and every older drag test, as it was.
**Overturned by.** The owner's look at `library-manual-drag` and `library-group-drag`.
**From.** Toolkit #363 (`tree::note_drop`, `tree::group_drop`); `docs/archive/library-redesign.md`
3.4 ("notes only, never sections").

## D-332 — 2026-12-11 — The whole-file digest is made where the file's bytes are read, and only the files added together are marked

**Decision.** "File them" marks files with the same bytes (the plan's 4.3 row 3, without the AI):
when a file is added, the probe hashes its whole bytes with SHA-256 (`task_ui::whole_digest`,
`FileEntry.digest`) where the bytes were read anyway, on whatever thread that probing runs on —
the folder reads and the probes of an answered question on the window's job thread, the single
file added by name on the interface thread, as that add has always been read there. Nothing is
hashed per frame, and nothing is hashed over `ADD_MAX` (8 MB): a larger file is never read at
all. Measured once (the ignored test `cost_of_a_whole_file_digest`): SHA-256 of 50 MB in 21.2 ms
(about 2.4 GB/s), so the largest file the window can read costs about 3.5 ms, beside its read.
The mark is derived from the digests as the rows are drawn (`TaskScreen::same_as_of`), never
kept from the add, so a file taken out of the window updates the marks. Only the files added
together are compared: the library's own files are not read for this (a note the library lists
still takes part once it is in the window); a picture, another kind of file, one too large and
one that cannot be read is never hashed and never marked; two empty files are marked (their
bytes are the same: none). The mark draws on File them's rows only, greyed at the foot of the
row's line, in English as the window's words are.
**Why.** The digest at the read means no second read of the file and no new thread or ordering
rules beside D-250 to D-254; the bound makes the interface-thread case a few milliseconds.
Deriving the marks at draw is what makes "removing a file updates the marks" hold without a new
removal feature (the window has none yet). Reading a whole library to find twins of the added
files could mean reading hundreds of files for a mark the owner has not asked for.
**Overturned by.** The owner wanting duplicates against the library's own files, or the mark on
the other tasks' rows (then the probe scans the library folder, or the draw gate opens), or a
way to remove a row from the window (then the marks follow it, as they already do).
**From.** `docs/ai-tasks-next-plan.md` 4.3 row 3 and 9 row 10; `task_ui.rs` (`whole_digest`,
`same_as_of`), `app/task.rs` (`Probe::file`), `task_draw.rs` (`with_same`); the ignored
measurement `cost_of_a_whole_file_digest`.

## D-333 — 2026-12-11 — Edit each's run, and its request ahead, after the review of #54

**Decision.** Amends D-326 in five points; the rest of it stands. (1) A run covers the files the
window held when its button was pressed, ahead and in front; a file added during the run is not
sent, and when the run's files are done the window stays and says it waits, and the next press
sends it (the run's record stays open, as after Back). (2) Nothing is sent while Settings is
open: not the request ahead, and not the file in front either (the next one after an answer that
changed nothing, or one asked again after a rate limit on its promoted request). Closed, Settings
drops a request ahead that no longer fits, that file is asked for at its turn, and a run held
meanwhile goes on with the connection settled on. (3) An answer that changed nothing is compared with the disk before its file is
passed over: a file changed since it was sent stops the run at it, not done, and the window
says so; the next press asks for it as it is now. Stopping, not asking again by itself, for the
reason D-326 refuses a changed file at its review. A file that cannot be read or is no longer
UTF-8 is refused as changed. (4) A rate limit on a request ahead whose wait, as the provider
gave it, has not passed at its file's turn is said then, not asked again into the same limit;
with no wait, or one passed, it is asked again as D-326 says. A request ahead that became the
window's before its answer came keeps that fallback. (5) D-326's cost, "a run stopped, closed or
switched has spent at most one request more than before", did not hold after Back, another
instruction and the button again. It is now: each press of the button spends at most one
request asked ahead for nothing. A request ahead dropped for another instruction, connection or
next file stops asking ahead until the button is pressed again; Stop, close and a switch drop
the one out.
**Why.** The outside review of #54 (its last comment, items 1, 2, 3, 9 and 16), each shown by a
test that failed first. (1) and (2): nothing goes to a provider, or for a file, the owner did not
press the button for. (5): of the two ways the review offered, making the bound true or
rewording it, the bound was made true; the price is that a run whose instruction or connection
changes mid-way goes one file at a time until the next press.
**Overturned by.** The owner; or a run that goes one file at a time after a change of Settings
being slower than the owner will have.
**From.** D-326; the review of #54.
## D-334 — 2026-12-12 — The six card lists' scroll bars are the toolkit's `BarPointer`, one per bar where a card has two

**Decision.** The card lists over the window (the AI review's changes, the task window's files,
the plan card's group and page, the filing review's rows and comparison, the "what is sent"
card) keep the toolkit's `scroll::BarPointer`, not a hand-written grab. Where the pointer lives
follows the card: in `hunks_ui::ListState::bar` for the two lists drawn by `hunks_ui` (the AI
review and the filing review's comparison), in `task_ui::ListState::bar` and
`crate::sent_card::SentCard::bar` for their cards, and in `notes_plan_ui::NotesPlan` as two
(`tree_bar`, `page_bar`), because a `BarPointer` holds one press and says only `Down` or
`Across`, so one pointer on the plan card's two vertical tracks could not tell the tick and the
drawing which of them was held. The filing review's rows take their presses through the
`ScrollArea`'s own pointer (`pointer_press` and the rest) rather than a second bare one: the
area already owns the viewport the pointer works on, and its page keeps a line in view where
the bare pointers keep a tenth of the view, as the main window's other scrollers do.
**Why.** The audit row of `docs/toolkit-suggestions-2026-12.md` (2026-12-05, #220) named the six
copies of the same thumb code; the main window's bars had moved to `BarPointer` in #46 and the
cards kept paging by jumping the thumb to the pointer, with no repeat and a drag worked out in
`f32`. The task window's list gained a working thumb press: its `Hit::Thumb` hit won the hit
test, so the branch that grabbed the thumb was never reached and the thumb could not be dragged
at all.
**Overturned by.** A toolkit where one `BarPointer` can say which of several vertical bars it
holds (a held-bar id the caller chooses): the plan card's two would become one, and the
`ScrollArea`'s overlap might do for every card list.
**From.** `docs/toolkit-suggestions-2026-12.md`, the 2026-12-05 row "Six more copies of the same
thumb pointer in the card lists"; #46's `app/bars.rs` for the shape of the wiring. Built and run
on Windows; the paging, the repeat and the focus loss have a test per card list, each seen to
fail with that card's wiring undone.

## D-335 — 2026-12-11 — The log of opens has one writer; an open before the library is read waits

**Decision.** `opened.ini` is written by one thread of the window, in the order the opens came,
in place of a thread per open: two opens close together each read the log and the second write
lost the first's line. The thread starts at the first open and is drained when the window
closes (it waits at most 2 s). A file opened before the library was ever read (the pane hidden,
a file from the command line) is kept, up to 64, and written when the library is first read;
when it never is, the thread reads the library at the close to find which of them it lists.
Nothing is read on the launch path for it.
**Why.** The review of #53 (F11, F12). Reading the library at each open, to look the file up,
would put a read of every group file on the launch path.
**Overturned by.** A log that is appended to rather than rewritten (a toolkit change), which two
writers could share.
**From.** Review of #53, F11 and F12; `app/library_opens.rs`.

## D-336 — 2026-12-11 — The notes' times are read again when the pane shows, a sort is chosen, or the window comes back

**Decision.** Nothing watches the notes themselves (D-329's times are one look per note). The
times are read again, on their thread, when the notes pane is shown again, when a sort is chosen,
when the window comes back to the front, and when the folder watch finds `opened.ini` changed
(another window, or mdview, opened a note). A change this window made while such a read was out
(an open, a save) is put back over its result.
**Why.** The review of #53 (F10, F13): an age or a "Last opened" order left as it was after
another program changed it, or undone by a read that began before an open.
**Overturned by.** A watch of the notes' folders, if one is ever wanted for other reasons.
**From.** Review of #53, F10 and F13.

## D-337 — 2026-12-11 — A press in the notes pane that has not moved yet is let go of as a moving one is

**Decision.** A note or group pressed in the notes pane is let go of, moving or not, by `Esc`, a
pane switched or shut, a new window size, a new library folder, and the palette or any other
screen opened over the pane; the release after it does nothing (no drop, no open). An `Esc` that
lets go of a press not yet moving also does what it does otherwise (closes the palette, leaves
the pane): nothing showed that a note was held. An `Esc` during a moving drag only puts the note
back, as before.
**Why.** The review of #53 (F9): a press within its first 4 px survived all of these and became
a drop or an open later.
**Overturned by.** The owner's word.
**From.** Review of #53, F9.

## D-338 — 2026-12-11 — On a narrow pane the notes head's two buttons share the room left

**Decision.** In the notes head the switches show their names only where they fit beside both
buttons (sort and plus). On a pane too narrow for two 28 px buttons right of the three icon
switches (below 174 px), the two buttons share what is left, 2 px apart with a 4 px margin: 24 px
each at the narrowest pane, 160 px. Neither lies over a switch at any width.
**Why.** The review of #53 (F26): at 160 px the sort button's hit covered 12 px of the Notes
switch.
**Overturned by.** The owner's look at `library-head-160`.
**From.** Review of #53, F26.

## D-339 — 2026-12-12 — A held bar of the main window keeps what the window showed, and lets go when that changes

**Decision.** A press on one of the main window's scroll bars keeps, with the scroller it was
on, what the window showed when it was pressed (`ui::Shown`: the active tab, the second pane's
tab and its side, whether both panes show one document, and which list the left pane shows).
Every later use of the hold (a move, a due repeat, the release) first compares it with what the
window shows now; when they differ, the hold, its repeat and the drag are let go and nothing
scrolls. A left press while a bar is still held (its release was lost) lets the bar go first, as
the toolkit's own press elsewhere does.
**Why.** The review of #46 (1): the hold kept only the pane (`Scroller::Text` is "the pane with
the keyboard"), so after Ctrl+Tab the next move scrolled the document shown then. Cancelling on
each route that changes the document (Ctrl+Tab, a tab clicked or closed, a file opened, the
other pane given the keyboard) would need a call on every such route, now and in future; one
comparison where the hold is used covers them all, and costs a few compares per move.
**Overturned by.** A hold that should follow its document to wherever it is shown, which no one
has asked for.
**From.** Review of #46, item 1.

## D-340 — 2026-12-12 — Toolkit `5f1b1d2`: pictures in lists, tight lists in new notes, the reviews of #53, #51 and #369, Put in, copy names

**Decision.** Replaces D-323's toolkit pin: every live `markdown-shared-rs` crate in the root
`Cargo.toml` moves from `2fe67cb` to the toolkit's `main` after #372,
`5f1b1d2871d3035f823020d43200c26653d819de` (60 commits: #365, roadmap rows; #366, pictures in list items capped and a
click that gives one whole, opt-in; #367, a new note of File its parts keeps a tight source list
tight; #368, the library writers' fixes from the review of mdedit #53; #369, the parts fixes from
the review of mdedit #51; #370, "Put in…" for a part in review, opt-in, taken by its own branch;
#371, the fixes from the review of toolkit #369; #372, copy names for "Copy them in", opt-in,
taken by its own branch). The branch moved first to `05d7f45` (#370), then to `3e8f27b` (#371),
then to `5f1b1d2`, on the coordinator's word. The pin itself is the head of the toolkit branch
`feat/preview-pictures`, which is `5f1b1d2` and the preview's picture request (D-345), until that
branch is merged. The 1.0.6 updater test pin `49de4ec` stays. Their `docs/CHANGES.md`
entries: no item was deprecated, and the build and clippy (`-D warnings`) gave no warning. The
behaviour changes reach mdedit without a line of its own: new notes join tight lists (#367,
taken as the next decisions say); `files::create_new` never replaces a file made at the last
instant; new notes' file names are at most 255 bytes; a rename merges every matching row;
`save_parts_outcome` refuses on a changed receipt; parts undo leaves a later run's note and needs
the whole library read; every undo keeps a file saved over just before the bin; the library
writers keep line endings, match a section exactly first, keep `opened.ini` under 256 KiB, and
refuse a foreign `library.ini` or `opened.ini`; and from #371, `create_new` writes nothing
(`Unsupported`) where no way refuses a taken name, undo orders runs of one second and keeps
what an unreadable later record may own, `link_made_notes` claims no line the gate did not add,
a planned line the library holds already is not the run's, and a destination put back to its
original counts as changed. The test `undo_gives_the_owners_group_file_back_byte_for_byte`
failed on `3e8f27b` until the window's gate said what its add read (D-344). The opt-ins are taken in the commits after this
one, #368's last (it waits for `fix/review-53`). `Cargo.lock` changes only the nine `mdshared-*`
entries (the two `mdshared-app` entries trade places again): no third-party package is new or
moved. At `05d7f45`, of the 863 shots, 847 were byte-identical to `2fe67cb`'s; the 16 that differ show the
clock (`runs*`: the fixtures' times), the scratch folder's random name (`parts-undo-new*`) or
the system clipboard (`parts-review-rename-menu*`: Paste enabled or not; the two builds, run
one after the other, drew it byte for byte alike).
The exe grows from 11,559,424 to 11,578,880 bytes (+19 KiB).
**Why.** The work plan's phase 3, item 1 (pictures in lists), and the owner's word of
2026-12-11 on tight lists, are in the toolkit from #366 and #367; the reviews' toolkit fixes
from #368 and #369.
**Overturned by.** A regression found on the new pin that the toolkit cannot fix additively.
**From.** The toolkit's `docs/CHANGES.md` and commits from `2fe67cb` to `5f1b1d2`. Four tests
of `crates/mdedit-core/tests/undo_rules.rs` built a record with no runs folder in its library;
since #371 a runs folder that cannot be listed counts as a later run that may own every note,
so their fixture now makes the folder, as every run's record has it.

## D-341 — 2026-12-12 — A new note keeps a tight source list tight

**Decision.** Amends D-324 in one point: in a note File its parts makes, two parts that were
items of one tight list in the source (one mark, one column, no blank line inside either part or
directly before the later one) are written with a single line break between them, not a blank
line, whether they were next to each other in the source or other lines lay between. Anything
else at the seam keeps its blank line, and parts added to a note that was sent still get one.
mdedit takes it from the toolkit's `Plan::compose_new_note` (#367) with no code of its own; the
test `a_tight_source_list_stays_tight_in_the_new_note` holds it through the window's write.
**Why.** The owner's word of 2026-12-11: moved list items stay tight as they were in the source.
A blank line between every part turned each tight list into a loose one, which draws with more
room between items and is not what was written.
**Overturned by.** The owner.
**From.** D-324; the toolkit's #367 and its `docs/features/parts-new-notes.md` (check 7).

## D-342 — 2026-12-12 — File its parts after the review of #51: mdedit's items

**Decision.** Amends D-324. The items of the review of #51 that are mdedit's (2, 3, 10 to 16, 18),
each shown by a test that failed first: undo deletes nothing by path in its bin, only a drive with
no bin has its files removed by undo itself, and any other refusal keeps the file and the run
pending (2); a parts undo with a file kept by the bin says it is not wholly undone (3); a tab is
matched to a note through any path to it (10); a made note held unsaved refuses the parts undo
before anything changes (11); undo removes no file its question did not say it removes, and asks
again instead (12); new notes go in the source's resolved folder (13). Three choices: a source
listed in more than one place lists its new notes in the group of the library row the window was
opened from, and, opened from no row of the library, in none, with a warning, rather than in the
first found (14); a library file that is also the source or a sent note is not written by the link
step, the notes are made and not listed, with a warning, rather than refusing the run (15); a group
file the lines would push past the library reader's 1 MiB is not written, as the library's writer
now refuses for every write (the review of #53, F18; a test holds it for the link step) (16). On
the card, Apply, the footer and the report count from one rule (18). And the
toolkit's opt-ins for the same review: `Record::link_made_notes` in place of the window's own add,
`Record::parts_receipts_changed` just before the source write (a changed note leaves the source
whole), and `Bin::removes_for_good_at`.
**Why.** The review of #51 (its sorted comment). Listing the notes nowhere, or not at all, is
undone by hand in a line; listing them in the wrong group, or writing a file under "Leave it
whole", is what the review found.
**Overturned by.** The owner wanting the run refused for 14 or 15 instead.
**From.** The review of #51; the toolkit's #369.

## D-343 — 2026-12-12 — The library takes the toolkit's #368 opt-ins

**Decision.** Amends D-327 to D-331 and D-335 to D-338 in three points. A note moved between
groups is written into the other file as it was written (`library::written_note`,
`add_written_before`, `add_written_in_group`), except a note written with a whole path (from a
root, a drive letter or `file:`), which is linked by the library's rule as before, so a path of
the owner's disk is not carried into another file (`a_note_moved_to_another_library_file_is_linked_by_the_same_rule`
holds it); the library's two reads are taken with
`Job::finished`; and the refusal of `record_open` to write an `opened.ini` that is not the
library's own is said in the window, once for each reason, the file left as it is (the error of
`Order::write` was said already). No test can show the `Job::finished` race from the window (the
toolkit's own test holds it); the other two each have a test that failed first.
**Why.** The toolkit's #368, from the review of #53 (F5, F14, F16): its writers keep what the
owner wrote, and refuse rather than replace a file that is not theirs; the window has to take
the first and say the second.
**Overturned by.** The toolkit changing how a moved note is written.
**From.** The toolkit's `docs/CHANGES.md`, 2026-12-11 (`fix/review-53-library`).

## D-344 — 2026-12-12 — File its parts on the toolkit's #371

**Decision.** Amends D-342. On the toolkit's `3e8f27b` (#371, the review of toolkit #369), the
window's gate implements `Gate::add_links_read`, for every run kind's add; an error from
`Record::link_made_notes` stops the run (the notes made stay, nothing else is written, every
destination not written is passed as failed, the source is left whole); `create_new`'s
`Unsupported` is said in the report's words and the note's lines stay in the source; and the
parts undo question names `UndoPlan::later`, `restore_later` and `later_unread` in its own words
(the toolkit's `unread_sentence` is not part of mdedit's own parts sentence). Stopping rather than
going on unlisted: the toolkit's record may then claim nothing for the lines, and a source cut
for notes listed nowhere is what the review's finding 4 guards against.
**Why.** The toolkit's #371 asks it of mdedit (its CHANGES entry, "action"); the coordinator's
item 6. `undo_gives_the_owners_group_file_back_byte_for_byte` failed on `3e8f27b` without the
first.
**Overturned by.** The owner wanting the run to go on with its notes unlisted, as it did.
**From.** The toolkit's `docs/features/parts-new-notes.md`, "The review of toolkit #369".

## D-345 — 2026-12-12 — Pictures in the preview's lists are capped, and a click opens one whole

**Decision.** The work plan's phase 3, item 1, the owner's. The preview turns on the toolkit's
list-picture cap (#366): a picture inside a list item is drawn at the smaller of its item's text
width and 400 logical px. A click on any picture of the page (not only a capped one) opens it
whole over the window: the toolkit's scrim, the picture at its own size or shrunk to fit, Escape
or any press to close. No zoom, no pan, no caption: the smallest honest view, since mdedit had
none. The preview's server owns the renderer, so the opt-in could not be reached from the window:
the toolkit's `mdshared-md-preview` gains `Request::Pictures` and `Update::picture` on the
branch `feat/preview-pictures` (additive; nothing changes for a caller that does not send the
request, and the pipe's bytes are unchanged without one), and mdedit pins that branch's head
until it is merged, when the pin moves to the merge.
**Why.** A screenshot pasted under a bullet filled its item in the preview (674 px at the
default width); the owner asked for it capped and whole on a click.
**Overturned by.** The owner wanting a zoomable view, or the cap as a setting.
**From.** The work plan, phase 3, item 1; the toolkit's `docs/features/list-pictures.md`.

## D-346 — 2026-12-12 — The preview checks the answer against the click that asked for it

**Decision.** Amends D-345. The toolkit pin moves to `9cbd5c5799546abc7006e27dcdcfb73c26c27b43`
after toolkit #373, #374 and #375. mdedit binds a picture answer to the most recent eligible
release and to the document and text revision at its press. Changing text, ending the press or
starting another click, including a checkbox click, invalidates the old answer on both sides.
All preview panes use the 400 px list cap, including AI comparison panes.
**Why.** A server batch can answer while the editor is already showing another revision or taking
a new gesture. A checkbox press does not itself replace a pending server picture.
**Overturned by.** A protocol that names the document, revision and gesture in every reply.
**From.** The review of #63, items 9, 10 and 14, and the owner's word on the cap.

## D-347 — 2026-12-12 — A single click waits for the presented preview

**Decision.** Amends D-346. A picture activation uses the document and revision of the
presented preview and waits through the platform double-click interval. A newer press, scroll
or zoom cancels it. An exit refusal dismisses the picture so the message can be seen.
**Why.** The renderer can answer before the second press and can have newer pixels than the
window. A picture click belongs to the frame on screen.
**From.** The second review of #63.

## D-348 — 2026-12-12 — Confirm the visible undo question and click the visible preview

**Decision.** Amends D-347. Undo consumes the matching approval once, and a replacement
question waits for a fresh key or click after presentation. An unreadable record disables the
question. The preview refuses input while its geometry is ahead of the displayed page, and
drops a checkbox reply when multiple presses could have supplied it.
**Why.** The replacement question can authorize permanent removal. The preview server's
batches identify how many requests they took, so a task reply needs a single eligible press.
**From.** The third review of #63.

## D-349 — 2026-12-12 — File them names a copy from its title and refuses a taken name

**Decision.** On "Copy them in" and "Move them in", a copy is named from the title the model gave
(or the owner typed with F2), never on "Link them" and never from the AI-off plan's own titles.
The name is the toolkit's new-note file name of the words with the source's exact extension,
including its absence, at most 255 bytes (`copy_in::name_from_title`, shared). A title that gives
no name leaves the copy its own, and the row says so. Each explicit name gets its requested
destination or is refused on its row. Copies that keep their own names still follow D-215,
including numbering around the explicit names and reusing identical files. A change in the
approved rows or their named destinations stops the whole write and shows the updated plan.
The owner goes back to the file's own name by clearing the title. The toolkit change is
additive (`plan_named`, `Refused`, `NameFault`, `name_from_title`,
`NAME_MAX_BYTES`), from toolkit #372 and #375 at this app's pin, `9cbd5c57`.
**Why.** The plan (4.3, 1) and the brief: a name the model chose that is taken is more likely
another note than this file again, and telling them apart on the plan would mean reading both
files whenever anything changes; a refusal with "F2 renames it" is what File its parts does for
a new note's taken name (D-324). An empty title as the way back needs no menu on rows that have
none, and keeps the label and name together. Rechecking both directions gives the owner a
chance to review changes before any file is copied or moved.
**Overturned by.** The owner, by looking at the shots `task-files-names`, `task-files-names-taken`,
`task-files-names-edit` and `task-files-names-renamed`.
**From.** `docs/ai-tasks-next-plan.md` 4.3 and 9, row 9; the work plan's phase 5, item 3.

## D-350 — 2026-12-12 — "Put in…": a heading or new note its last part leaves is removed, and the list offers only what the plan takes

**Decision.** On File its parts' card, "Put in…" moves a part by editing the plan the write
reads (toolkit `parts::Plan::put_part`). When the part was the last of a new heading or of a new
note, that row is removed from the card and the plan (retired: it composes nothing, its number
is not used again), rather than left on the card saying it is empty. The list of places shows
only the places the plan would take the part (`can_put`, `can_name`): a new note unticked or
with a name the folder has, a note whose end is inside an unclosed block, or any place for lines
that hold one, is left out, not listed and refused. A name typed in "New note…" can still be
refused (its words), and says why in the footer with the field kept. A part moved by hand loses
the AI's confidence and reason on its row ("put here by you"); a note named on the card is the
owner's words and its title is not marked as the AI's.
**Why.** An empty row would show a note or a heading that can make nothing, with a tick that does
nothing, and the AI's answer never gives one; the owner's next move after emptying a note is
never to fill it again from the same row. Leaving out refused places keeps the list to choices
that work, as Write them up's list does (DESIGN 94). The AI's confidence was about the place it
chose, not the one the owner chose.
**Overturned by.** The owner wanting an emptied note kept to put parts back into it (then the
row stays, marked empty, and is not written), or wanting the refused places listed greyed with
the reason.
**From.** `docs/ai-tasks-next-plan.md` 4.1 ("Missed: Put in…"), `docs/ai-organize-plan.md` phase 7;
toolkit `docs/features/parts-put-in.md`; DESIGN 107.

## D-351 — 2026-12-12 — File its parts commits its source under the run lock

**Decision.** On toolkit `2344308d`, File its parts uses `Record::write_parts_source` for
every source cut. A run that leaves the source whole saves its outcome without replacing the
source file. Undo uses the record and full plan shown in its question with
`runs::undo_with_approved` and verifies link receipts against the text being replaced. If the
plan grew, Undo refuses. If a group cannot prove its links, Undo keeps those lines and their
notes and reports the next step. An interrupted undo offers to clear its recovery marker
after the owner reviews the record, library files, and Recycle Bin.
**Why.** An undo between the outcome save and the source cut could otherwise put back
destinations and then lose the source's lines. The confirmation has to bound execution.
**From.** Toolkit #376. Toolkit #377–#379's picture hit and viewport changes run inside the
embedded preview server, with the existing picture-cap request.

## D-352 — 2026-12-12 — A filed part can keep its lines in the source

**Decision.** With toolkit `744f4b1e` (#380), K and the row menu toggle a per-part keep mark.
The mark leaves the part's tick and destination alone and follows the part through “Put in…”.
The run's source setting applies to every unmarked part. Destination proofs still check every
filed line. The signed record
and the report identify copied parts by their source line ranges. Undo restores only changes
the run made, with the same file ownership and digest checks as other File its parts runs.

**Why.** One review can copy a passage the source still needs and move the rest. Showing the
source ranges in the report makes the result checkable against the card.

**From.** `docs/ai-tasks-next-plan.md` 4.1 row 3 and plan row 7. Phase 5 item 1 of the work plan,
DESIGN 108 and D-295.

## D-353 — 2026-12-12 — Library writes merge order and bound group reads

**Decision.** Toolkit `9d016e82` (#382). A sort change or group drop passes the order it
read to `Order::write_merged`. The window takes the merged order the write returns.
Group writers and the Markdown note card read with `library::read_text_bounded` and the
heading lookup and order reader use `files::read_bounded`. Add open file names the
group when the toolkit refuses a write, including a group already past the size limit or
one the added note would push past it.

**Why.** mdedit and mdview can write to the same library. A sort change should preserve
a group order written by the other window. The same limit on the writer and reader
keeps a group from disappearing from the pane after a write.

**From.** Toolkit #382, DESIGN 103.

## D-354 — 2026-12-12 — A request that names no connection is refused where every request is sent

**Decision.** `ai::conn_json` gives null for `Connection::Off`, and `Ai::ask` refuses a request
whose `conn` is null with "AI is off…", before the engine is started. Before, `Off` was sent as
an OpenAI-compatible request to the saved base URL, and only the commands that start a run
looked at the setting: "Try it again" in Write them up, the filing requests of a folder sort
after its scheme, and the retry of a split did not. Requests that name no connection at all (a
key, a CLI check, the local measuring of pictures) are not this rule's business.
**Why.** CLAUDE.md: the AI is off by default and nothing leaves the machine unless the owner
turned it on. One place cannot be forgotten by the next path that is added.
**Overturned by.** Nothing short of the owner changing that rule.
**From.** The release review of 1.8.0 (PR #69), High 1.

## D-355 — 2026-12-12 — Write them up stops when its record cannot be written again, and keeps the text its add read

**Decision.** In `notes_write::write` the record is written again before each thing the run
makes that the record must hold first (a folder, a copy whose bytes changed, a copy found
there already, the notes' digests, the read-back before the links). When that write fails the
run stops there, the report says "the record … could not be updated", and nothing more is
made. The links go through `Gate::add_links_read`: the record keeps the group file's text as
the window's one write read it, not a text read a moment before, and the headings the run
wrote are judged by that text. The text is kept only when the record still fits with room for
its signature and for what undo's checkpoints add (`record_fits`). The run's lock itself
(`RunLock`) is private to the toolkit: each write of the record takes it, and a record another
writer holds is exactly what now stops the run.
**Why.** Undo acts only on what the record holds (D-072, D-310). A run that went on past a
failed record write made files no record owned; a text read outside the write could give a
library file back without what another program wrote in between; a record a few bytes under
4 MiB lost its signature, and with it its undo.
**Overturned by.** The toolkit handing an application the run's lock to hold across its steps:
then the steps are written under it, as File its parts' are (D-351).
**From.** The release review of 1.8.0, High 3. DESIGN 95.

## D-356 — 2026-12-12 — A new note and a renamed library file never replace a file

**Decision.** "New note" in the Notes pane makes its file with `files::create_new` and takes
the next free name when the one it looked up was taken meanwhile; a note that could not be
linked is removed only while it still holds what was put in it. "Rename the file" links the new
name to the file (`std::fs::hard_link`, which refuses a taken name) and then removes the old
one; where the disk has no hard links (FAT, some shares) it is the look and the rename it was.
A name that differs only in case is renamed in place.
**Why.** `exists()` and then `write` or `rename` replaces a file made between the two (a sync
client, mdview, another window). Older than 1.8.0. The toolkit's no-replace rename
(`files/no_replace.rs`) is private; a public `files::rename_new` there would replace the link
and the fallback (to be asked of the toolkit, not built now).
**From.** The release review of 1.8.0, High 5.

## D-357 — 2026-12-12 — Undo's bin says what it takes can be taken back

**Decision.** `recycle::ForUndo` answers `runs::Bin::recoverable` with true, and
`SparingUnsaved` passes its bin's answer on. For a run with no signature (every run 1.7.1 and
earlier recorded) undo then hands a note or a picture in the group's folder outside the library
folder to the Recycle Bin, as 1.7.1 did, instead of keeping it "because the application's bin
does not say that what it takes can be taken back". D-310 stands: what undo creates or replaces
is still held inside the library folder, and a move with no signature is never undone.
`run_standing::writes` now asks the library file of a run of File its parts that listed a new
note in it, as the toolkit's `check_made` does.
**Why.** The toolkit asks an application whose bin is the system's Recycle Bin to say so
(`Bin::recoverable`); mdedit's never deletes (`ForUndo::recycle` recycles or refuses).
**Overturned by.** The owner wanting such notes kept: remove `ForUndo::recoverable`.
**From.** The release review of 1.8.0, 14. D-310, D-071.

## D-358 — 2026-12-12 — The release review's smaller fixes; what was left as decided

**Decision.** (1) Files from outside are read with `files::read_bounded`: a task window's file
up to its 8 MB, a plan's or a note card's source up to the length it was made from, the saved
prompts and the instruction history up to their limits. (2) An instruction history that is
there and cannot be read, or is over its limit, is left as it is and said in the window;
D-312's "reads as what it can" stands for a damaged file within the limit. (3) A dropped
engine client closes the engine's input and kills it only after six seconds, on a thread. (4) A
field's deadline is asked for only while its tick can reach the field. (5) File its parts reads
the library again before it places new notes, and refuses a new note in the library folder
itself. (6) A move's undo is run only when the record and what undo would do are what its
question said; else it asks again. (7) Ctrl+Z in the task window's and Split by AI's boxes.
(8) With no library folder on disk, a close starts no writer for the opens.
Left as decided: the close held once when `opened.ini` cannot be written (D-335, the review of
#63); an Edit each request ahead kept through Back and cancelled when Settings closes, not
while it is open (D-326, D-333). Left for the owner: a lock shared by mdedit and mdview for
library writes (`docs/STATE.md`).
**Why.** Each is a finding of the release review, shown by a test that failed first, except
(1)'s reads that only bound memory and change no answer.
**From.** The release review of 1.8.0 (PR #69), High 4 and items 6 to 15.

## D-359 — 2026-12-12 — A library file is renamed by `docs::move_no_replace`

**Decision.** Replaces the rename half of D-356: "Rename the file" in the Notes pane calls
`docs::move_no_replace`, which the tab's rename already uses, and `library_write::rename_new`
is gone. On Windows it is one `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`: no look and
rename on a disk without hard links, and never two names left behind. Elsewhere it is the hard
link and removal it was. A name that differs only in case is still renamed in place.
**Why.** The re-review of `faac1d4`: `rename_new` was a second copy of that function with a
weaker fallback on Windows.
**From.** D-356; the release review of 1.8.0, High 5.

## D-360 — 2026-12-12 — The AI task requires a fresh Enter after its picker and overlays

**Decision.** The Windows Add files picker has the editor as its owner. Its answer is posted
to the event loop, and the task ignores keys until that answer arrives. The files go to
the task window that opened the picker. The task's keyboard route ignores repeated Enter
throughout, including after a history or destination choice. Enter dismisses Options and
ends there.

**Why.** Windows runs a nested message loop for the picker. The old picker had no owner,
and winit can dispatch editor input buffered during that loop once the picker returns.
The task used to accept both a queued press and auto-repeat after an overlay closed.
Options also let the initial Enter through to the task.

**From.** The live File its parts run before 1.8.0 and #61's fresh-press handling.

## D-361 — 2026-12-12 — Edit each retries a briefly busy run record

**Decision.** Edit each retries a contended run lock for up to 100 ms. It checks the previous
checkpoint before retrying a state or request-total update. If it cannot close a full record,
it leaves that record in place and refuses to write the next file. If the final close fails,
it reports the error.

**Why.** The toolkit closes the lock's descriptor when it is done. A Unix child can inherit
the descriptor while starting, so an immediate follow-up write can find the lock busy. An
explicit unlock in the toolkit would remove that interval.

**From.** The 1.8.0 CI failures in Edit each. DESIGN 83.

## D-362 — 2026-12-13 — Input stays with the screen that took it

Focus loss releases the AI review and the Notes and Import cards, including the Notes plan menu
and macOS Control-click release state. A visual block ends its selection drag as it closes.
The preview paints a frame, selection and scrollbar only for the active tab. An outside press
on a task popover dismisses it. Opening the keyboard palette cancels a pending picture.

From the 1.8.0 gap review, items 1–4 and 12. DESIGN 72 and 83.

## D-363 — 2026-12-13 — Edit each retries busy locks through the event loop

This replaces the synchronous retry in D-361. An Apply retry belongs to the unchanged review.
A busy final checkpoint can retry after the task closes. A checkpoint checks the expected record
on every attempt and preserves the prior checkpoint on refusal. The fit check includes the new
request totals. The app shows a checkpoint failure after the file result so that it stays visible.
An atomic caller-revision check needs a toolkit `Record::close_if_current` that calls
`record_revision` and `close_locked` under the same `RunLock`. Explicitly unlocking on release
would also avoid the Unix fork inheritance interval from D-361.

From the 1.8.0 gap review, items 5, 8 and 14. DESIGN 83.

## D-364 — 2026-12-13 — Library reads reject special files and undo approvals expire when they change

mdedit's bounded library reads open nonblocking on Unix and verify that the descriptor names a
regular file. The sort writer also checks the pathname before handing it to the toolkit. In the
toolkit, put the nonblocking open and descriptor check in the bounded and stable readers, and
use those readers for the library and its order and opened log. That closes the check-to-open
interval on those shared paths.

The verified unlink gate refuses a body with a leading U+FEFF after BOM decoding. In the toolkit,
strip the byte BOM once and use that decoded body for receipt creation, comparison and unlink
composition. Pass the BOM separately when encoding the result. The recovery dialog remembers
the marker and record it showed and compares them again on confirmation. In the toolkit, put a
unique token in each intent and compare the approved token and record under `RunLock` before
unlinking the marker. The pinned API leaves a check-to-lock interval.

From the 1.8.0 gap review, items 6, 10 and 11. DESIGN 100 and 103.

## D-365 — 2026-12-13 — Filing and cross-group moves keep verifiable copies

mdedit refuses to cut a part whose duplicate match ignored trailing whitespace. The review can
mark it to stay in the source. In the toolkit, compare the full line in the duplicate search and
keep the existing line-ending handling. A copy-only run checks the source again before it saves
the outcome. The toolkit's parts Undo must keep the old cut digest until the final source check
succeeds, or retain it separately as the recognised retry state while marking the restore spent.
Retiring it early leaves no recognised digest if the source reverts to the cut bytes mid-undo.

A failed cross-group move takes back the insertion only when the original listing is still
present and the destination still holds the text the move wrote. The existing partial-move
message applies when either proof fails.

From the 1.8.0 gap review, items 7, 9, 15 and 17. DESIGN 103 and 108.

## D-366 — 2026-12-13 — A partial library move preserves the destination

This replaces the rollback in D-365. A cross-group move captures the source row's exact
line text and parsed entry before adding the destination. Before removing the old listing,
it checks that row again and verifies the destination text it wrote. A refusal leaves the
destination alone and names both groups. The pinned replace API cannot prove that a rollback
still owns its insertion while the original listing survives. Shared coordination would
need to cover both group files and every participating writer.

For filing, amends D-365. A duplicate can supply a cut only if every whitespace-folded match
in the destination has exact line content. The toolkit proves a non-hidden folded match but
does not identify its location. Checking every candidate keeps a hidden exact copy from
vouching for a non-exact visible one. The owner can mark the ambiguous part to stay in source.

From the second gap review, items 1 and 2. DESIGN 103 and 108.

## D-367 — 2026-12-13 — Read external text through a regular-file descriptor

Instruction history strips one UTF-8 BOM before parsing. On Unix the mdedit library reader
uses the toolkit parser over checked descriptors and reads an untitled note's first heading
from a bounded prefix. A special file uses its filename. Edit each uses the same regular-file
check before Apply. In the toolkit, use a nonblocking open and check its descriptor in the
stable and bounded readers, the library title fallback, and the reopen inside `rewrite_into`.

From the second gap review, items 3 and 4. DESIGN 83, 101 and 103.

## D-368 — 2026-12-13 — Exit finishes pending rewrite checkpoints

Extends D-363. Interactive exit or restart drains queued checkpoints within their existing
100 ms retry windows. A refusal keeps the window open once so the warning can be read.
Timed exit drains the same queue and reports a refusal on stderr. The opens log retains its
separate two-second close budget. This concerns record saves already queued after a rewrite.

From the second gap review, items 5 and 6. DESIGN 83.

## D-369 — 2026-12-13 — Require complete listings before deleting or planning a group move

A pane may show part of a library. Delete checks every group again at confirmation. An unreadable
group or omitted entry leaves the file in place. Move reads its selected group's titles through
checked descriptors and uses the same complete listings to decide whether another note uses a
picture. The toolkit still owns the final move checks and writes. Group rename compares file
identities for case aliases and asks the OS to refuse replacement at the rename itself.

## D-370 — 2026-12-13 — Keep rewrite evidence when its pathname might have been reused

Extends D-363 and D-368. mdedit keeps an empty rewrite record after a failed write or cancellation.
The pinned toolkit offers no unlink operation conditional on both file identity and record revision.
A known read-only source is refused before a record is created. Apply retries compare the review,
its original and the approved result. The final signature allowance applies even with unchanged
request totals.

## D-371 — 2026-12-13 — Check file kinds at the action that reads them

Extends D-367. Cut into notes, its request preview, plan preflight, Write the note and saved prompts
read bounded regular files. NUL bytes in instruction history cause a read refusal so a BOM-less
UTF-16 history survives updates. Focus loss cancels outstanding Move and Markdown-note presses.
## D-372 — 2026-12-13 — Edit each invalidates a request ahead when Settings changes it

**Decision.** Replaces D-333 point (2)'s cancellation on closing Settings. Settings still holds
new Edit each requests until it closes. Choosing Off or a different connection drops an
incompatible request ahead at once, including one that has advanced to the front. Model and
effort changes invalidate a held answer or request ahead that used the old settings. A dropped
request counts against D-333 point (5). Off withdraws queued engine requests and closes the
engine's input so it cancels work it already accepted. A completed review remains available.
After a connection change the front file that lost a promoted request can be sent again when
Settings closes. **From.** The 1.8.0 release gate.

## D-373 — 2026-12-13 — Release-gate write guards at toolkit 9d016e82

**Decision.** Ask to delete from a fresh complete listing and require a new answer if the
group path's file identity or bytes change. Windows verifies and deletes by handle. Group
directory entries that resolve to a listed note are protected. File creation receipts at this
pin do not carry an identity, so a failed follow-up leaves the pathname and reports it.
Move reads and picture ownership are prepared off the event loop. Apply requires complete
listings and checks carried files against a new ownership scan. Windows holds a read handle
that excludes writes and replacement of the destination group through source removal.
On Unix mdedit checks the destination again after writing and restores the source when its
post-edit text still matches. The toolkit's two-group operation will replace those app paths.

The pinned run writer keeps its lock and its signing code private. The app's expected-record
check immediately precedes `Record::close`. The toolkit's expected-revision close must compare
the caller's expected revision under the same lock that writes the record. mdedit's recovery
clear takes the pinned run lock before it compares the record and marker. Replace it with the
toolkit's conditional intent-clear call. Edit each checks bounded regular-file bytes immediately
before `runs::rewrite_into`. Its final bounded open, preimage comparison and conditional replace
belong in the toolkit with the journal. Moves still need descriptor-checked reads in the
toolkit's preflight as well as mdedit's complete listing check.

For move recovery, `mdshared_app::moves::run` must durably record each rewritten file's old and
intended new digest and its edits before the first replacement. A checkpoint refusal must stop
before mutation. Recovery should compare each file against both digests and the recorded
locations, so a crash before or after each edit can be distinguished from an intervening user
write. Undo needs its own durable intent and progress checkpoints instead of executing
`run(..., None, ...)` and only marking the record at the end. The toolkit also needs the approved
group home as a cleanup boundary when it is outside the library. Remove only real empty
descendants from verified moved source paths, never the home itself. Test interruptions at
each journal and file boundary and a move out of nested folders in an external home.
**From.** The replacement branch review and the 1.8.0 release gate.

## D-374 — 2026-12-13 — Launch checks govern companion repair and a linked preview watches for exit

**Decision.** Launch can clean up previous update files locally. A launch with checks on can
also repair a missing companion from the current version's manifest. Manual Check for updates
can repair it with launch checks off. The preview courier checks liveness after the opening
grace, then every four seconds while linked. Successful probes leave the event loop asleep.
This extends D-097, D-102 and D-105 past their bounded focus and input checks.
**From.** The 1.8.0 release gate and D-101.

## D-375 — 2026-12-13 — A capped library says how many groups are omitted and a new split lists matching files

**Decision.** Keep the toolkit's bound of 512 group files. The Notes pane shows how many it
left out, independent of filtering. Delete and group Move require a complete listing at
confirmation. Split rechecks the on-disk group count before writing even to an existing
destination. A new split group starts with matching files selected. The writer verifies their
bytes and lists them without overwriting them, including after the previous group file was
deleted. **From.** The 1.8.0 release gate.

## D-376 — 2026-12-13 — AI Off waits for the engine and keeps credential work

Extends D-372. Preferences invalidate requests ahead and promoted requests when their effective
connection, endpoint, model or effort changes. Off signals the engine independently of its stdin,
withdraws queued provider work and closes stdin after queued credential mutations. The engine
prepares request bytes before the transport admission check. Settings shows shutdown in progress
until the engine has exited. If it exits before acknowledging a key change, mdedit reports that.
The greeting advertises support for the independent signal.

## D-377 — 2026-12-13 — Approvals use checked worker snapshots

Extends D-373 and D-375. Delete checks listed paths by filesystem identity on a cancellable worker.
Its answer revalidates the selected file and checked group revisions. Windows deletes by handle.
Unix moves into a private recovery directory, verifies what moved and restores an unexpected
file without replacing a new arrival at the original path. Group Move cancels superseded planning
jobs and compares the current home, note selections and ownership against the preview. It checks
the worker's inputs before committing and before moving each carried file. Split compares and
verifies relinked notes using bounded regular-file descriptors. The toolkit's checked move
preflight, two-group commit, conditional run close and rewrite, and move journal still wait. The
pinned move writer itself folds case in destination collision checks and link remapping.
The app's preview can distinguish two case-only picture names, but pinned Apply refuses
them on macOS. The writer must preserve exact paths or verified identities there.

## D-378 — 2026-12-13 — Observe the linked viewer's lifetime

Replaces D-374's four-second probes. On Windows, identify the viewer process from the instance
listener and wait on its process handle. The editor loads Windows IP Helper only when it looks
for that listener. On Unix, block on the listener's lifetime lock. The
courier attempts to attach at startup and when an update is received. The existing bounded
focus and input checks cover a viewer whose lifetime cannot be observed.


## D-379 — 2026-12-13 — Own the AI engine's providers through shutdown

Detection and runs enter the engine's job registry before spawning a provider. On Windows
the engine and providers enter Job Objects before their primary threads resume. On Unix the
editor supervises the engine's process group. Off closes transport admission, drains queued
credential changes in input order and ends only after the engine and its provider tree exit.
An enabled connection selected during this interval looks up its settings on engine exit.
This extends D-376.

## D-380 — 2026-12-13 — Hold the Split lock from comparison through the checkpoint

Split reads its source and record through bounded regular-file descriptors. At the current
pin the app holds the toolkit run lock while it stages the signed checkpoint and replaces the
compared record. For each new note it checkpoints its identity and digest before publishing
the file. Split Undo preserves same-content replacements. Superseded read-only scans have one
replaceable pending job; approved Move Apply keeps its selection fixed while the worker
validates and commits. Delete rechecks every listed target, including missing ones, and on
Unix keeps the group at an exclusive recovery path until the user removes it.

## D-381 — 2026-12-13 — Observe one local viewer registration and bound TIFF decoding

The viewer-exit wait follows the local authenticated registration. Linked tabs subscribe to
one operating-system wait per endpoint, and unlinking drops the subscription immediately.
The macOS TIFF paste fallback checks decoded bytes as well as compressed size and dimensions.
It runs AppKit conversion on a worker and uses the result only for the original editing
position or task.

## D-382 — 2026-12-13 — One supervisor owns AI shutdown

Refines D-379. Settings shows that shutdown is in progress as soon as AI is turned off. One
supervisor signals cancellation, closes input, and confirms termination with a deadline. If
it cannot confirm termination, Settings reports failure and restarting mdedit is required
before using AI again. Windows Off terminates the engine's enclosing Job Object, including
its provider processes. A successful provider command can leave its login browser open.
On Unix, Off confirms the engine and signals its process group before releasing the leader's
PID. Orderly cancellation also checks and stops known provider descendants where the OS
allows it. A helper that leaves the group and becomes detached before it can be identified
can outlive Off. Manage such a helper separately. Pictures count as sent after the CLI input
write succeeds or an HTTP response verifies that the request reached the server.

## D-383 — 2026-12-13 — Publish Split in signed batches and check disk approvals at disposition

Extends D-377 and D-380. A worker stages and checkpoints batches of Split notes before
publishing them. The checkpoint is signed relative to the actual library, published by
renaming over the record entry, and refused if the record or staging directories changed.
Undo verifies the note's identity at disposition even when its bytes match. A note sent to
the system Recycle Bin or Trash is first verified in a private staging folder, so restoring
it from the bin uses that folder. Delete hashes listings before its final listed-target checks.
Move verifies note content even if a sync preserves timestamps, defers document edits during
commit, and accepts the worker's library refresh only while it is current.

## D-384 — 2026-12-13 — Keep the bounded Split adapter at the pinned toolkit revision

The main branch calls the pinned toolkit writer all at once. It offers no boundary for
checking the opened note, checkpointing its creation identity before publication, or holding
a lock from a bounded record comparison through replacement. Keep the existing adapter and
make staging cleanup nonrecursive. It removes proved entries or empty directories and reports
anything left. Legacy Split records without creation evidence keep their notes. Preview
preflight and recycling run on workers. Recycling rechecks the notes, listing and source before
disposition. The optional activity log refuses symlinks and streams.

Move bounds ownership hashing at 128 MiB and commit metadata checks at 100,000 entries. Once
indexed, notes are checked through identity and file change time during commit. Pictures whose
ownership cannot be confirmed stay in place. The library read generation keeps a commit
snapshot from replacing a newer read or a recorded invalidation.

## D-385 — 2026-12-13 — Confirm provider cancellation before replying

A request stays registered until its worker reports the result of cancellation. An unconfirmed
termination reaches the editor even if the original request was dismissed. The CLI reads only
bytes ready on its pipes and closes the read ends on wrapper exit. The detached Unix helper
limitation in D-382 still applies.

## D-386 — 2026-12-13 — Bind Split checks to the approved plan and source

Split verifies the source in its original encoding. A task Split plans directly from its
bounded read. Destination edits use cached names on the card while the worker resolves new
candidates, computes group link paths and checks the current home. A result follows the
plan edits that made it. Pointer and selection changes leave it valid. A note can open
automatically after read-back and only if any later recycling check still approves it.
A note that is also the source, including an alias with the same file identity, prevents
recycling. Failed batch checkpoints remove proved drafts and report anything left. Split
synchronizes new directory entries as well as the run checkpoint before closing a published
run. If the filesystem refuses a directory sync, it keeps
the source and reports the failure.

## D-387 — 2026-12-13 — Count every directory entry checked for picture ownership

The Move allowance includes names skipped while reading directories and names seen again
after a move. If the ownership scan reaches its byte limit, the Move card and report
explain that pictures stay where they are and their relative links are updated. Accepting
a new library order invalidates outstanding library snapshots.

The provider's input pump stops and releases the prompt when the wrapper exits. Unix
writes through a nonblocking pipe. Windows cancels a pending synchronous write on the
pump thread. The engine joins the pump before finishing the request.

## D-388 — 2026-12-13 — Activate Split's first note from the verified load

The Split worker keeps each verified note's file identity and digest. It reads the first
note through a bounded regular-file handle after the run and library refresh, and returns
decoded bytes to the window only when both proofs match that handle. The window installs
those bytes directly. A changed note or a tab with unsaved work is reported in the result.
The same preview worker queries the source's Recycle Bin availability.

Task Split accepts the run report and refresh before advancing to the next file. Only a
completed publication marks a file done. Its automatic AI request uses the submitted
instruction and connection, and is dropped when the current values differ. The link
writer checks the approved home against the group text it composes from. Split syncs the
parent of each new library directory, including the library root.

## D-389 — 2026-12-13 — Use a cancellable provider pipe and a single Move check allowance

The provider on Windows gets the read end of a synchronous pipe created by the engine,
so the prompt writer can be cancelled if a descendant retains stdin after the wrapper
exits. Unix uses a nonblocking writer. Move starts its existing allowance before Apply
validation and uses it for ownership directory reads, both snapshot comparisons, and
the checks immediately before writing. Accepting a library order, including a local
sort or drag, cancels older reads. The Split card owns its cache and an unfocused
startup leaves the caret interval unqueried until the timer is armed.

## D-390 — 2026-12-13 — Prepare recovery before asking for Undo consent

The run worker hashes Finish's notes and checks the approved Split home against the group
text used for the new links. It prepares Undo and the Recycle Bin warning against the run's
file identity and bytes. The window checks that revision when the user confirms and retains
the separate approval for permanent removal. Move's existing work allowance includes the
initial group enumeration and each link lookup in the ownership scan.

## D-391 — 2026-12-13 — Make the Undo question dismissible

D-390's read-only Undo preparation has its own worker slot. Escape or Close drops its result
without waiting for disk. Confirmation runs Split Undo on the write worker, with the window's
unsaved paths, the approved record revision and separate consent for permanent removal.

## D-392 — 2026-12-13 — Check filing and recovery away from the window

Split Undo names a group file it may remove permanently and refuses before the writer if a
modified tab holds it. Finish hands the checked marker back to the window. Clearing it verifies
the record and marker again under the run lock on the write worker. Dismissing an Undo question
drops its worker's result and lets a new worker start if disk is still holding the old one.
A retained directory whose parent did not flush carries its identity on the Split write worker
until the next attempt flushes it.

## D-393 — 2026-12-13 — Bind workflow results and retain a parent-flush witness

A new library directory carries a synced witness until its parent's flush succeeds. A later
window or process verifies and completes the flush before reusing the directory. Workflow
checks follow the request that initiated them. Dismissal cancels between disk calls and
another request can proceed while the old call returns. Parts submissions retain their
selection, options and connection through preparation, preview and retry. Prompt history
has its own ordered queue, so a stalled history folder cannot hold the document-write barrier.

**Why.** A new listing or changed task can invalidate a pending result. A failed directory
flush needs evidence that survives the worker and process that created the directory.

**Overturned by.** A shared API with equivalent cancellation, receipt, and publication guarantees.

**From.** Round 11 of the 1.8.0 release review.

## D-394 — 2026-12-13 — Bind worker replies and serialize settings-file updates

A worker result carries the generations of the UI state it can change. A newer navigation,
selection or workflow drops the old view update. A write that already ran still reports its
completion and invalidates cached disk state. Files and tab stamps each keep one pending
refresh. A stalled folder cannot delay a tab's stamp. History and prompt updates acquire
one lock per file, verify the starting revision at replacement and acknowledge pending
mutations before Exit.

**Why.** A late result can focus the wrong document or show a picker for another row. Two
windows sharing settings can otherwise overwrite one another's additions.

**Overturned by.** Shared APIs with equivalent generation, serialization and exit guarantees.

**From.** Round 12 of the 1.8.0 release review.

## D-395 — 2026-12-13 — Apply disk outcomes even after the view changes

Refines D-394. A completed worker always releases its busy state and applies its disk
outcome. That includes tab paths, cache invalidations, failures and deferred work.
The originating view's generation governs navigation, caret changes, dialogs and list
installation. Same-tab selection and every AI runs row change advance the generations
used by pending navigation. Starting a title edit cancels a pending File them name check.

Prompt and history writers sync the containing directory before acknowledging durability.
They stop waiting for a held settings lock after three seconds. A failed history save leaves
the window open so the user can retry the change or close again. History saves affect the
exit barrier. Document writers drain deferred editor work as soon as their barrier clears.

**Why.** Another file can open while a writer is busy. Its arrival cancels the old navigation
and leaves the completed disk operation in effect. The window still needs its actual result.

**From.** Round 13 of the 1.8.0 release review.

## D-396 — 2026-12-13 — Keep worker outcomes bound to their files and view

File them returns each recycled source and the destination proved by the move. The tabs that
held those sources follow the destination before old-path stamps are applied. Rewritten copies
and in-flight loads read the destination. File them uses the same effective home on its card
and in its final link write, and adding files to a group requires that group to exist. A refused
copy write reports paths that may remain. Drops during a write receive a refusal that survives
the completion message.

Background Notes listing delivery waits for the document writer. Compare and Add this file
carry their originating tabs, and Replace All's confirmation also checks Results and Settings.
The shared prompt cache accepts reads in sequence and refreshes visible Settings after installing
a list.

Exit initially waits for ordered prompt and history writes. If work is still pending after
four seconds, the window offers another Close to exit without waiting or saving the session.
The editor keeps existing recovery files and still asks about unsaved documents on manual
exit. Timed exit reports the unfinished save and continues. A filesystem call already blocked
by the OS can finish independently of this choice.

**From.** Round 14 of the 1.8.0 release review. Refines D-394 and D-395.

## D-397 — 2026-12-13 — Release fixes cover ordinary use, crashes and regressions

**Owner, 2026-12-13.** “note findings and leave extremely unlikely issues.”

**Decision.** Fix failures users can encounter with normal files and clicks, a sync client,
two windows or both apps open, one crash or power cut, or a slow disk that still responds.
Fix every crash or abort, data loss in ordinary use, and any regression against `main`.
Record the remaining findings and their triggers in STATE. These include deliberate
tampering, links or files swapped mid-operation, a stopped network share, case-sensitive
volumes, Unicode normalization collisions, two consecutive crashes, exact-instant timing,
and allocation failure.

This replaces the 1.8.0 release brief's rule that nothing rated Medium or higher could remain,
and defines which STATE entries hold a release under the first check in RELEASE.

## D-398 — 2026-12-14 — Coordinate library changes and review legacy moves

**Decision.** Adopt the release-lock toolkit at `0cb5ec49`. Group writers, sort
order and the opened-note log use the same library lock. A move between two
groups checks both group texts and writes the destination before removing the
source listing. Checked Move writes a signed journal before transferring files.
AI runs prepares and confirms Move Undo on disk workers, tied to the reviewed
journal revision. An unsigned 1.7.x move requires a separate approval showing
the paths and exact edits. A whole-library return also needs a folder chosen
by the user. A file whose return would break a link is listed as kept.

The same pin takes the toolkit's picture fixes. The preview uses the owned
pixel buffer and retries a failed display update once per view or text.
Keep the original 1.0.6 manifest parser as a test fixture so that checking
release compatibility no longer needs a second toolkit dependency.

**Limit.** Other programs that write without the lock can still act between
the final check and the filesystem operation. An interrupted move between
group files can leave a listing in both. Repin to the merge of toolkit PR #387
in a separate pin-only change.

## D-399 — 2026-12-14 — Ship 1.8.0 with the recorded issues

**Owner, 2026-12-14.** “note unlikely to happen issues to be fixed later and go for release.”

**Decision.** Ship 1.8.0 with the recorded known issues, without fixing them for this release.
Fix them after 1.8.0. This narrows D-397 for the release.

## D-400 — 2026-12-14 — Use just the fill for pointer hover on frosted menus

**Decision.** Extend D-320. Opt all mdedit frosted menus into
`Glass::with_pointer_hover_fill_only()`. A hover keeps the fading fill. Keyboard navigation
keeps the contrast strokes when its highlight is faint. Opaque menus retain their highlight.

**Why.** The owner reported a line appearing as the pointer hovered menu items. The two
strokes are helpful for finding the keyboard highlight and read as a separator during a
pointer hover.

## D-401 — 2026-12-24 — Releases no longer carry Hub's files

**Decision.** The `publish` job writes no `hub.txt` and no `release-notes-<version>.md` asset, and
`tools/write-hub-txt.ps1` is gone. This replaces D-231 and the
`hub.txt` part of D-098. The version resource stays: Explorer and
the installer show it.

**Why.** Hub is retired. mdedit's own updater reads `mdedit-update.txt`, `mdedit-update-2.txt` and
`mdedit-update-macos.txt`, and no release of mdedit ever read `hub.txt`.

**Overturned by.** The owner.
