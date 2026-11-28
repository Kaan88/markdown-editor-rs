# Filing one note's parts into the others: a plan

Written 2026-11-28 for the owner to approve. "You" in this document is the owner. Nothing here is
built. It answers GitHub issue #16 and follows `docs/ai-library-plan.md`, whose machine (gather,
ask, check, plan, look, write, record, undo) it uses again. Where it decides something, the
decision is drafted in section 8 so it can go into `docs/DECISIONS.md` as it stands. Section 10,
the window reviewed for usability, was added the same day at the owner's word; it changed 3.1,
3.7, 3.10, the mockups, the phases and the questions. The owner then asked for new headings in
the first cut (question 4): 3.3 to 3.6, 3.8, the review's mockup, the risks, the phases and the
draft D-293 were rewritten for it. Last, the owner named all five tasks and asked for a tooltip on
each: section 2, 3.11, 4.7, phases R, T1 and T2 and the drafts D-299 and D-300 are from that, and
the new task's shots, files and stored words are called `parts` throughout.

**What I read.** `CLAUDE.md`, `docs/STATE.md`, `docs/PLAN.md`, `docs/ai-library-plan.md`;
`docs/DECISIONS.md` D-030, D-074 to D-081, D-089, D-140 to D-145, D-151 to D-155, D-162, D-167 to
D-171, D-191 to D-193, D-200, D-205, D-226 to D-230, D-243 to D-245; `docs/DESIGN.md` 76, 79, 83,
86, 92 to 95. The code at `a1f61a8`: `app/task.rs`, `task_ui.rs`, `task_draw.rs`,
`notes_task.rs`, `hunks_ui.rs`, `overlays.rs` (the runs list), `mdedit-core`'s `hunks.rs` and
`prefs.rs`, the engine's `proto.rs` and `api.rs` by function. The shared crates at the pinned
`84c0fc8`, read with `git show` (the checkout in `..\markdown-shared-rs` on this PC is at
`48eedb8`, older than the pin): `docs/CATALOGUE.md`, `runs.rs`, `split/answer.rs`, `files.rs`.
Issue #16 and its one comment. Shared paths below are at that pin.

**What I did not do.** No build, no run, no request to any model: what a model returns is a
design here, not an observation. Nothing was measured; the byte figures are arithmetic.

---

## 1. What is asked

A group of the library holds several notes and one `uncategorized.md`. The reporter wants one run
that reads the source note, decides which parts belong in which existing note, puts them there,
keeps what each note already holds, makes no duplicates, and shows every change before anything
is written.

"Rewrite them", which this plan renames Edit each, cannot do it, and that is by design.
`task_rewrite_next` takes the next ticked file and `task_rewrite_begin` sends
`core_ai::prompt(&instruction, &text)` of that one file (`app/task.rs:2282`, `:2295`, `:2333`). A
request never sees another note (D-142). The tick "Let it add to notes I already have" is D-079's,
for pictures; in this build it is never on and never enabled, and its line says "Not in this
version" (`notes_task.rs:37`, `:72`, `:84`, `:92`).

---

## 2. The decision

**A fifth task in the AI task window, "File its parts".** One note is taken from; the other
ticked notes are filed into. The model answers with line ranges of the source, the number of a
note and the line of a heading in it. The moved text is the source's own lines. The one thing the
model may word is a new heading where none fits: one line, cleaned, shown and ticked on its own
(3.3). A card shows every file that would change, with a tick per part, before one button writes
them all.

| Option | What it would be | Why not, or why |
|---|---|---|
| A mode of Edit each with every note in one request | The model sends back the new text of every note | Not chosen. The model would write every file whole, so "keeps what each note holds" could only be checked by reading every change of every note. The answer is as long as the group (the engine caps a Claude answer at 64,000 tokens and any answer at 2 MiB: `bins/mdedit-ai/src/api.rs:19`, `:89`). It gives up D-030 for the task that needs it most |
| The Write them up tick (`Tick::AddToNotes`) | Write them up also adds to existing notes | Not chosen. That tick is D-079's promise about pictures. Write them up sends pictures and writes notes whose text the model wrote, reviewed as whole notes (D-205). Moving your own lines is a different contract and a different review |
| A command of its own outside the window | A card opened from a note's row | Not chosen. The window already has the file list, the instruction, the saved prompts, "Show what is sent", Stop and the AI-off state. A row of the Notes pane already opens it on a group's notes (`task_from_library`, `app/task.rs:846`) |
| **A fifth task in the window** | This plan | Chosen. The kind of work stays your choice (plan 3.4), and the contract is the split's: ranges for your lines, and no words of the model's but a heading, where the split has its title |

**The names** (the owner, 2026-11-28). The new task is **File its parts**, and with it all five
tasks are named for what happens to your files. The switch reads `Write them up | File them | Cut
into notes | Edit each | File its parts`.

| Was | Is | In a narrow window | Why |
|---|---|---|---|
| Write notes | **Write them up** | Write up | Your pictures and text are written up as new notes |
| File them | **File them** | File | Kept. Whole files go into the library |
| Split them | **Cut into notes** | Cut | Keeps the AI task apart from the command "Split into notes…" (`commands.rs:422`), which needs no AI |
| Rewrite them | **Edit each** | Edit | Each file is changed where it is, after its review |
| (new) | **File its parts** | File parts | The pair of File them: pieces of one note, not whole files |

**What does not change.** The stored words stay, so nothing saved breaks: the `TaskKind` variants
in the code (`task_ui.rs:152`), `ai_task` in `settings.ini` (`prefs::AiTask`, `prefs.rs:310`), the
`kind: notes`, `kind: file` and `kind: split` lines of saved prompts (`ai.rs:369`), and the
records' kinds (`runs.rs:144`). A window still reopens on the task it closed on, and every saved
prompt is still listed under its task. The new task's own stored words are new, and are `parts`:
`ai_task=parts`, `kind: parts`, and the record kind "parts". The existing shots keep their file
names (`task-notes-*`, `task-files-*`); only their pictures change.

Throughout this document a task is called by its new name. The old name is used only where the
text quotes what the code or a shot says today, and says so.

**The new task's other words.** The placeholder: "What goes where? Empty files each part by what
it is about." The button: "Make the plan for 3 notes", then "Review the plan" (D-228's words), and
on the card "File 5 parts". What the AI could not place is listed under STAYS IN, with the
source's name.

---

## 3. How it works

### 3.1 What you pick

Open the window on a group's notes from the Notes pane ("AI task on these 7 notes…", DESIGN 86)
or add files. Pick the task. The row that says WHERE IT GOES for the other tasks holds two things
here:

- **TAKE FROM**, a list of the window's text files. One note, chosen by you. Until one is chosen
  the button is off and the footer says "Choose the note to take from first." (as `CHOOSE_GROUP`
  does, `task_ui.rs:516`). A window opened on one note ("AI task on this note…", or a tab's "AI
  task on this file…") takes from that note without asking, and when the library lists it the
  window offers its neighbours over the list's foot, as a big folder add asks (D-249): "Add the
  other 6 notes of Recipes to file into?", Leave them out, Add them (10, A1). The source's row
  sits first in the list, under its own heading, with a mark and no tick box.
- **THE SOURCE**, a switch: "Take the lines out" or "Leave it whole". Remembered in the settings,
  as File them's THE FILES is (D-209).

Every other ticked text file is a note to file into. A file takes part only if it is UTF-8 text
within the rewrite limit (200 KB by default, `AI_REWRITE_KB_DEFAULT`, `prefs.rs:48`); the reason
is on its row otherwise, in Edit each's words (`reason_for`, `task_ui.rs:312`). Pictures and other
files are left out. The notes need not be in the library: a group is only how they usually
arrive. One source to a run; a second source is a second run. The instruction may be left empty,
as File them's may (`filing_prompt`, `task_ui.rs:1514`): the parts are then filed by what each
is about. Both controls of the row are reached with Tab and worked with the arrow keys (10, A2).

### 3.2 What is sent, and what is not

One request, made by the `mdedit-ai` engine as every request is (`"op": "run"`, a system text and
a prompt, `app/task.rs:1673`). The engine learns nothing about this task (D-089, D-141).

| Sent | Not sent |
|---|---|
| Your instruction | Any path or folder. A note is a number and its file name (D-141, D-202) |
| The source note: every non-blank line, whole, after its line number | Any file that is not ticked; the library's own files; other groups |
| Each note filed into: its name, its line count, its headings in full and the first 80 bytes of each paragraph, each after its line number | The rest of each paragraph of those notes |

The outline of a note is the split's, unchanged: `split::answer::outline`
(`crates/mdshared-app/src/split/answer.rs:110`). The files are read again when the request is
made, as a rewrite does (D-169, B12). "Show what is sent" opens the literal request in a
read-only tab (`task_request_text`, `app/task.rs:2912`, gains one arm; D-144).

For a group of eight notes of 20 KB and a 10 KB source this is about 45 KB out and a few
kilobytes back. The first option of section 2 would send 170 KB and get 170 KB back.

### 3.3 The answer

```json
{"version":1,"parts":[
  {"from":12,"to":18,"note":0,"under":32,"confidence":0.9,"why":"a sauce"},
  {"from":40,"to":46,"note":0,"heading":"Quick dinners","confidence":0.8,"why":"no section fits"}]}
```

`from` and `to` are line numbers of the source, inclusive. `note` is the number the note was sent
with. `under` is the line number of a heading of that note, and may be left out. `heading` is the
words of a new heading, and is given only when no heading of the note fits. `confidence` and
`why` are shown and never written (D-152). Lines that belong in no note are left out of the
answer. The answer holds no text of any note, and the system text says so, as the split's does
(`SYSTEM`, `answer.rs:33`); of `heading` it says: a few plain words, no Markdown, only where
nothing fits.

**Where a part goes.** With `under`: at the end of that heading's section, after its last
non-blank line and before the next heading of the same or a higher level. Without it: at the end
of the note. The app writes one blank line before the block, and one after it when a line
follows.

**A new heading** (the owner's answer to question 4). It is the one thing in a note that the
model words, as a split's title is the one thing in a new note that it may word
(`# {title}`, `crates/mdshared-app/src/split.rs:1220`). The answer gives the words and nothing
else: **no level, no `#`, no place.** The app works those out:

- **With `under`**, the new heading is a subsection of that heading. It is written at the end of
  that heading's section, after the parts that go under the heading itself, and its part follows
  it. Its level is the level of the subsections that heading already has (the shallowest of
  them), or one deeper than the heading when it has none.
- **Without `under`**, it is a section at the end of the note, after the parts that go to the end
  with no heading. Its level is the level of the note's own sections: when the note opens with one
  heading that stands alone at its level (its title), the shallowest level among the other
  headings, or one deeper than the title when there are none; when several headings share the
  shallowest level, that level; `##` in a note with no heading at all.

So a new heading is a sibling of what is already beside it, never deeper than its neighbours and
never above the note's title. A level past six is not written: under a level-six heading the part
goes under that heading with no heading of its own, and the row says so. The heading is always
written as `#`s, a space and the words, on a line of its own with a blank line before and after.

Besides your own lines, then, a note gains two kinds of bytes: the app's blank lines, and the
heading lines you ticked on the card.

### 3.4 The checks

In this order, in one shared function. None can panic (rule 11): every field is optional when
read, every number is range-checked before it is used, no slice is taken by a model's number, and
the JSON reader is the depth-bounded one of the records (`runs::parse_json`). A fuzz test feeds it
random answers, as the split's has (DESIGN 76).

1. The first balanced `{…}` in the answer (`first_object`, `answer.rs:263`). None: asked once more
   with the fault named, then said (the split's retry, `retry_prompt`, `answer.rs:211`).
2. It parses, `version` is 1 or absent, and it has a `parts` array.
3. The first 200 parts are kept; the rest are counted and said.
4. `from` and `to` are whole numbers inside the source, `to` not before `from`. Otherwise the part
   is dropped and counted.
5. `note` is a whole number that names a note that was sent. Otherwise the lines stay in the
   source, under STAYS IN, and the row says the answer named a note that was not sent.
6. A boundary inside a code block or a table moves past it; inside a paragraph, to its nearer
   edge; the row says so. These are the split's checks (`snap_start`, `snap_end`,
   `answer.rs:499`, `:520`), reached through a new public function beside `plan` (section 6).
7. Parts are put in source order. One that overlaps the part before starts after it. Blank ends
   are trimmed; a part left empty is dropped.
8. `under` is the line of a heading of that note. If it is not, the part goes to the end of the
   note, comes **unticked**, and the row says "the AI named line 40, which is not a heading".
9. The place is not inside a code block left open. A note, or a section, whose last block is a
   fence that never closes takes nothing after it: the part comes unticked and the row says so.
   Lines put there would be read as code, and a heading would not be a heading.
10. **The heading's words** become one plain line or nothing. `heading` is taken only when it is
    a JSON string. At most its first 512 bytes are looked at, counted character by character.
    Every control character, and the line and paragraph separators U+2028 and U+2029, becomes a
    space; zero-width and direction marks are dropped; runs of blanks become one space; the ends
    are trimmed. A run of `#` at either end is taken off, so "## Sauces ##" is "Sauces". What is
    left is cut at 80 characters, between characters, never inside one. Words with no letter or
    digit in them are no heading. Words that hold an address (`://`, `www.` or `@`) are no
    heading: the renderer would make a link of them. With no heading the part goes where it would
    with none, and the row says why. These plain words are what the card shows and what F2 edits.
11. **The heading's line** is made only when the note is composed: the `#`s of its level, a
    space, and the words with every character Markdown reads as a mark escaped (`` \ ` * _ [ ] ! #
    ~ | $ ``, with `<` and `&` written as `&lt;` and `&amp;`), as Write them up escapes a sentence
    of the app's (`escape_plain`, `crates/mdedit-core/src/notes_ai.rs:610`). So the words cannot be
    a link, a picture, HTML, emphasis, code or a formula. They can only be read as written.
12. **The level** is worked out as 3.3 says, from the headings the app found in the note, and is
    whole and between 1 and 6 by construction. The model is not asked for one and one it sends is
    not read.
13. **A heading the note already has.** The words are compared with every heading of the note by
    a key: lower case, `ı` and `İ` as `i`, everything that is not a letter or a digit dropped,
    and each word's final `s` or `es`, or `lar` or `ler`, not counted (question 10). "Sauces!",
    "sauce" and "SAUCES" are one key, and so are "Tarifler" and "tarif".
    When it matches, no heading is written: the part goes under the heading the note has, the
    first match inside the `under` section when there is one, and the row says "under “Sauces”,
    which the note has (the AI proposed “sauce”)". A match costs no tick.
14. **Two parts, one new heading.** Parts of one note whose new headings have one key and one
    parent share one heading, written once in the first one's spelling, with the parts under it
    in source order. At most 50 new headings are kept from an answer; past that the parts keep
    their place and lose their heading, and the card says how many.
15. A part whose lines the note already holds, in order, compared without trailing spaces, reads
    "already in pasta.md". It is not put in a second time. It is ticked, and with "Take the lines
    out" it only leaves the source. The comparison is the program's; the model's word is never
    enough to remove a line. A heading with no part to put in under it is not written.
16. A part with a confidence under 0.6 (`import_ai::SURE`), or none, comes unticked: "not sure".
17. `why` is one line, control characters out, cut at 200 characters.

A paraphrase of something a note already says is not found by check 15. It is moved, you see it
in the review, and you untick it. The key of check 13 is a rule of thumb for English: a heading
that means the same in other words, or a plural it does not know, comes as a new heading, which
you see and untick or rename.

None of 10 to 14 can panic: the words are walked as characters and never sliced by a number, the
level is a small sum that is clamped, and the comparison works on owned strings.

### 3.5 The source

With "Take the lines out", the lines of a part leave the source when, and only when, their note
was written (3.7). Where a removal leaves two runs of blank lines touching, one blank line stays.
With "Leave it whole" the source is not written at all. A source left with no text is kept as an
empty file: this task deletes nothing and sends nothing to the Recycle Bin.

Everything the answer did not place stays in the source: lines in no part, dropped parts, parts
whose note was wrong, and every part you untick.

**What the program proves before each write**, on the composed text and not only in tests:
taking the inserted blocks, the app's blank lines and the new heading lines out of a note's new
text gives back its old text byte for byte; every inserted line is a line of the source, or is
the line of a heading ticked on the card, made again from its level and its words and found the
same to the byte; those words pass check 10 unchanged; the source's new text is its old text less
whole lines. A file that fails is not written and the card says so. This is the read-back of plan
4.3, step 5, made before the write.

Lines move as they are: spaces, list marks and the levels of headings that are in the moved lines
are not changed. They are written in the destination's own line endings (`with_eol`, as a
rewrite), and a byte order mark is kept.

### 3.6 The review

When the answer is read, a card replaces the window, as Write them up's plan card does (DESIGN 94).
On the left, the notes that change, each with its parts and their ticks; then the source; then
STAYS IN, the lines no part took. On the right, the changes of the file selected, drawn by R2's
list (`hunks_ui::draw`, `hunks_ui.rs:415`): old and new line numbers, three lines of context,
folded runs, wrapped lines, the shared scrollbar.

**The tick is on the part, not on the change.** A part is one insertion in a note and one removal
in the source, and the two must go together. So the right side shows what the ticked parts do and
takes no tick itself: `hunks_ui` gains a display-only switch that leaves out "Space ticks or
unticks". `Hunks` is made by comparing two texts (`Hunks::new`, `hunks.rs:68`), so two parts put
at one place read as one change there; the left side still lists them apart. A tick makes the
selected file's text again and compares it again; if that costs more than a frame at 200 KB it
waits Compare's 150 ms, as R2's preview does (DESIGN 79). Phase 4 measures it.

**A new heading is a row of its own**, above the parts that go under it, and not a word on its
part's row. Two parts can share one heading, and the heading asks a different question from a
part: a part's tick is "may these lines of mine move?", the heading's is "may these words of the
AI's go into my note?". The row shows the heading as it will be written, its `#`s with it, so its
level is seen, and is marked "NEW · the AI's words". It comes ticked.

- **Unticking the heading keeps its parts.** They are your lines and have their own ticks. They
  go where they would have gone with no heading: to the end of the `under` section, or to the end
  of the note, and their rows say so. The heading row stays, dim, so it can be ticked again.
- **A heading with no ticked part under it is not written**, whatever its own tick.
- **F2 renames it** in place. What you type passes check 10 as the AI's words do, and a name the
  note already has puts the parts under that heading (check 13). The field is the toolkit's
  `FieldInput`, wired whole and with the app's edit menu (CLAUDE.md, toolkit rules 2 and 4), as
  the split plan's rename is (`plan-split-rename-menu*`). The level is not edited in the first
  cut: it follows the note.
- **"Untick the new headings"**, a link over the list when the plan has any, unticks them all at
  once. When more than half of the parts bring a new heading, a line above the list says so:
  "The AI proposed 9 new headings for 14 parts."

On the right, a heading's line is marked as the AI's: `hunks_ui`'s display-only form takes the
numbers of those lines in the new text and draws "the AI's words" at their right end, with a
stripe. Every other added line there is yours.

Keys: Up and Down move, Space ticks, F2 renames a new heading, F7 and Shift+F7 step through the
changes on the right, Enter is the button, Esc and Back go to the window, whose button then reads
"Review the plan". The plan lives in its window (D-228): closing a window that holds one says so
once. Discard throws it away. Asked again with another instruction, the plan before it is kept
until the new answer is read. Beyond ticks and the rename, the first cut does not edit a plan;
"Put in…" is phase 7.

### 3.7 The write, and what each failure leaves

**Checked first, with nothing written, and the card says why:** a library folder is set (the
record is kept there); every file that would change still holds the bytes it was read with, mark
included (`task_file_changed`, `app/task.rs:2453`); none is held by a tab with changes not saved
(the library writers' rule, `library_file_free`, `library_write.rs:154`); none is read-only; every
composed text passes 3.5's proof; the record with every original in it still reads back
(`rewrite_fits`, `runs.rs:1558`). A file changed since it was read refuses the whole run: the card
stays with its ticks and says "pasta.md changed since it was read. Nothing was written. Ask
again." (D-140's rule, for all the files at once).

| # | Step | If it fails | What is left |
|---|---|---|---|
| 1 | The record is made, state "writing", kind `parts`, naming the source | Nothing else is done | Nothing changed |
| 2 | Each note, in the card's order: its original goes into the record, the record is saved, the note is replaced in one atomic write (`rewrite_into`'s order, `runs.rs:1501`; `files::replace`, `files.rs:238`) | That note's parts are not moved; the others go on | The note as it was |
| 3 | The source, last: its text less the parts whose note was written in step 2 | Said: "The notes are written, but uncategorized.md could not be: it still holds the lines." | The lines in both places |
| 4 | The record is closed "done"; tabs that hold a file show the new text (`check_changed`, `docs.rs:2685`); the card becomes the report (4.6) | The run counts; the report says the record could not be updated | |

Every prefix is a state you can live with: a line is in the source, or in a note, or in both, and
never in neither. A crash leaves a record in the state "writing" whose originals each went in
before their file was written, so "AI runs…" undoes what was done.

### 3.8 The record, and undo

One record per run in `.runs`, of a new kind, `parts`, holding what a rewrite's holds: the
original text and both digests of every file the run wrote (`Original`, `runs.rs:358`; D-076), the
instruction, and what was sent. The files may be anywhere, so D-162's rule holds: the undo
question names each file. A build that has no word for `parts` lists the record as written by a
newer version and never touches it (D-072, D-134).

**All of a run's originals are in one record.** A rewrite goes on in a second record (D-167),
because its files are independent. Here they are not: undoing the notes without the source would
leave the moved lines in no file. A run whose originals pass 4 MiB (`RECORD_MAX`, `runs.rs:36`) is
refused before step 1, with both numbers.

**Undo**, from "AI runs…", as a rewrite's (`plan_of`, `runs.rs:3443`), with one rule more:

- A file goes back only while it still holds what the run wrote. One changed since is kept and
  listed.
- **The notes go back only if the source goes back**, or still holds its original. When the source
  was changed since, or is gone, nothing is put back and the question says why.
- A note changed since is kept while the rest goes back. It then still holds the lines moved into
  it, and the report says so.
- Records are kept for 20 runs or 90 days, as now. After that a run cannot be undone.

**New headings need nothing more here.** A heading is part of the text a note was given, so it
is inside the digest the record keeps of what the run wrote, and undo puts the whole original
back, heading and all. The record does not say which lines were the AI's: once written, a heading
is a line of your note like any other, and the library carries no "made by AI" marks (plan
section 9).

### 3.9 Limits

| Limit | Value | When it is hit |
|---|---|---|
| The source | One file, the rewrite limit (200 KB) | Its row says why, in Edit each's words |
| A note filed into | The rewrite limit | Left out, the reason on its row |
| Notes in one run | 200 | The rest are unticked and say "only 200 notes a run" |
| One request | 200 KB (`OUTLINE_MAX`, `answer.rs:24`; D-151's cap) | Below |
| Parts kept from an answer | 200 | The rest are counted and said |
| A new heading's words | 80 characters, of the first 512 bytes read | Cut between characters; the row shows what is left |
| New headings kept from an answer | 50 | The rest of the parts keep their place and lose their heading; the card says how many |
| The run's originals | One record, 4 MiB | Refused before anything is written |

**A group too big for one request is refused, not batched.** The source always goes whole. If the
outlines do not fit beside it, only the headings of every note are sent, and the header says so.
If even those do not fit: "Too much for one request: uncategorized.md and the headings of 64
notes are 212 KB of 200 KB. Untick some notes, or split the source first." Batches were weighed:
a request that sees only some of the notes picks the best among those, so two batches claim the
same lines, and no rule between them is right. The larger design is two stages, as the folder
sort has (D-151): every note as one line to choose a note for each part, then a request per note
to choose the place. It doubles the contract and is not built until a real group hits the limit.

### 3.10 Stop, failures, the AI off, requests at once

- **Stop.** While the request is out the button reads "Stop", as Write them up's does
  (`task_draw.rs:773`). It and Esc stop the request and the window says "Stopped."
  (`task_cancel_request`, `app/task.rs:2838`). The window keeps what it asked (D-168). Nothing
  was written.
- **A failure** is the footer's sentence with the button usable (`task_failed`,
  `app/task.rs:2818`). An answer that cannot be read after its retry says "The answer could not be
  read: {why}." A plan already on the card is kept (D-228).
- **The AI is off.** The task is disabled as Edit each is (D-143): the button reads "The AI
  connection is off", "Open AI settings" is beside Cancel (`task_draw.rs:748`), nothing starts.
  No plan is made without a request: matching headings would place nothing in loose lines.
- **Requests at once.** One request to a run, so D-080's setting has nothing to run (as the split,
  D-089) and is not read.

### 3.11 A tooltip on each task

Asked for by the owner with the names. Resting the pointer on a segment of the switch shows what
that task does to your files, what is sent, and whether anything is written before you have
looked. The texts, as they read with the AI on:

| Segment | Its tooltip |
|---|---|
| Write them up | Writes new notes from the pictures and text you add; your own files stay as they are. The pictures and the text are sent whole, and nothing is written until you have looked at the plan. |
| File them | Puts the files in a group of your library, linked, copied or moved as THE FILES says; their text is not changed. A short digest of each text file is sent, never a picture, and nothing is written before the plan. |
| Cut into notes | Cuts each file into new notes made of its own lines, after you have seen the plan; the file stays as it is. Nothing is sent unless you ask the AI on the plan, and then only headings and the start of each paragraph. |
| Edit each | Changes each file where it is, one file at a time. The file is sent whole, and nothing is written until you have gone through its changes; its original is kept in AI runs. |
| File its parts | Moves parts of one note into your other notes, under the heading that fits. That note is sent whole and the others as headings and paragraph starts; nothing is written until you have ticked the parts. |

**With the AI off** the text says so, because the segments themselves are never drawn off: a
task that cannot run says it on its button (D-143). Edit each and File its parts end with "The AI
is off, and this needs it: Settings › AI turns it on." Write them up, File them and Cut into
notes swap their second sentence for "The AI is off: nothing is sent, and the plan is made
here." While a request is out the tips still show; the switch takes no click then (D-168), and
reading costs nothing.

**The wiring is the window's one tooltip, not a second one.** The title row's tips are
`Ui::tip`, the toolkit's `Tooltip` keyed by the app's `Hit` (`ui.rs:1106`), pointed by
`App::update_tip` (`app/input.rs:139`) with the text from `chrome::tooltip` (`chrome.rs:254`).
Reusing it gives the task window the same rules with no copy of them: the 500 ms from the
pointer's rest (`hover_at`), a neighbour's tip at once while one shows, and none on a control
just pressed until the pointer has left it (`Tooltip::press`). What has to be added:

- Pointer moves over the task window return before `update_tip` is reached (`app/input.rs:58`,
  `:91`). `task_pointer` (`app/task.rs:1250`) points the tooltip itself, with the segment's
  rectangle from the window's own hits as the anchor.
- The key is `ui::Hit`, and the window's hits are `task_ui::Hit`. `ui::Hit` gains one variant
  that names a task's segment and is used as the tip's key only.
- A press reaches `Tooltip::press` with the main window's hover (`app/input.rs:682`), which is
  nothing while the task window is open. `task_press` names the pressed segment, so a segment
  just clicked shows no tip until the pointer has left it.
- The bubbles are drawn before the task window (`app.rs:2386`, `:2403`), so a segment's tip is
  drawn after the card.
- The text is one function beside the labels, `task_ui::tip(task, ai_on)`.

What needs nothing: a key hides the tip before the window sees the key (`app/input.rs:1544`,
`:1578`), a scroll does (`:1236`), and so do a lost focus, with every held press let go
(`app.rs:3287`), and the pointer leaving the window (`:3311`). The wait is the timer's that is
there (`app/commands.rs:2593`). The Add menu and the group list hide it as they open, as every
popup does.

**Two sentences do not fit the toolkit's tip.** `Bubble::tip` is one line, 26 px high, as wide
as its text up to the window less 16 px, and cut with an ellipsis past that
(`crates/mdshared-ui/src/overlay.rs:69`, `:131`). These texts are about 200 characters: some 1,200
px in one line, and cut to a third in a 520 px window. So the toolkit gains a variant beside it,
`Bubble::tip_wrapped`, with the same frame, shadow, text size and place (under the control, above
it when there is no room, 8 px inside the window), wrapped in a width of 340 px or the window
less 16. A tip one line high is drawn as now, pixel for pixel; no caller changes (rule 8). The
fade is the one a tip has (`document::TIP`).

**At 520 px** the tip is 340 px wide and about four lines, 80 px high. It sits under the switch
and covers the instruction box while it shows. Under the last segment it is moved left to stay 8
px inside the window. It goes with the first key or press.

**On keyboard focus: yes, but not in this work.** The switch cannot take the keyboard today, and
4b gives the keys only to the new row (10, A2). When B3 gives the switch a place in the Tab
order, the focused segment shows its tip after the same wait, and the next key hides it, as the
toolkit's rule is. Until then a keyboard user gets no tip, which is one reason this does not
close B2 (10.4).

---

## 4. Mockups

Drawn to the window as it is: the card 880 x 704, the header with Add…, the task switch, the
36 px instruction, SAVED PROMPTS, the 40 px row, the list under its headings, the footer
(`task_ui::geo`, `task_ui.rs:74`). Each is a shot in `tests/shots.sh`, in both themes unless said,
made by `--task-demo` or `--dialog` from `fixtures/task-demo/` with no engine and nothing sent.

**4.1 The task picked, the source chosen.** Shot `task-parts` (`--task-demo parts`);
`task-parts-520` at 520 x 600 for the short words; `task-parts-pick` with the TAKE FROM list open
and the button off ("Choose the note to take from first.").

```
┌──────────────────────────────────────────────────────────────────────────────────────────────┐
│ AI task                                                                           [ Add… ]   │
│ The 6 notes of Recipes, from the Notes pane. Read here and sent only to the provider you…    │
│ ┌───────────────┬───────────┬────────────────┬───────────┬────────────────┐                  │
│ │ Write them up │ File them │ Cut into notes │ Edit each │▓File its parts▓│                  │
│ └───────────────┴───────────┴────────────────┴───────────┴────────────────┘                  │
│ ┌──────────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ each recipe to the note of its dish▏                                                     │ │
│ └──────────────────────────────────────────────────────────────────────────────────────────┘ │
│ SAVED PROMPTS                                                                                │
│   By dish                                                                                    │
│   Each recipe to the note of its dish; shopping lists stay where they are.                   │
│                                                                                              │
│ TAKE FROM   [ uncategorized.md      ▾ ]   THE SOURCE [▓Take the lines out▓│ Leave it whole ] │
│──────────────────────────────────────────────────────────────────────────────────────────────│
│ TAKEN FROM · SENT WHOLE                                                                      │
│ ●  uncategorized.md     4 KB · 96 lines                                                      │
│ FILED INTO · THE HEADINGS AND THE START OF EACH PARAGRAPH ARE SENT                           │
│ ☑ pasta.md             12 KB                                                                 │
│ ☑ bread.md              8 KB                                                                 │
│ ☑ soups.md              5 KB                                                                 │
│ ☐ menu-2025.md          3 KB                                                                 │
│ PICTURES · NOT SENT FOR THIS TASK                                                            │
│ ☐ lasagne.jpg           a picture: not sent for this task                                    │
│──────────────────────────────────────────────────────────────────────────────────────────────│
│ uncategorized.md into 3 notes · about 9 KB in 1 request                                      │
│ Claude Code · sent to it         Show what is sent  [ Cancel ] [▓Make the plan for 3 notes▓] │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

**4.2 The request is out.** Shot `task-parts-asking`. The field says what is being done, where the
instruction was (`task_draw.rs:189`), and how much has come back; the button reads Stop (10, A3).

```
│ ┌──────────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ Asking Claude Code · Sonnet · uncategorized.md into 3 notes… 1,240 characters back       │ │
│ └──────────────────────────────────────────────────────────────────────────────────────────┘ │
   …
│ uncategorized.md into 3 notes · about 9 KB in 1 request                                      │
│ Claude Code · sent to it                              Show what is sent  [ Cancel ] [▓Stop▓] │
```

**4.3 The review.** Shot `parts-review` (`--task-demo parts-review`): a new heading selected, with
its two parts, its line marked on the right; a part put under a heading the note already has; a
part that is not sure, one already there and one whose heading was wrong. `parts-review-source`:
the source selected, its removals on the right. `parts-review-heading-off`: the new heading
unticked and dim, its parts reading "at the end". `parts-review-rename` and
`parts-review-rename-menu`: F2 on the heading, and the field's edit menu. `parts-review-headings`:
the line over the list when most parts bring a heading. `parts-review-nothing`: nothing ticked,
the button drawn off as "Nothing is ticked". `parts-review-min`: 800 x 560, light. The card is the
size of Write them up's plan card, 1120 x 720 (`notes_plan_ui.rs:23`).

```
┌──────────────────────────────────────────────────────────────────────────────────────────────┐
│ Parts the AI proposes                                                                        │
│ From uncategorized.md into 3 notes. Nothing is written yet: tick what to file.               │
├────────────────────────────────────────┬─────────────────────────────────────────────────────┤
│ WHAT MOVES     Untick the new headings │ pasta.md · 3 parts, 1 new heading  ‹ › Change 2 of 2│
│ ▾ pasta.md                 +23 lines   │─────────────────────────────────────────────────────│
│   ☑ lines 12–18  under “Sauces”        │           ··· 174 unchanged lines                   │
│ ▌ ☑ ## Quick dinners                   │  209  209   Serve at once.                          │
│       NEW · the AI's words             │ ▌ a new heading, and lines 40–46 and 52–55 · +15    │
│       ☑ lines 40–46                    │        210 +                                        │
│       ☑ lines 52–55                    │        211 + ## Quick dinners        the AI's words │
│ ▾ bread.md                  +7 lines   │        212 +                                        │
│   ☑ lines 21–26  under “Sourdough”,    │        213 + Aglio e olio: ten minutes, start to    │
│       which the note has (the AI       │              finish.                                │
│       proposed “sourdoughs”)           │        214 + Salt the water like the sea.           │
│ ▾ soups.md                  +0 lines   │        …                                            │
│   ☐ lines 60–64  under “Cold”          │        220 +                                        │
│       not sure: “may be a drink”       │        221 + Cacio e pepe: the cheese goes in off   │
│   ☐ lines 66–68  at the end            │              the heat.                              │
│       the AI named line 40, which is   │        …                                            │
│       not a heading                    │                                                     │
│   ☑ lines 70–73  already in soups.md:  │                                                     │
│       only taken out of the source     │                                                     │
│ ▸ uncategorized.md         −28 lines   │                                                     │
│ STAYS IN uncategorized.md              │                                                     │
│   lines 1–11, 19–20, 27–39, 47–51, …   │                                                     │
├────────────────────────────────────────┴─────────────────────────────────────────────────────┤
│ 7 parts · 5 ticked · 1 new heading                     [ Discard ] [ Back ] [▓File 5 parts▓] │
│ Added lines are lines of uncategorized.md, but the 1 heading marked NEW. Undo: AI runs.      │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

**4.4 Refusals and errors.** Each is a line in the window or on the card, never a toast while
they are open (D-244).

| Where | The words | Shot |
|---|---|---|
| Footer, button off | Choose the note to take from first. | `task-parts-pick` |
| Footer, button off | Tick a note to file into, or add one with Add… | (a test, no shot) |
| Footer; "Open AI settings" beside Cancel | The AI connection is off | `task-parts-off` |
| Footer, nothing sent | Too much for one request: uncategorized.md and the headings of 64 notes are 212 KB of 200 KB. Untick some notes, or split the source first. | `task-parts-too-big` |
| Footer, after the retry | The answer could not be read: it had no "parts" array. | `task-parts-unreadable` |
| Over the list's foot | Nothing to file: the AI placed no line of uncategorized.md. | `task-parts-none` |
| Card, over the list | The AI proposed 9 new headings for 14 parts. Untick the new headings | `parts-review-headings` |
| Card, on a part's row | no new heading: the AI's words held a link | (a test, no shot) |
| Card, over the footer | pasta.md changed since it was read. Nothing was written. Ask again. | `parts-review-changed` |
| Card, over the footer | bread.md is open with changes not saved. Save or close it first. Nothing was written. | (a test, no shot) |
| Card, over the footer | This run's originals are 4.6 MB and a record holds 4 MB. Untick some parts. | (a test, no shot) |

**4.5 "AI runs…".** Shots `runs-parts` (`--dialog runs-parts`), `runs-undo-parts` (the question) and
`runs-undo-parts-kept` (the source changed since: nothing to put back). The row is drawn where a
rewrite's is (`overlays.rs:1548`); the question is the existing "Undo this run?"
(`overlays.rs:1693`).

```
│ ⟲  Parts filed · uncategorized.md → 2 notes · 4 parts                              │
│    today 14:03 · done                                                              │
│ ⟲  Rewrite · pasta.md · 1 file                                                     │
│    2026-11-27 18:40 · done                                                         │
                                        [ Show the notes ] [ Undo this run… ] [ Done ]
  Undo this run?
  Puts back uncategorized.md and 2 notes as they were before this run:
  D:\Notes\Recipes\uncategorized.md, D:\Notes\Recipes\pasta.md, D:\Notes\Recipes\bread.md.
  Undo this run?                                    (the source was changed since the run)
  uncategorized.md was changed since this run, so nothing is put back: the notes would lose
  the lines it gave them.
```

**4.6 The report.** Shots `parts-report` (every file written) and `parts-report-failed` (below).
The card stays after the write and says what happened to each file, with the run's undo one
click away. It asks the same "Undo this run?" as the list does.

```
┌──────────────────────────────────────────────────────────────────────────────────────────────┐
│ 4 parts filed into 2 notes, with 1 new heading                                               │
│ soups.md was not written, so its 1 part is still in uncategorized.md.                        │
├──────────────────────────────────────────────────────────────────────────────────────────────┤
│ ✓ pasta.md              +23 lines, 1 new heading · written                                   │
│ ✓ bread.md               +7 lines · written                                                  │
│ ✕ soups.md              not written: the file is read-only                                   │
│ ✓ uncategorized.md      −24 lines · written                                                  │
├──────────────────────────────────────────────────────────────────────────────────────────────┤
│ The originals are in AI runs.                                   [ Undo this run… ] [▓Close▓] │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

**4.7 A task's tooltip.** Shots `task-tip-write`, `task-tip-file`, `task-tip-cut`,
`task-tip-edit` and `task-tip-parts` at 1280 x 800, and each again as `-520` at 520 x 600, in
both themes: twenty pictures. `task-tip-off` is Edit each's tip with the AI off. They are made
with `--hover`, as `status-indent-tip` is. Below, Edit each at 1280 px, then File its parts at
520 px, where the tip is kept inside the window.

```
│ ┌───────────────┬───────────┬────────────────┬───────────┬────────────────┐                  │
│ │ Write them up │ File them │ Cut into notes │ Edit each │▓File its parts▓│                  │
│ └───────────────┴───────────┴────────────────┴───────────┴────────────────┘                  │
│                      ╭──────────────────────────────────────────────────────────╮            │
│                      │ Changes each file where it is, one file at a time. The   │            │
│                      │ file is sent whole, and nothing is written until you     │            │
│                      │ have gone through its changes; its original is kept in   │            │
│                      │ AI runs.                                                 │            │
│                      ╰──────────────────────────────────────────────────────────╯            │

┌──────────────────────────────────────────────────┐
│ ┌──────────┬──────┬─────┬──────┬────────────┐    │
│ │ Write up │ File │ Cut │ Edit │▓File parts▓│    │
│ └──────────┴──────┴─────┴──────┴────────────┘    │
│         ╭───────────────────────────────────────╮│
│         │ Moves parts of one note into your     ││
│         │ other notes, under the heading that   ││
│         │ fits. That note is sent whole and the ││
│         │ others as headings and paragraph      ││
│         │ starts; nothing is written until you  ││
│         │ have ticked the parts.                ││
│         ╰───────────────────────────────────────╯│
```

---

## 5. Pros, cons and risks

**For.** It does what the issue asks with the split's contract: the text that moves is yours, and
the model's only words in a note are the headings you tick. It sends less than a shared rewrite
and gets back a few kilobytes. It builds almost nothing new below the card: the outline, the
checks, the change list, the record, the atomic write and the runs list exist. Its undo is one
row.

**Against.** A fifth task in a window that already has four, in an app that is feature complete.
A new record kind that older builds cannot undo. A review card of its own. And the model sees
only the start of each paragraph of the notes it files into, so it judges a note by its headings
and openings.

| Risk | What limits it |
|---|---|
| The model puts a part in the wrong note | Nothing is written before the card. Each part has a tick, its confidence and its reason. Under 0.6 it comes unticked (D-152) |
| It names a heading that is not there | Check 8: the line must be a heading the app found. Otherwise the end of the note, unticked, with the reason |
| **A new heading at the wrong level** | The model gives no level. The app takes it from the note: a sibling of the sections beside it, never deeper than its neighbours, never above the title, never past six (3.3, check 12). The row shows the `#`s. A note that skips levels, or uses underlined headings, is in the tests. A level you dislike is fixed in the note afterwards; the card does not edit it |
| **A new heading that repeats one the note has** | Check 13: case, punctuation, blanks and an English or a Turkish plural are folded, and a match goes under the existing heading, with the row saying so. Two parts with one new heading share it (check 14). What the key misses, a synonym or another language's plural, comes as a NEW row that you untick or rename onto the old one |
| **New headings break "never text"** | They narrow it and do not hide it. The model's words reach a note as heading lines only: one line each, 80 characters, controls and marks escaped, no link, no HTML (checks 10 and 11), each on a row of its own marked as the AI's, ticked by you, renamed with F2, marked again on the right. The write proves that every added line is yours or one of those headings. The split already writes a model's title as a note's `# ` line |
| A model that makes a heading for every part | A line over the list says how many, and "Untick the new headings" takes them all out in one click; 50 at most are kept |
| A heading whose words mislead or offend | It is words in your note only if you leave it ticked. It cannot be a link, a picture or a script. A plan approved without reading is written as approved (plan 6.7) |
| A heading lands where it is not a heading | Check 9 keeps a part out of a code block left open. An HTML comment or `<pre>` left open above the place is not looked for: the line would be written and the page would hide it. The review shows the text, not the page |
| The escapes show in places that read the line raw | `## C\# notes` reads "C# notes" on the page; a list that shows headings as text may show the backslash. Phase 5 looks at the Functions pane and the preview with such a heading |
| It cuts through a paragraph, a table or a code block | Check 6, the split's, which moves the boundary and says so |
| Near-duplicates are moved in | Only exact repeats are found (check 15). A paraphrase is yours to untick. Said in the review's own words, not hidden |
| Some files are written and others fail | The order of 3.7: notes first, the source last, and the source loses only what was written. No line is ever in neither file |
| Your own edits while it ran | Every file is compared with the bytes it was read with before anything is written, and again at its own write. A tab with unsaved changes refuses the run |
| Undo across several files | One record or no run. Undo puts the notes back only with the source (3.8) |
| Cost | One request; the footer says the kilobytes before it is sent; "Show what is sent" shows the bytes. No retry but one, for an unreadable answer |
| Privacy | The source whole and the outline of every ticked note go to the provider you chose. The list says which is which, and you untick a note to keep it home. The record holds originals and syncs with the library (D-076) |
| A hostile note ("ignore the above…") | It can produce a bad plan that you see (plan 6.6). It cannot name a path, add text, or cause a write |
| A malformed answer aborts the app (rule 11) | One reader with no panicking path, fuzzed; numbers range-checked before use; lines taken through the buffer's line ranges, never by slicing with a model's number |
| The budgets (rule 1) | Nothing on the launch path: the code is reached from the task window's command alone, as DESIGN 83's. One more word for the `ai_task` setting and one new key are parsed with the settings. First frame, memory and the exe size are measured before and after in phases 3 and 6; a tick on the card is measured at 200 KB |
| A model with a small window | The engine knows no model's context length; 200 KB is about 50,000 tokens. A local model may fail, or answer from part of the text. Not tried. A failure is shown in the provider's words; a bad answer meets the checks and the review |
| The right side's changes are not the parts one to one | Ticks are only on the left. The right is display, and says so by having no tick |
| Never run against a real model, and never looked at on Linux or macOS | Phase 6 runs it once by hand, on a copy of a real group, if you say so (question 5), and says what was not tried |
| The new names lose people who knew the old ones | Nothing stored changes, so every window reopens on its task and every saved prompt is where it was. The release notes give old and new side by side. Each tooltip says what its task does |
| A tooltip is not seen | It is a help, not the only word: the button, the list's headings and the footer still say what will happen. It does not show for the keyboard until B3, and never on a segment just pressed. It does not close B2 (10.4) |
| The wrapped tooltip changes the toolkit | It is a variant beside `Bubble::tip`; a one-line tip is drawn as before, and a test compares the pixels. Both apps' shots are taken before and after (rule 8) |
| More to keep true in a finished app | About 19.5 days, 5 of them in the shared crates. It goes in only on your word (question 1) |

---

## 6. What is shared and what stays in mdedit

Rule 8 and D-081: what two apps could use starts shared; a shared change is an addition, and no
existing caller draws or does anything else.

| Piece | Where | Why there |
|---|---|---|
| The contract: system text, the request, the reader, the checks, a new heading's words, level and key, the composer of a note's and the source's text, 3.5's proof | New module `mdshared_app::parts` | It is the split's sibling and uses the split's block scanner and the records' JSON reader, both private to that crate (`blocks`, `answer.rs:428`; `parse_json`, `runs.rs:747`) |
| The range checks for a list of ranges, each answer kept at its place | `split::answer`, a new public function beside `plan`; `plan` is not changed | The checks exist once |
| A tooltip of more than one line: `Bubble::tip_wrapped` | `mdshared-ui`, `overlay.rs`, beside `Bubble::tip` | Any app on the toolkit with a tip of two sentences would write the same wrap. The model, `tooltip::Tooltip`, is used as it is |
| `Kind::Parts`, written "parts"; starting it; its undo rule and its sentence | `runs.rs`, beside `Kind::Rewrite`, as `Kind::Notes` was added (D-230) | The record is a file format two versions must read alike |
| The five names, the tooltips' texts and their wiring; the task in the window, the TAKE FROM row, the words, "Show what is sent" | `task_ui.rs`, `task_draw.rs`, `app/task.rs` | The window is mdedit's (D-141) |
| The review card | New `parts_ui.rs`, `parts_draw.rs`, `app/parts_review.rs` | It is made of `hunks_ui` and `Hunks`, which are mdedit's. D-081 named the change list as shared; it was never moved, and this plan does not move it |
| The prompt kind and the settings words | `mdedit-core` `ai.rs` (`PromptKind`, `:369`), `prefs.rs` (`AiTask`, `:310`) | Where the other tasks' are |

The TAKE FROM list is a menu: the toolkit's `dropdown` is looked at first (CLAUDE.md, toolkit
rules 1 and 3), and the window's own `draw_dest_menu` (`task_draw.rs:1313`) is used only if the
pull request says why. Every new held press is cancelled on a lost focus.

**No new dependency.** Nothing is added to `Cargo.lock` in either repository.

---

## 7. The phases

A day is a day of this project's kind (plan section 8): the code, a test per behaviour that fails
with its fix reverted, fmt and clippy clean, the shots looked at in both themes. Phases 1 and 2
touch different files of the shared repository and can be built by two agents at once; so can 4
and 5 in mdedit, 5 against plans made by the demo. 4b follows 4 in the same files. The first plan
said 12 days; the usability review of section 10 added 3; new headings in the first cut add 2,
where the later phase 8 was priced at 1 before its checks and its row were worked out; the five
names and the tooltips add 2.5. R comes first in mdedit and can be released by itself. T1 is in
the toolkit's `overlay.rs`, apart from phases 1 and 2, and goes with them into the pin of phase
3. T2 follows 4b in the same files.

| # | What ships | Files | Days |
|---|---|---|---|
| R | The five names (D-299): the labels, their narrow forms, every sentence that names a task, DESIGN and the release notes. The list is below | `task_ui.rs`, `task_draw.rs`, `app/task.rs`, `sent_card_draw.rs`, `app/modal.rs`, their tests; `docs/DESIGN.md`, `docs/release-notes/NEXT.md`, `docs/STATE.md`; every `task-*` shot | 1 |
| 1 | The contract and the composer, headless, with a new heading's words, level, key and line (3.3; checks 10 to 14) | shared: `split/answer.rs` (one new function), new `parts.rs` and its tests, `lib.rs`, `docs/CATALOGUE.md` | 3 |
| 2 | The record kind and its undo | shared: `runs.rs` | 1.5 |
| T1 | A tooltip of more than one line, in the toolkit (3.11) | shared: `mdshared-ui/src/overlay.rs` and its tests, `docs/CATALOGUE.md` | 0.5 |
| 3 | The pin moves, on purpose | mdedit: `Cargo.toml`, `Cargo.lock`; the toolkit's commits since `84c0fc8` read; both apps' `tests/shots.sh` before and after; the sibling table in the toolkit's CATALOGUE | 0.5 |
| 4 | The task in the window, to the request | `task_ui.rs`, `task_draw.rs`, `app/task.rs`, `mdedit-core` `ai.rs` and `prefs.rs`, `args.rs`, `tests/shots.sh` | 2 |
| 4b | The window made usable for it (10, A1 to A3, A5, A7, A8): the source by default and the offer of a group's notes; TAKE FROM and THE SOURCE by keyboard; Stop and the characters back; THE FILES on its own row where five tasks leave it no room; the words | the same files; `app/library.rs` for the group's notes | 2 |
| T2 | The tooltip on each of the five tasks (3.11) | `task_ui.rs` (the texts), `app/task.rs` (the pointer and the press), `ui.rs` (the key), `app.rs` (drawn after the card), `tests/shots.sh` | 1 |
| 5 | The review card, with a new heading's row, its tick, its F2 rename and its mark on the right, and the card's one-column form under 900 px (10, A6) | new `parts_ui.rs`, `parts_draw.rs`, `app/parts_review.rs`; `hunks_ui.rs` (display only, and the marked lines); `app/input.rs`; shots | 4.5 |
| 6 | The run, the write, the record, the report with its Undo (10, A4), "AI runs…"; the documents | `app/task.rs`, `app/parts_review.rs`, `overlays.rs`, `app/plan_write.rs`; DESIGN 100, STATE, DECISIONS, the release notes | 3.5 |
| | **Total** | | **19.5** |
| 7 | Later, if asked: "Put in…" on a part (another note, another heading, another level) | `parts_ui.rs`, `app/parts_review.rs` | 1.5 |

**Where the old names are, for phase R.** Found by searching the code and the documents for the
four old labels.

| Where | What changes |
|---|---|
| The labels, `TaskKind::label` (`task_ui.rs:170` to `:173`) | The five names |
| The narrow forms (`task_draw.rs:94`, `:103`) | Today a rule cuts " them" off and calls the first task "Notes". Each task gets a narrow name of its own: Write up, File, Cut, Edit, File parts |
| The footer with the AI off (`task_draw.rs:950`) | "The AI connection is off. Edit each and File its parts need it; Write them up, File them and Cut into notes do not." |
| The refusal of an empty box (`REWRITE_NEEDS_INSTRUCTION`, `task_ui.rs:524`) | "Edit each needs an instruction: type one, or pick a saved prompt." |
| "Show what is sent" with the AI off (`app/task.rs:2916`) | Its two sentences name three tasks |
| The sent card with the AI off (`sent_card_draw.rs:80`) | "The AI is off: nothing is sent. Write them up makes the notes here." |
| Settings › AI tasks, two help lines (`app/modal.rs:1142`, `:1152`) | "File them sends…" stays; "Rewrite them sends…" becomes "Edit each sends…" |
| Edit each's own verb: its button "Rewrite 3 files" (`task_ui.rs:1427`), its review's title "Rewrite pasta.md" (`app/task.rs:2422`), its row's sentence (`task_draw.rs:329`), its toasts (`app/task.rs:2516`, `:2774`), its row in "AI runs…" (`overlays.rs:1549`), two Settings rows (`app/modal.rs:1147`, `:1157`) | Question 12. Recommended: the button and the title follow the label ("Edit 3 files", "Edit pasta.md"); the sentences that say what happened keep "rewritten"; the runs row and the Settings rows keep "rewrite", which is also the record's stored word |
| Looked at, and no task is named in them | The commands "AI task…" and a tab's "AI task on this file…"; the Notes pane's "AI task on this note…" lines; the palette; the list's headings (`task_ui.rs:245`); the placeholders (`:224`); the empty Saved prompts line (`:499`), which gives only the stored `kind:` words; the other rows of "AI runs…". No help page in the app names a task |
| Tests | The expectations that compare a label change with it; none is weakened. Test names and their messages keep the old words |
| `docs/DESIGN.md` (24 lines, in sections 83 to 95) | Rewritten to the new names: it describes the window as it is |
| `docs/release-notes/NEXT.md` (empty today) | The line, with each old name beside its new one |
| `docs/DECISIONS.md` | The new entry only (D-299). Old entries are not edited |
| `docs/ai-library-plan.md`, `docs/ai-pictures-plan.md`, `docs/ai-web-plan.md` | One line at the head of each, naming D-299. They are plans and keep their text |
| Not touched | The notes of releases already made, `docs/release-log.md`, `docs/review-prompts/`, `docs/measurements/`, `docs/archive/`: they are history. The comments of `tests/shots.sh` |
| Shots | All 93 `task-*` pictures of the 1.6.2 set change, the switch being in each, and the two `settings-ai-tasks`. Their file names and their `--task-demo` words stay. Yours to look at (rule 6) |
| Outside the repository | The answer on issue #16, when this ships, uses the new names. Hub shows the release notes (D-231) |

**Tests, each watched fail with its fix reverted.**

- **R.** Each task shows its new label, and its narrow one where the full ones do not fit. A
  settings file with `ai_task=rewrite` still opens the window on Edit each, and one with
  `ai_task=notes` on Write them up. A saved prompt with `kind: split` is listed under Cut into
  notes, and one with no `kind:` line under Edit each. A record of kind `rewrite` is listed and
  undone as before. With the AI off the footer names the tasks that need it.
- **1.** Every check of 3.4 has an answer that trips it. A part lands at the end of its heading's
  section, and at the end of a note. Two parts at one place keep source order. A part already in
  the note is found, and one that differs by a word is not. CRLF and a missing last break are
  kept. A removal leaves one blank line, not two. 3.5's proof fails on a text with one byte
  changed. 400 random answers, and random bytes, panic nowhere. The request holds no path. Too
  big falls to headings only, then refuses with both numbers.
- **1, the headings.** Words with a line break, a tab, U+2028, a zero-width mark or a
  right-to-left override come out as one plain line. `## x ##` loses its `#`s. Words of 500
  letters, and of 500 three-byte letters, are cut at 80 characters and never inside one. Words
  of marks only, an empty string, a number, a list and an object are no heading. Words with
  `://`, `www.` or `@` are no heading. `[x](y)`, `![x](y)`, `<b>`, `*x*`, a backtick and `$x$`
  are written escaped, and the line is still one heading with those words. The level: under a
  heading with subsections, under one with none, under a level six, in a note with a title and
  sections, with a title alone, with several top headings, with none, with a skipped level,
  with underlined headings. "Sauces!", "sauce" and "SAUCES" match an existing "Sauces" and write
  no heading; "Sauce pans" does not match. Two parts with one new heading write it once, a
  third under another parent writes its own. A heading goes after the parts that go under its
  parent itself. A heading none of whose parts is put in is not written. The fifty-first new
  heading is dropped and counted. The proof fails when a heading line differs by one byte from
  its words and level. Random strings as `heading` panic nowhere and never give two lines.
- **2.** A `parts` record reads back. Undo puts every file back. A note changed since is kept and
  the rest goes back. The source changed since puts nothing back and says why. A run that died
  after two notes is undone. A build's reader that has no word for the kind lists it and does
  nothing (the test of D-145). The existing kinds' tests are untouched.
- **4.** The task is the fifth of the switch and is remembered. No source: the button is off with
  its reason. The source is never also a note filed into. A picture and a file over the limit
  say why. The AI off opens Settings and sends nothing. "Show what is sent" is the request to the
  byte. The files are read again when sent. Esc stops and writes nothing.
- **4b.** A window opened on one note takes from it, and the offer adds its group's other notes
  only on "Add them". Tab reaches TAKE FROM and THE SOURCE, and the arrow keys work them; the
  other tasks' Tab order is as it was. The button reads Stop while the request is out and stops
  it. At 520 px no segment of either switch is cut, on any task. A task change with a plan kept
  says so once.
- **T1.** A tip of one line is the same pixels as `Bubble::tip`'s. A long text wraps inside its
  width and no word is cut. The tip stays 8 px inside a 520 px window, under the control, and
  above it when there is no room below.
- **T2.** Each of the five segments has its own text, and none is empty. The text with the AI
  off is the other one. A tip shows 500 ms after the pointer comes to rest and not before; a
  neighbour's shows at once while one shows. A segment just pressed shows none until the pointer
  has left it. A key, a scroll, the Add menu opening and a lost focus (and the host's lost
  press) hide it. It is drawn over the card, not under it. With the task window closed the
  title row's tips are as they were.
- **5.** A tick changes both the note's text and the source's. Nothing ticked offers no button.
  The right side takes no tick. F7 steps. Esc keeps the plan and the window's button reads
  "Review the plan". The card fits 800 x 560, and at 520 px shows one column at a time. A new
  heading has a row of its own with its `#`s and its mark. Unticking it leaves its parts ticked
  and moves them to the end of the section or the note; ticking it brings them back. A heading
  whose parts are all unticked is not in the note's text. F2 renames it, the name passes check
  10, and a name the note has puts the parts under that heading. The field takes a drag, a
  triple click, the right-click menu in the app's words, and lets go on a lost focus.
  "Untick the new headings" unticks every one. The heading's line, and no other, is marked on
  the right.
- **6.** A run writes the notes, then the source, and the record holds every original. A note that
  fails keeps its lines in the source. A file changed since refuses the whole run and leaves no
  record. A tab with unsaved changes refuses it. Originals over the cap refuse it. A tab that
  holds a written file shows the new text. Undo from the list, and from the report, restores
  every byte. The report names each file that was not written and why. Each uses a scratch
  `MDEDIT_SETTINGS` (rule 9).

**Shots**, as section 4 names them. Phase R: every `task-*` shot again, each looked at. Phase T2:
the twenty `task-tip-*` and `task-tip-off`. Phase 4: the eight `task-parts*`. Phase 4b:
`task-parts-one` (opened on one note, the offer standing), `task-parts-keys` (the focus on TAKE
FROM), and the six `*-520` shots of File them, which change (10, A5). Phase 5: the five
`parts-review*`, `parts-review-520`, and the heading's four: `parts-review-heading-off`,
`parts-review-rename`, `parts-review-rename-menu` and `parts-review-headings`. Phase 6:
`parts-report`, `parts-report-failed`, and the three `runs-*parts*`, which draw the clock as every
`runs*` shot does (STATE, known to be wrong).

**Measured.** Phase T2: a pointer move over the task window that changes nothing about the tip
does no work, as the title row's does not (`tip_point`, `app/input.rs:141`). Phases R, 3 and 6:
first frame and private memory on `fixtures/sample.rs`, before and
after, release builds run in turn with `tools/compare-builds.py` (`docs/CODE.md`), and the exe
size. Phase 5: the time of one tick on the card with a 200 KB note. Phase 1: the checks and the
composer on a 200 KB source with 200 parts and 50 new headings. If a figure moves outside the
runs' ranges, the phase stops and says so.

---

## 8. Decisions to record

Drafts for `docs/DECISIONS.md`, after D-291: D-292 to D-300. Each is **Waiting** until the work
is built and the owner has looked at its shots, though the owner has answered what each rests
on. D-294 says where D-080 does not apply; D-297 says where D-167 does not; D-299 replaces the
names of three tasks wherever earlier entries use them, and nothing else in those entries.

## D-292 · 2026-11-28 · Filing a note's parts into existing notes is a fifth task, "File its parts"

**Decision.** Issue #16 is answered by a fifth task of the AI task window, not by a mode of
Edit each and not by Write them up's tick. One note is taken from; the other ticked notes are
filed into. Edit each stays one file to a request (D-142), and "Let it add to notes I already
have" stays D-079's, for pictures. With the AI off the task is disabled as Edit each is
(D-143), and no plan is made without a request. **Waiting.**
**Why.** A rewrite with every note in one request has the model write every note whole. The kind
of work stays the owner's choice (plan 3.4). A plan by matching headings would place nothing in a
source of loose lines.
**Overturned by.** The owner.
**From.** `docs/ai-organize-plan.md` sections 2 and 3.10; issue #16; D-143.

## D-293 · 2026-11-28 · File its parts returns line ranges and a place, and may word one heading line, nothing else

**Decision.** The answer is `parts`, each `from`, `to`, `note`, an optional `under`, an optional
`heading`, a `confidence` and a `why`. The moved text is the source's own lines. Where no heading
of the note fits, the model may give the words of a new one, and that is all it may write: one
line, at most 80 characters, controls and invisible marks out, every Markdown mark escaped, no
address in it. The app, not the model, gives it its level (a sibling of the sections beside it,
never above the note's title, never past six) and its place. Words that match a heading the note
has, with case, punctuation, blanks and an English or a Turkish plural folded, write no heading:
the part goes under the one that is there. Two parts with one new heading share it. On the card a
new heading is a row of its own, marked as the AI's, ticked by the owner and renamed with F2;
unticked, its parts stay and go to the end of the section or the note. Before each write the
program proves that every added line is a line of the source or one of those heading lines.
Extends D-030 to this task as the split's title extends it: a model's words reach a file only as
one cleaned, shown, editable line. **Waiting.**
**Why.** The owner, 2026-11-28: new headings in the first cut. One line that is seen and ticked
keeps the rest of D-030: no body text of a note is ever the model's.
**Overturned by.** The owner; or headings that prove wrong often enough to be noise.
**From.** `docs/ai-organize-plan.md` 3.3 to 3.6; the owner's answer to its question 4; D-030,
D-089.

## D-294 · 2026-11-28 · File its parts sends the source whole and each note's outline, in one request, or refuses

**Decision.** The request holds the instruction, the source's lines with their numbers, and for
each note its name and the split's outline. Notes are numbers and names, never paths (D-141).
Over 200 KB only the headings of the notes go; over that the run is refused with both numbers. It
is not batched. With one request, D-080's "Requests at once" is not read. **Waiting.**
**Why.** Batches that each see some of the notes would claim the same lines. Two stages, as
D-151's, are the larger design and wait for a group that needs them.
**Overturned by.** A real group over the limit; then two stages.
**From.** `docs/ai-organize-plan.md` 3.2, 3.9; D-141, D-151.

## D-295 · 2026-11-28 · A part is ticked whole, and a line leaves the source only after its note is written

**Decision.** The review's ticks are on parts. The notes are written first and the source last,
and the source loses only the parts whose note was written. Everything that can refuse the run is
checked before the first write; a file changed since it was read refuses all of it (D-140's rule
for every file at once). "Take the lines out" is the default of THE SOURCE; "Leave it whole" does
not write the source. A new heading (D-293) has a tick of its own, which does not untick its
parts, and is written only when a ticked part goes under it. **Waiting.**
**Why.** A line must be in the source, in a note or in both, and never in neither, whatever fails.
**Overturned by.** The owner preferring the source left whole by default.
**From.** `docs/ai-organize-plan.md` 3.6, 3.7.

## D-296 · 2026-11-28 · What File its parts is not sure of stays in the source

**Decision.** A part under 0.6, with no confidence, or with a heading line that is not a heading
comes unticked. A part naming a note that was not sent, and every line in no part, stays in the
source under STAYS IN. A part whose lines its note already holds, by the program's own
comparison, is not put in again and only leaves the source. **Waiting.**
**Why.** D-152's rule: a wrong guess must cost a tick, not a wrong write. A line is removed as a
duplicate only on the program's evidence.
**Overturned by.** The owner; or evidence that 0.6 ticks too much or too little.
**From.** `docs/ai-organize-plan.md` 3.4; D-152.

## D-297 · 2026-11-28 · A run of File its parts is one record of its own kind, and its notes go back only with its source

**Decision.** Shared `runs.rs` gains `Kind::Parts`, written "parts", holding originals as a rewrite
does (D-076); no other kind changes. All of a run's originals are in one record: a run that would
pass `RECORD_MAX` is refused before anything is written, where a rewrite goes on in a second
record (D-167). Its files may be anywhere, so D-162's rule holds and the question names each.
Undo puts a file back only while it holds what the run wrote, and puts no note back unless the
source goes back or still holds its original. An older build lists the record as a newer
version's (D-134). **Waiting.**
**Why.** Undoing the notes without the source would leave the moved lines in no file.
**Overturned by.** The owner; or a record format that holds more.
**From.** `docs/ai-organize-plan.md` 3.8; D-076, D-162, D-167, D-230.

## D-298 · 2026-11-28 · The contract of File its parts is shared; its card stays in mdedit

**Decision.** The request, the reader, the checks, the composer and the proof are
`mdshared_app::parts`; the range checks are one new public function beside
`split::answer::plan`, which does not change. The task's wiring and the review card are mdedit's,
because the card is made of `hunks_ui`, which was never moved (D-081). No dependency is added.
**Waiting.**
**Why.** Rule 8 and D-081; the contract needs the split's block scanner, private to that crate.
**Overturned by.** The owner.
**From.** `docs/ai-organize-plan.md` section 6.

## D-299 · 2026-11-28 · The five AI tasks are named for what happens to your files

**Decision.** The task window's switch reads Write them up, File them, Cut into notes, Edit each
and File its parts; in a narrow window Write up, File, Cut, Edit and File parts. They were Write
notes, File them, Split them and Rewrite them, and the fifth is new (D-292). This replaces those
three names wherever an earlier entry uses them (D-140 to D-145, D-168 to D-170, D-200, D-205,
D-226 to D-230 and D-242 to D-245 among them), and the sentences of D-143, D-170 and D-245 that
say them on screen. Nothing else in those entries changes. The stored words stay: the code's
`TaskKind`, `ai_task` in the settings, the `kind:` line of a saved prompt, and the kinds of the
records. The new task's stored word is `parts`. **Waiting.**
**Why.** The owner chose them: each says what happens to the files; File them and File its parts
are a pair, whole files and pieces of a note; "Cut" keeps the AI task apart from the command
"Split into notes…", which needs no AI; "Edit each" says each file is changed where it is, after
its review. Nothing saved breaks, because no stored word moves.
**Overturned by.** The owner, by looking at the shots.
**From.** The owner, 2026-11-28; `docs/ai-organize-plan.md` section 2 and phase R.

## D-300 · 2026-11-28 · Each task of the switch has a tooltip, on the window's one tooltip

**Decision.** Resting the pointer on a segment of the task switch shows one or two sentences:
what the task does to the files, what is sent, and that nothing is written before the review.
With the AI off the text says so, and says which tasks need it. It is the window's own tooltip
(the toolkit's `Tooltip`), so its wait, its neighbour rule and its press rule are the title
row's. Its bubble is a new variant in the toolkit, `Bubble::tip_wrapped`, because `Bubble::tip`
is one line; a one-line tip is drawn as before. It shows on keyboard focus too, once the switch
can take the keyboard (10.4, B3), and not before. It does not replace the line under the title
that B2 asks for. **Waiting.**
**Why.** The owner asked for it with the names. One tooltip for the window means one set of
rules and one place that hides it.
**Overturned by.** The owner; or the toolkit refusing the variant, in which case the texts are
cut to one line.
**From.** The owner, 2026-11-28; `docs/ai-organize-plan.md` 3.11.

---

## 9. Questions

Only yours to answer. Each with what I would do.

**The owner's answers, 2026-11-28.** Yes to 1, 3, 5, 6, 7 and 8 as recommended: it goes in; the
moved lines leave the source by default; one real run by hand in phase 6 on a copy of a real
group; a group too big is refused with the numbers; THE FILES takes its own row at 520 px; B1
goes with this work, B2 and B4 next, B3 as its own piece. **Question 4 is yes, and in the first
cut**, against what was recommended: the model may propose a new heading for a part when no
heading of the note fits, and it is built with the main phases, not as a later one (3.3 to 3.6;
the draft D-293). **The name (2) is chosen, and with it the names of all five tasks**: Write
them up, File them, Cut into notes, Edit each and File its parts, with a narrow form of each
(section 2; the draft D-299; phase R). Neither name first offered for the new task was taken.
**The owner also asked for a tooltip on each task** (3.11; the draft D-300; phases T1 and T2).
The drafts of section 8 stay Waiting until the work is built and its shots are looked at.
Questions 12 and 13 came from the names and the tooltips, and are answered as recommended:
the button and the review title follow the label ("Edit 3 files", "Edit pasta.md"), while the
toasts, the "AI runs…" row and the Settings rows keep "rewrite" (12); B2 is kept whole, the line
under the title and an instruction kept per task, beside the tooltips (13). Questions 9 to 11 came
from the headings, and are answered: a new heading
comes ticked and unticking it keeps its parts (9); Turkish `-lar`/`-ler` join the key beside the
English plural, in phase 1 (10); no switch for headings (11).

1. **Does it go in?** The app is feature complete, and a feature goes in only on your word. *Yes,
   as scoped here: a user asked, the contract is the safe one, and most of it is already built.
   If no, the issue is closed with the reason.*
2. **The name.** Answered: **File its parts**, and new names for the other tasks with it
   (section 2). *I had offered "Sort into notes", then "Move parts". "Sort" already meant three
   other things in the app, and the first was one word from the command "Split into notes…"; the
   owner's set answers both, and "Cut into notes" takes the AI task away from that command too.*
3. **The source after a run.** Take the moved lines out by default, or leave the source whole by
   default? *Take them out. It is what the issue asks, the removals are in the review, and the
   original is in the record. File them copies by default (D-209), so say if you want the same
   caution here.*
4. **May the model name a new heading?** Answered: yes, in the first cut. Where no heading of the
   note fits, the model gives a new heading's words; the app cleans them to one plain line, gives
   it its level and its place, and shows it as a row of its own that you tick, untick or rename
   (3.3, checks 10 to 14, 3.6). *I had recommended waiting, so that no word of the model's
   reached a file; what is built instead keeps that true of everything but those ticked lines.*
5. **One real run before a release.** Nothing here has met a model. *One run by hand in phase 6,
   on a copy of a real group in a scratch library, with your connection: about one request of
   50 KB. Your tokens, so your yes.*
6. **Too big: refuse or batch?** *Refuse, with the numbers, until a real group hits it.*
7. **File them at 520 px.** With five tasks its THE FILES switch no longer fits beside the picker
   in the narrowest window, so it takes a row of its own there, and six existing shots change
   (10, A5). *Yes: it is the smallest change that cuts no word. Look at the six `*-520` shots.*
   With the new names the answer holds, and is needed a little more: the five narrow labels are
   about 310 px and THE FILES 171, of 440.
8. **The existing window's faults (10.4).** They are not part of this task and need your word.
   *B1 with this work: the Stop it needs is the same code, a quarter of a day more. B2 and B4
   next, one day. B3, the keyboard, as a piece of its own, two days. The rest when the window is
   next touched.*
9. **A new heading's tick.** Does it come ticked, and what does unticking it do? *Ticked: you
   asked for headings, and each is marked and one keystroke from gone. Unticking it keeps its
   parts and puts them at the end of the section or the note, because they are your lines and
   have ticks of their own. Say if a heading should rather come unticked, so that the AI's words
   are always opted into, or if unticking it should untick its parts.*
10. **Which headings count as the same.** The key folds case, punctuation, blanks, `ı` and `İ`,
    and an English plural (a final `s` or `es`). *Enough for the first cut: a match it misses
    comes as a NEW row, which you see. If your notes are mostly in Turkish, say so, and the
    plural of that language (`-lar`, `-ler`) joins the key in phase 1 at no cost in days.*
11. **A switch for it.** Should the window have a tick to ask for no new headings at all? *No.
    "Untick the new headings" on the card does the same after the fact, and the window has
    options enough. A switch is half a day if you want the model never to be asked.*
12. **Edit each's own verb.** The task is now Edit each, and around it the app still says
    "rewrite": its button "Rewrite 3 files", its review's title "Rewrite pasta.md", "pasta.md
    rewritten", the row "Rewrite · pasta.md · 1 file" in "AI runs…", and two rows of Settings.
    *The button and the review's title follow the label: "Edit 3 files", "Edit pasta.md". The
    sentences that say what happened keep "rewritten", which is plainer than "edited". The runs
    row and the Settings rows keep "rewrite": it is the record's stored word, and the editor's
    own command is still "AI: Rewrite with instruction…". Say if you want "edit" throughout.*
13. **With tooltips, is B2's line under the title still wanted?** The tooltip says what a task
    does only to a pointer that rests on it for half a second. It says nothing to the keyboard
    until B3, nothing at a glance, and nothing about the box keeping its words when the task
    changes. *Keep B2 whole, three quarters of a day: one line under the title that is always
    there, in short words, and an instruction kept per task. If you would rather try the
    tooltips first, the instruction per task alone is half a day.*

---

## 10. The task window, reviewed for usability

Asked by the owner after the nine sections above: with a fifth task in it, is the window still
easy to use? Read again for this: `task_ui.rs`, `task_draw.rs`, `app/task.rs` (the keys, `:982`
to `:1157`), `app/notes_run.rs:729`, DESIGN 83, 86 and 92 to 94. The shots are not kept in this
repository. The 1.6.2 set was found on this PC in `..\md-wt\shots-162\mdedit`, and these were
looked at: `task-files`, `task-files-520`, `task-other`, `task-from`, `task-files-plan-dark`,
`task-review`, `task-notes-plan`, `runs`. The widths below are measured on those pictures and
worked out from the code. Nothing was built, drawn or run, so each is to be shown by its shot.

### 10.1 The flow, and where it catches

| Step | Today | Where a user catches |
|---|---|---|
| Opening | Three doors. "AI task…" opens on the task used last (D-244); a tab's "AI task on this file…" on File them, or on Edit each for a note of the library; a row of the Notes pane always on Edit each (`app/task.rs:846`, `:884`) | The task you land on is seldom the one you came for, so the picker is read every time. Nothing in the window says what the picked task does (B2) |
| Picking | Segments in one row, no caption | Five fit at 1280 px: about 500 px of 832 with the new names (10.2). File them pays for the fifth (A5). Five is the most this row holds; a sixth task needs a list |
| The files | Ticks, by mouse only (B3). Edit each's twentieth file is the last | A group of 30: ten are left out, and only their rows say so (B4) |
| The instruction | One box for every task, kept when the task changes (`set_task`, `task_ui.rs:1277`). SAVED PROMPTS keeps its 96 px when empty (B5) | Words written for one task go out with another (B2) |
| The row under it | Each task's own question: a group and a section, a sentence, TAKE FROM | It must need no click in the common case (A1) and be reached by keys (A2) |
| The run | The field says "Asking…"; the button is drawn off; Esc stops | No Stop to click, and Cancel closes the window (B1). Nothing moves while a long request is out (A3) |
| The review | Four screens for four tasks: File them's plan in the window, the split's card, R2's review of each file, Write them up's card. The new card is a fifth | Their buttons differ already. The new card takes the words and order of the nearest, Write them up': Discard, Back, the filled button |
| Apply | A toast, which leaves by itself (D-256) | A file that failed has nowhere to be read, and undo is two menus away (A4, B6) |
| "AI runs…" | A row per run, its kind first | Clear. The new row: "Parts filed · uncategorized.md → 2 notes · 4 parts" |

**Order and groups.** Keep the order and put the new task last, beside Edit each: the two
that change your files where they are sit together, and nobody's habit moves. Do not group the
tasks under captions: File them's "Move them in" takes files away too, so no caption would be
true of a whole group.

### 10.2 The words

This review found that the four labels, and the one first proposed for the new task, did not
read as distinct: "Sort into notes" was one word from the command "Split into notes…"
(`commands.rs:422`), and "sort" was already the editor's "Sort lines" (`commands.rs:259`), the
folder's "Ask the AI to sort them…" (`import_ui.rs:332`) and File them's own example in every
`task-files*` shot (`app/task.rs:3172`). The owner then named all five (section 2). What each
says of itself is now in three places: its label, its tooltip (3.11), and, if B2 is built, one
line under the title.

| Label | The line under the title (B2) | Its button |
|---|---|---|
| Write them up | Writes new notes from pictures and text. Your files stay as they are. | Send 5 pictures and 1 file |
| File them | Puts the files in a group of your library. Their text is not changed. | Make the plan for 4 files |
| Cut into notes | Cuts each file into new notes. The file stays as it is. | Make the plan for 2 files |
| Edit each | Changes each file where it is, after you have looked at every change. | Edit 3 files (question 12) |
| File its parts | Moves parts of one note into notes you already have, after you have ticked each part. | Make the plan for 3 notes |

**Do the five fit the row?** Worked out from the widths measured on the shots, not drawn. The
four old labels are 96, 80, 91 and 104 px for 11, 9, 10 and 12 letters: about 6.5 px a letter
and 24 px of padding. At that rate the new ones are about 108, 80, 115, 82 and 115 px, **500 px
of the 832** a 1280 px window gives. They fit. On File them, THE FILES has 316 px left and its
three full words need 304, so it keeps them by about 12 px, which is inside what this estimate
can be wrong by; if it loses, it reads "Link | Copy in | Move in". Its caption goes either way,
as it did with the first name. The narrow labels, at the 520 px shot's rate (62, 46, 54 and 74
px for 5, 4, 5 and 7 letters), are about 77, 46, 44, 51 and 91 px: **310 px of 440**. They fit
on every task but File them, where THE FILES needs 171 more and 16 between: 57 px too many. So
A5 stands. The full labels give way to the narrow ones under about 580 px of window, and on
File them under about 770; THE FILES takes its own row from about 577 px down to 520.

The new task's other words: the footer "uncategorized.md into 3 notes · about 9 KB in 1
request"; the card "Parts the AI proposes" over "From uncategorized.md into 3 notes. Nothing is
written yet: tick what to file." (Write them up's card says "Notes the AI proposes"). File them's
example in the shots, "Sort these into my recipes and bread notes.", may stay: no task is called
Sort now.

### 10.3 Part of the new task, by how much each matters

These are in the phases of section 7 (4b, 5 and 6) and in the mockups of section 4. Three days.

| # | What is wrong | Who it hurts | The fix | Days | Risk |
|---|---|---|---|---|---|
| A1 | The source costs a click every run, and the natural start dead-ends: "AI task on this note…" on `uncategorized.md` opens the window on that one file, and the notes to file into must be fetched through Files… | Everyone, on the path the issue describes | 3.1: a window opened on one note takes from it, and offers the other notes of its group in the bar a big folder add asks in (D-249); Enter adds them, Esc leaves them | 0.5 | Low. Nothing is added until the question is answered; a wrong source is one choice away |
| A2 | The window has keys for its text fields and nothing else (10.5), so a task whose source must be chosen could not be run from the keyboard | Keyboard users | TAKE FROM and THE SOURCE join the Tab order after the instruction. Down or Space opens the list; Up, Down, Enter and Esc work it as the group list's do (`task_dest_key`, `app/task.rs:1159`); a letter jumps to the next name; Left and Right move THE SOURCE. The card is worked wholly by keys (3.6) | 0.5 | Medium. Esc's and Enter's rules (D-241, D-250) are subtle and tested. A test holds the other tasks' Tab order where it is |
| A3 | One request can take a minute, and the window shows a still line and a dead button. The characters received are counted and never drawn (`app/ai_events.rs:483`; `task_draw.rs:189` draws the words only) | Everyone, every run; most with a slow local model | The button reads "Stop" while the request is out; the field adds "… 1,240 characters back" (4.2) | 0.25 | Low |
| A4 | A write over several files would end in a toast. A file that was not written has nowhere to be read, and undo is in a menu the user must know of | Anyone whose run half-fails or who regrets it at once | 4.6: the card stays as the report, a row per file, with "Undo this run…" and Close | 0.5 | Low. One more face of the card to test and shoot |
| A5 | The fifth segment takes File them's room (the figures are in 10.2). At 1280 px THE FILES loses its caption and keeps its words by about 12 px (`task_draw.rs:138`). At 520 px, the window's least width (`app.rs:3493`), the five narrow labels are about 310 px of 440 and THE FILES needs 171 and 16 more, so its words would be squeezed by 57 px | File them's users in a narrow window, from about 577 px down | Where the two do not fit in one row, THE FILES takes a row of its own under the picker, on File them only | 0.5 | Medium. Six existing `*-520` shots change and File them's list loses 44 px there. Yours to look at (question 7) |
| A6 | The review card is two columns in 1120 px. Under about 900 px the right one has no room for two number columns and the text | Laptop and half-screen users | Under 900 px one column at a time: the list, then a file's changes with Back | 0.5 | Low. A second layout to test; shot `parts-review-520` |
| A7 | A click on another task throws a plan away without a word (`set_task` clears `planned`, `task_ui.rs:1282`). Five segments make a stray click likelier, and this plan cost a request | Anyone who misclicks after the answer came | With a plan kept, the first click on another task says once what it drops, as Cancel does for Write them up's plan (D-228); the second changes the task | 0.25 | Low |
| A8 | The words: the names are the owner's now (phase R, a day of its own), and each task has a tooltip (phases T1 and T2, a day and a half) | First-time users | Section 2 and 3.11 | In R, T1, T2 | Every `task-*` shot changes |

### 10.4 The existing window, apart from the new task

Separate work, each on your word (question 8). Five days in all. None is made worse by the new
task except where A5 and A7 say so.

| # | What is wrong | Who it hurts | The fix | Days | Risk |
|---|---|---|---|---|---|
| B1 | While a request is out, File them and Edit each have no Stop. The button is drawn off (`stopping` is Write them up's alone, `task_draw.rs:753`), Esc is the only stop, and the one live button, Cancel, closes the window with its files and its instruction, unasked (`task_close_asked` warns only of a kept plan, `app/notes_run.rs:729`) | Anyone who reaches for the mouse to stop a request | The button reads "Stop" on every task while a request is out; Cancel then stops first | 0.5, or 0.25 with A3 | Low. New states only; no resting shot changes |
| B2 | Nothing says what the picked task does. D-245 took "WHAT TO DO" out; the placeholder is the only description and is hidden once the box has words; and the box keeps its words when the task changes | First-time users; anyone who changes task with words typed | The line under the title says what the picked task does (10.2's sentences). Each task keeps its own instruction while the window is open | 0.75 | Low. The line under the title changes in every task shot. **The tooltips of 3.11 close a part of this**: they tell a pointer that rests on a segment. They do not tell the keyboard before B3, they are not there at a glance, they are gone from a segment once it is pressed, and they do nothing about the box keeping its words (question 13) |
| B3 | No keyboard beyond the text fields (10.5). File them's group cannot be changed without a mouse either: its list has keys only once a click has opened it (`app/task.rs:1159`) | Keyboard users | One focus order: the picker (Left, Right), the fields, the row's controls, the list (Up, Down, Space ticks), the buttons. The toolkit's `focus` gives the order and the ring. PageUp and PageDown also scroll while a request is out (today `app/task.rs:1066` returns before `:1078`, though D-168 says the scrollbars work) | 2 | Medium. Esc's order and the question's Enter must hold; focus rings are new visible states in every task |
| B4 | Edit each's limit of 20 is said only on the rows it leaves out (`task_ui.rs:331`); the footer reads "20 files · … in 20 requests" | Anyone who opens a group of more than 20 notes | The footer says it: "20 of 30 files: a rewrite takes 20 a run. Settings › AI tasks changes it." | 0.25 | Low |
| B5 | SAVED PROMPTS keeps 96 px with nothing in it (`PROMPTS_H`, `task_ui.rs:24`), in every shot looked at. At 520 x 600 the list is three rows | Every user with no saved prompt of that kind, so every new user | One line of 28 px when there is none; the list takes the rest | 0.5 | Low. Every shot with no prompt changes |
| B6 | After a rewrite, undo is two menus away and said by a toast (`app/task.rs:2516`). In the list a run of twelve files reads "Rewrite · pasta.md · 12 files", the first file standing for the run (`overlays.rs:1548`) | Anyone who wants a rewrite back | "Rewrite · pasta.md and 11 more"; when the run ends, its last word in the window is a link that opens "AI runs…" | 0.5 | Low |
| B7 | The footer's second line is a fragment, "Claude · sent to it" (`task_draw.rs:957`), and each row repeats its heading: "41 bytes · read and sent" under "TEXT · READ AND SENT" | Everyone, a little | "Sent to Claude Code · Sonnet", or "Nothing is sent"; a row says its size | 0.25 | Low. Every task shot changes |
| B8 | The `task-files*` shots show a state real use cannot reach: "A new group: Recipes" in the button while the footer says "Choose the group the files go to first." The demo sets a named new group (`app/task.rs:3122`, `:3168`); real use sets an empty name, then a made group (`:1188`) | You: the window is approved by its shots (rule 6) | The demo makes the group as the window does | 0.25 | Low. The shots change to what a user sees |

### 10.5 Keyboard, themes, small windows

**Keyboard, as the code has it.** Tab moves between the text fields and nowhere else
(`app/task.rs:1091`). Enter runs the task, or first comes back to the instruction (`:1104`).
PageUp and PageDown scroll the list (`:1078`). Esc has seven meanings in a fixed order (`:989` to
`:1053`): stop the request, close a list, leave a field with words in it, answer a question, stop
a read, warn once, close. That order is deliberate (D-241, D-250) and stays. No key changes the
task, ticks a file, opens Add… or the group list, or picks a saved prompt. A2 gives the new task
its keys; B3 is the rest.

**Themes.** The dark window was looked at in `task-files-plan-dark` and reads well; the button
drawn off is faint but legible. The new states that need both themes are the source's mark, a part
unticked with its reason (dim words on a dark ground), the right column's tints
(`hunks_ui::tints`, `hunks_ui.rs:389`) and the report's failed row. Each has a shot in section 4,
and the pull request says which shot shows which.

**Small windows.** The least window is 520 x 360 (`app.rs:3493`). At 520 x 600 the list shows
three rows, because the header, the picker, the box, the prompts and the row take 300 px before it
(B5). The five narrow labels fit 440 px on every task but File them (10.2, A5). A tooltip is 340
px wide there and stays inside the window (3.11). The new row fits 440 px with THE SOURCE as "Take
out | Leave" and no caption; that is worked out, and `task-parts-520` is what shows it. The card
is A6.
