# What the AI tasks get next: a plan

Written 2026-12-01 for the owner to approve. "You" in this document is the owner. Nothing here is
built. It follows `docs/ai-organize-plan.md` (File its parts, D-292 to D-303) and keeps its form.
It does three things:

- **Section 2** designs the prompt-history dropdown you asked for. It stands on its own: read it
  and look at its mockups without the rest.
- **Section 3** designs the one large piece I recommend: File its parts making new notes.
- **Section 4** gives a verdict on every proposal the main session made, and adds what it missed.

Section 9 is the ranked list, with days. Section 10 is your questions.

**What I read.** `CLAUDE.md`, `docs/STATE.md`, `docs/ai-organize-plan.md`; `docs/DECISIONS.md`
D-030, D-079, D-089, D-142, D-143, D-205, D-249, D-292 to D-304. The code in this worktree at
`d920b9d`: `task_ui.rs`, `task_draw.rs` (the field and the saved prompts), `task_parts.rs`,
`app/task.rs` (keys, the prompt pick, `task_run`), `parts_ui.rs`, `app/parts_review.rs` and
`app/parts_write.rs` by function, `recall.rs`, `app/ai_events.rs` (the saved prompts),
`mdedit-core`'s `ai.rs`. The toolkit in `..\markdown-shared-rs`, read only, at `8f0c57a`, which
may not be the pinned `7613c96`: `parts.rs`, `parts/compose.rs` and `split/answer.rs` by
function, `runs.rs` by its `created` fields, `docs/CATALOGUE.md` for `dropdown` and `menu`.

**What I did not do.** No build, no run, no request to a model, no measurement. Every figure in
days is an estimate. Where I say "the code has", I read it; where I say "I did not check", I did
not. The mockups are drawings: they are not shots, and a shot is still only how it is shown
(rule 6).

---

## 1. Where things stand, and the one rule

The five tasks: Write them up, File them, Cut into notes, Edit each, File its parts. You ran File
its parts on a wiki dump, one tight list of 75 bullets, and wanted: "Bullets that match no
existing file go into a new file named for their topic, one per topic." It cannot make a note
today. That is the gap this plan closes first after your dropdown.

**The rule kept** (D-030, extended by D-293): a model's words reach a file only as one cleaned,
shown, editable line. Nothing I recommend changes it. Section 3 uses it once more: a new note's
title is one such line, and the same words, cut down further, are its file name. That is two
places for one line, and the split already does exactly this. The proposals that would break the
rule are named in section 4, and none of them is recommended.

**The budgets** (rule 1): first frame under 100 ms, under 30 MiB, a keystroke under 8 ms, nothing
new on the launch path. Each recommended piece says why it cannot move them, and is measured
before and after all the same.

---

## 2. The prompt history, next to the instruction box

This section stands alone. It is yours to approve from the mockups in 2.6 before anything is
built.

### 2.1 The decision

**A small button at the right end of the instruction box opens a list of the instructions you
sent before, for the task picked. Picking one fills the box. Nothing runs until you press the
button as always.** Up and Down in the box step through the same list without opening it, as
they do in the find box today.

| Option | Why not, or why |
|---|---|
| Put recent instructions into the SAVED PROMPTS list | Not chosen. That list is yours: named, edited in a file, kept for ever. Twenty automatic lines would bury it |
| Up and Down only, no button | Not chosen alone. It is invisible. It stays, as the keyboard's way in |
| A new widget in the toolkit, a box you can type in with a list | Not chosen now. The toolkit's `dropdown` cannot be typed in. The box is the toolkit's `FieldInput` and the list is its `menu::Menu`; the two together are enough here. If wiring them proves hard, that is a toolkit roadmap row (toolkit rule 6) |
| **A button in the box that opens the toolkit's menu under it** | Chosen |

### 2.2 What is kept

- **Per task.** Five lists. An instruction for Edit each means nothing to File them, and saved
  prompts are already kept by kind.
- **The last 20 of each task**, newest first. An instruction sent again moves to the top and is
  not listed twice. These are the find box's rules and its code (`recall::Recall`, `KEPT` 20,
  `recall.rs:5`).
- **One line, at most 1000 bytes, no control characters** (`ENTRY_MAX`, `recall.rs:7`). The box
  is one line, so nothing is cut.
- **Kept when it is sent.** An instruction joins the list when a request goes out with it. Not
  while you type, not when a run is refused, and not when the AI is off and the plan is made
  here, because then the instruction was not used.
- **Not kept:** an empty box; an instruction that is, word for word, one of your saved prompts
  for that task. The saved one is listed right under the box already.

### 2.3 Where it is stored

A file of its own, `ai-recent.txt`, in the settings folder, beside `ai-prompts.md`
(`core_ai::PROMPTS_FILE`, found by `ai_prompts_path`, `app/ai_events.rs:34`).

```
parts	each recipe to the note of its dish
parts	bullets that match no note go into a new note named for their topic
rewrite	make the prices a table
```

One entry to a line: the task's stored word (`notes`, `file`, `split`, `rewrite`, `parts`), a
tab, the instruction. An entry holds no control character, so a tab cannot be inside one. It is
plain text: you can open it, delete a line, or delete the file.

| Why this file, and not… | |
|---|---|
| …the session file, where the find history is | The session is read at launch. This file is read when the task window first opens, with the saved prompts, and only again when its date or size changed (as `ai_load_prompts` does). **Nothing is added to the launch path** |
| …`ai-prompts.md` | That file is yours, and the app only ever appends a prompt you saved. Automatic lines do not belong in it |
| …the library folder | The library may sync. This must not |

The file is read only if it is under 128 KB. A line with a word this build does not know is
kept and written back, so a newer build's task is not lost. A line that is bad in any other way
is dropped. The reader has no path that can panic (rule 11): it splits lines and takes no slice
by a number from the file. It is written whole and atomically (`files::replace`) when a request
goes out.

**With `--no-session` and no `MDEDIT_SETTINGS`** there is no settings folder for the build, so
nothing is read and nothing is written, as for the saved prompts (`snippets_path`,
`app/completion.rs:72`; rule 9). The button is then drawn off. A test build with a scratch
`MDEDIT_SETTINGS` keeps its own file in the scratch folder and never touches yours.

### 2.4 Privacy

- The file stays on this PC. Being in the list sends nothing. An entry leaves the machine only
  when you run it, to the provider you chose, as any instruction does. No network use is added.
- It holds only what you typed in the box. No file name, no path, no answer.
- It is new only in being in one place. Each run's instruction is already kept in the run's
  record in the library's `.runs` folder (D-076), for 20 runs or 90 days.
- You forget one entry, one task's entries, or all of them: 2.5. Deleting the file forgets all.
- Shots are made on a scratch settings folder, so no shot can show your history.

### 2.5 How it works

**The button.** 28 px wide, at the right end of the box, inside its frame, after a hairline. It
shows a small down chevron. With no entry for the picked task it is drawn off, and its tooltip
says "No recent instructions for this task yet." With entries its tooltip says "Recent
instructions (Alt+Down)". While a request is out the box shows the progress line and the
characters back, as now, and the button is not drawn. The text of the box ends 28 px sooner;
nothing else in the window moves.

**The list.** Under the box, as wide as the box, never over it. A caption row, "RECENT · FILE
ITS PARTS", then one row to an entry, 30 px, newest first, cut with an ellipsis where it does not
fit. At most 8 rows show; the wheel and the keys scroll the rest. It keeps 8 px inside the card,
so in a short window it shows fewer rows, three at least. After a rule, the last row: "Forget
these 4 instructions…". It covers the saved prompts and the row under them while it is open.

**A row that is cut** shows its whole text in the wrapped tooltip of D-300 when the pointer
rests on it, or after the same wait when the keys have it.

**On the highlighted row**, at its right end: "Save as a prompt" and "✕".

- **Save as a prompt** appends it to `ai-prompts.md` with the task's `kind:` line, named from
  its first words (`append_prompt_of` and `prompt_name`, `mdedit-core` `ai.rs:601`, `:554`: both
  exist). The saved prompts list shows it at once. The entry then leaves the recent list, by the
  rule of 2.2. Today a task's prompt can only be saved by editing the file in Settings.
- **✕** forgets that entry. So does the Delete key.

**Forgetting a task's list** takes two steps, as the window's other warnings do. The first click
changes the row to "Forget 4 instructions of File its parts? Click again." The second forgets
them. Anything else takes the question back. **Forgetting everything** is one action row in
Settings › AI tasks: "Forget the recent instructions".

**Keys.**

| Key | Where | What it does |
|---|---|---|
| Alt+Down, or F4 | In the box | Opens the list, the newest entry highlighted. The toolkit's dropdown uses the same two keys |
| Up | In the box, list closed | The next older entry is put in the box. What you had typed is kept as the draft |
| Down | In the box, list closed | The next newer entry, and last your draft again |
| Up, Down, PageUp, PageDown, Home, End | List open | Move the highlight |
| Enter | List open | Fills the box and closes the list. It does **not** run the task. The next Enter does |
| Esc | List open | Closes the list. The box is as it was. This is the "closes a list" step of Esc's order (D-241), so Esc does not go on to close the window |
| Delete | List open | Forgets the highlighted entry |
| A letter | List open | Closes the list and types into the box |
| Tab | List open | Closes the list and moves on, as from the box |

Up and Down do nothing in the box today, so no key changes its meaning. Typing after a step
starts a new draft, as in the find box (`Recall::typed`). In File its parts, Down on TAKE FROM
still opens that list; these keys act only while the keyboard is in the instruction.

**The pointer.** A click on the button opens and closes the list. A click on a row fills the
box. A click anywhere else closes the list and is used where it lands, as with the window's
other lists. The list is the toolkit's menu, so its held press is let go on a lost focus
(toolkit rule 3), and it reports its bounds so that only its part is repainted (D-302).

**How it differs from SAVED PROMPTS.**

| | SAVED PROMPTS | Recent |
|---|---|---|
| How an entry gets there | You save it | By itself, when sent |
| Has a name | Yes | No, it is its own text |
| How many | As many as you keep | The last 20 of each task |
| How long it stays | Until you delete it | Until 20 newer ones push it out |
| Where | `ai-prompts.md`, edited as a document | `ai-recent.txt`, written by the app |
| May be several lines | Yes | No |
| Seen | Always, under the box | Only when opened |
| Also in the palette and the editor's AI menu | Yes, the rewrite ones | No |

The path between them is "Save as a prompt". A recent one you keep using becomes a saved one in
one click.

**The box keeps its words when the task changes**, as it does now (`set_task`, `task_ui.rs:1447`,
does not clear it). The button then lists the new task's entries.

### 2.6 Mockups

One drawing serves both themes; the table under the drawings says what differs. Each state
becomes a shot in `tests/shots.sh`, in both themes, made with `--task-demo` on a scratch settings
folder with a fixture `ai-recent.txt`. The shots are named beside each drawing.

**A. The window at its normal width, the list closed.** Window 1280 x 800, card 880 x 704. Shots
`task-recent` and `task-recent-dark`. Only the button is new.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ AI task                                                          [ Add… ]    │
│ The 6 notes of Recipes, from the Notes pane. Read here and sent only to…     │
│ ┌───────────────┬───────────┬────────────────┬───────────┬────────────────┐  │
│ │ Write them up │ File them │ Cut into notes │ Edit each │▓File its parts▓│  │
│ └───────────────┴───────────┴────────────────┴───────────┴────────────────┘  │
│ ┌────────────────────────────────────────────────────────────────────┬─────┐ │
│ │ each recipe to the note of its dish▏                               │  ▾  │ │
│ └────────────────────────────────────────────────────────────────────┴─────┘ │
│ SAVED PROMPTS                                                                │
│   By dish                                                                    │
│   Each recipe to the note of its dish; shopping lists stay where they are.   │
│                                                                              │
│ TAKE FROM  [ uncategorized.md  ▾ ]  THE SOURCE [▓Take the lines out▓│ Leave… │
│──────────────────────────────────────────────────────────────────────────────│
```

**B. The same, the list open**, by Alt+Down or a click on the button. The first row is
highlighted. Shots `task-recent-open` and `task-recent-open-dark`.

```
│ ┌────────────────────────────────────────────────────────────────────┬─────┐ │
│ │ each recipe to the note of its dish▏                               │▓ ▾ ▓│ │
│ └────────────────────────────────────────────────────────────────────┴─────┘ │
│ ╭──────────────────────────────────────────────────────────────────────────╮ │
│ │ RECENT · FILE ITS PARTS                                                  │ │
│ │▌ each recipe to the note of its dish                Save as a prompt   ✕ │ │
│ │  bullets that match no note go into a new note named for their topic     │ │
│ │  by cuisine, then by course                                              │ │
│ │  everything about bread goes to bread.md                                 │ │
│ ├──────────────────────────────────────────────────────────────────────────┤ │
│ │  Forget these 4 instructions…                                            │ │
│ ╰──────────────────────────────────────────────────────────────────────────╯ │
│ TAKE FROM  [ uncategorized.md  ▾ ]  THE SOURCE [▓Take the lines out▓│ Leave… │
│──────────────────────────────────────────────────────────────────────────────│
```

The list lies over SAVED PROMPTS and, with eight entries, over the row under it and the top of
the file list. It has the frame, the shadow and the fade the window's other menus have.

**C. The window at 520 px, the list open.** Window 520 x 600. The box is 440 px wide and so is
the list. Shots `task-recent-520` and `task-recent-520-dark`. In File its parts at this width
TAKE FROM and THE SOURCE are on two rows, as today; the list lies over them while open.

```
┌────────────────────────────────────────────────┐
│ AI task                              [ Add… ]  │
│ The 6 notes of Recipes, from the Notes pane…   │
│ ┌──────────┬──────┬─────┬──────┬────────────┐  │
│ │ Write up │ File │ Cut │ Edit │▓File parts▓│  │
│ └──────────┴──────┴─────┴──────┴────────────┘  │
│ ┌──────────────────────────────────────┬─────┐ │
│ │ each recipe to the note of its dish▏ │▓ ▾ ▓│ │
│ └──────────────────────────────────────┴─────┘ │
│ ╭────────────────────────────────────────────╮ │
│ │ RECENT · FILE ITS PARTS                    │ │
│ │▌ each recipe to the note of its…   Save  ✕ │ │
│ │  bullets that match no note go into a new… │ │
│ │  by cuisine, then by course                │ │
│ │  everything about bread goes to bread.md   │ │
│ ├────────────────────────────────────────────┤ │
│ │  Forget these 4 instructions…              │ │
│ ╰────────────────────────────────────────────╯ │
```

At this width "Save as a prompt" reads "Save". A cut row shows its whole text in the wrapped
tooltip (2.5). At the least window, 520 x 360, the list shows the caption, three entries and the
Forget row, and scrolls. Shot `task-recent-min`, light only.

**D. The smaller states.** Each is one row of the drawings above.

```
│ │                                                                    │  ▿  │ │
      no entry for this task: the button is drawn off. Shot task-recent-none

│ │  Forget 4 instructions of File its parts? Click again.                   │ │
      the Forget row after its first click. Shot task-recent-forget

│ │ Asking Claude Code · Sonnet · uncategorized.md into 3 notes… 1,240 char… │ │
      a request is out: no button, the progress line as now. Shot task-parts-asking (exists)
```

**What differs between the themes.** All colours are the window's own palette names, already
used by the box and the saved prompts (`task_draw.rs:172` to `:300`). No new colour is added.

| Part | Light and dark alike use | To look at in the dark shot |
|---|---|---|
| The box's frame | `accent` with the keyboard in it, `line` otherwise | Unchanged |
| The hairline before the button | `line` | That it is seen at all on the dark field |
| The chevron | `muted`; `text` under the pointer; `faint` when off | The off chevron: `faint` on a dark field is the faintest thing in the window |
| The button, open | A `hover` fill | That it reads as pressed, not as a second field |
| The list's ground and frame | The menu's, as the Add menu | The shadow on a dark card |
| The caption row | `muted`, 11 px, semibold, as "SAVED PROMPTS" | |
| An entry | `text`, 13 px | |
| The highlighted row | A `hover` fill and the accent stripe | The stripe against the fill |
| "Save as a prompt", "✕" | `muted`; `text` under the pointer | That both are seen on the fill |
| The Forget row | `muted`; in its question state, `text` | |

**What to look for in each shot.** A: the button sits inside the frame and the instruction's
last characters stop before the hairline. B: the list is exactly as wide as the box, and no row
touches the frame. C: no word is cut inside a word, and "Save ✕" does not meet the text. The
dark shots: the off chevron, the hairline, the stripe.

### 2.7 Pros, cons, risks

**For.** It is what you asked. It costs no launch time and a few kilobytes. Its list model
exists and is tested. It gives the window its first way to save a prompt.

**Against.** One more control in a full window. One more file in the settings folder. A list of
what you typed, kept until you forget it.

| Risk | What limits it |
|---|---|
| The history shows something private on a shared screen | It is closed until opened. One entry, a task's list, or all of it can be forgotten. Question 2 asks whether you want a switch to keep none |
| Up and Down surprise someone | They do nothing there today. They are the find box's keys. A test holds every other key of the window where it is |
| Enter in the list runs the task by accident | Enter only fills the box. A test says so |
| Esc closes the window with the list open | The list joins Esc's "closes a list" step. A test says so; D-241's order is not changed |
| The file is damaged, or huge | Read under 128 KB only, line by line, no panicking path, fuzzed with random bytes |
| Two windows of mdedit write the file | The last one to send wins the file. At worst an entry of the other window is missing. Not fixed; said here |
| The list drawn under a later card | It is drawn with the window's other menus, after the card's parts. A shot per state |
| The budgets | The file is read on the window's first open, not at launch. Memory: at most 100 KB if every entry were 1000 bytes; a few KB in practice. A step with Up is one copy of a string. Measured before and after: first frame and private memory |

### 2.8 Shared, and mdedit's

| Piece | Where | Why there |
|---|---|---|
| The list model | `recall::Recall`, as it is, in mdedit | It exists. Rule 8 says shared first: if mdview's find box wants it, it moves to the toolkit then, unchanged. I did not check mdview |
| The file's reader and writer | `mdedit-core`, beside the saved prompts in `ai.rs` | The task words are mdedit's |
| The list on screen | The toolkit's `menu::Menu`, as `dropdown` places one | No new widget |
| The button, the keys, the wiring | `task_ui.rs`, `task_draw.rs`, `app/task.rs` | The window is mdedit's (D-141) |

**No new dependency.** Nothing is added to `Cargo.lock`. The toolkit is not changed, unless the
menu under a field proves hard to wire, in which case the pull request says so and the toolkit
gets a roadmap row.

### 2.9 Phases

| # | What ships | Files | Days |
|---|---|---|---|
| H1 | The file: read, write, five lists, unknown words kept. Headless | `mdedit-core` `ai.rs` and tests | 0.5 |
| H2 | The button, the list, the keys, Up and Down, kept when sent, forget, "Save as a prompt", the tooltips, the repaint bounds, the lost press | `task_ui.rs`, `task_draw.rs`, `app/task.rs`, `app/modal.rs` (the Settings row), `tests/shots.sh` | 2 |
| H3 | DESIGN's section, STATE, DECISIONS, the release note; first frame and memory before and after | docs | 0.5 |
| | **Total** | | **3** |

**Tests, each watched fail with its fix reverted.** The file reads back; a line with an unknown
word survives a write; random bytes panic nowhere. An instruction is kept when a request goes
out, and not when the run is refused, the box is empty, the AI is off, or it equals a saved
prompt. The twenty-first pushes the oldest out; a repeat moves up. Each task lists its own.
Alt+Down and F4 open; Enter fills and does not run; Esc closes the list and not the window;
Delete forgets one; the Forget row needs two clicks. Up and Down step and come back to the
draft. With no session nothing is read or written and the button is off. "Save as a prompt"
appends with the right `kind:` and the entry leaves the list. A lost focus lets the list's press
go. The other tasks' keys are as they were.

---

## 3. File its parts makes new notes

### 3.1 The decision

**Where no note you ticked fits, the model may name a new note. It gives one title line and
nothing else. The app makes the file from the source's own lines.** Several parts with one title
make one note. That is your sentence: a new file named for their topic, one per topic.

**And the task may be run with no note to file into at all.** Then every part goes into a new
note. That is "cut by topic", gathering lines that are not next to each other, and it needs no
change to Cut into notes (4.2).

| Option | Why not, or why |
|---|---|
| The model returns each new note's text | Not chosen. It gives up D-030 |
| Make the notes with Cut into notes first, then file | Not chosen. Cut makes notes of lines that are next to each other. A wiki dump's topics are scattered |
| A sixth task, "Sort into new notes" | Not chosen. It is the same request, the same card and the same undo with one field more |
| **One more field in the answer of File its parts** | Chosen |

### 3.2 The answer

```json
{"version":1,"parts":[
  {"from":3,"to":3,"new":"Rust tooling","confidence":0.9,"why":"about cargo"},
  {"from":9,"to":11,"new":"Rust tooling","confidence":0.8,"why":"about clippy"},
  {"from":12,"to":18,"note":0,"under":32,"confidence":0.9,"why":"a sauce"}]}
```

`new` is the words of a new note's title. A part has `note` or `new`. With both, `note` wins and
the row says so. In a new note the first cut reads no `under` and no `heading`: the parts go in
source order under the title. The system text gains two sentences: only where no numbered note
fits; a few plain words, no Markdown, no path, no file ending.

Nothing more is sent than today. With no note ticked, only the source goes.

### 3.3 The checks

They are the checks of File its parts (organize plan 3.4), with these added. None can panic.

1. **The title's words** are cleaned as a new heading's are (check 10 there): a JSON string, the
   first 512 bytes, controls and invisible marks out, one line, `#`s off the ends, 80 characters,
   no address, at least one letter or digit. Words that fail are no title: the part stays in the
   source and its row says why.
2. **The file name** is made from those words by the split's `note_slug`
   (`crates/mdshared-app/src/split.rs:247`), with `.md`. Words that give an empty name are no
   title.
3. **A note that was sent.** The words are compared by the heading key (check 13 there) with
   each sent note's name and first heading. A match goes to that note, at its end, and the row
   says "into pasta.md, which you ticked (the AI proposed a new note “Pasta”)".
4. **Parts with one title** share one note: one key, one file, the first spelling, the parts in
   source order with one blank line between them.
5. **A file already in the folder.** The source's folder is listed once, names only, when the
   plan is made. A name that is taken gives a row that cannot be ticked: "not made: there is a
   gardening.md in the folder. Rename it with F2, or add that note and ask again." No number is
   added to the name. A second `gardening-2.md` made without a word is worse than a refusal.
6. **At most 50 new notes** are kept from an answer. Past that the parts stay in the source and
   the card says how many.
7. **The note's text** is composed by the app: the title line `# ` and the escaped words (check
   11 there), a blank line, then the parts. When the first line of the first part is itself a
   level-1 heading, no title line is written and the file is still named from the words; this is
   the split's `title_added` rule.
8. **The proof, before the write:** taking the title line and the app's blank lines out of the
   new note's text gives the source's lines of its ticked parts, in order, byte for byte; the
   title line, made again from its words, is the same to the byte; the file name, made again
   from the words, is the same.

### 3.4 Where a new note is made

In the source's folder. When the library lists the source, the new note is listed in the same
library file and the same section, with one link line the app writes, as a split's notes are
listed. When the library does not list the source, the file is made beside it and no library
file is touched. The write is `files::create_new`, which refuses a name that is taken; so the
check of 3.3 is made twice, and the second one cannot be raced.

### 3.5 The review

A new note is a row of its own on the card, where a note filed into has its row. It shows the
file name, then the title line as it will be written, and is marked "NEW NOTE · the AI's title".
It comes ticked.

```
│ WHAT MOVES            Untick the new notes
│ ▾ pasta.md                    +7 lines
│   ☑ lines 12–18  under “Sauces”
│ ▌ ☑ rust-tooling.md           NEW NOTE
│       # Rust tooling     the AI's title
│       ☑ line 3
│       ☑ lines 9–11
│       ☑ line 40
│ ▾ ☐ gardening.md              NEW NOTE
│       not made: there is a gardening.md
│       in the folder. F2 renames it
│       ☐ lines 5–6     stays in the source
│ ▸ wiki-dump.md                −12 lines
│ STAYS IN wiki-dump.md
│   lines 1–2, 4, 7–8, 19–39, …
├─────────────────────────────────────────
│ 5 parts · 4 ticked · 1 new note      [ Discard ] [ Back ] [▓File 4 parts▓]
│ Added lines are lines of wiki-dump.md, but the 1 title marked NEW. Undo: AI runs.
```

Shots: `parts-review-new` (above, the new note selected, its whole text on the right as added
lines, the title line marked "the AI's words"), `parts-review-new-clash`, `parts-review-new-off`,
`parts-review-new-rename`, `parts-review-new-520`, each in both themes.

- **Unticking the new note keeps its parts in the source.** A new heading's parts have another
  place to go; a new note's parts do not. Their rows go dim and read "stays in the source". The
  parts keep their own ticks, so ticking the note again brings them back.
- **F2 renames it.** What you type passes checks 1 to 5. The file name follows the title. A name
  a sent note has puts the parts into that note.
- **"Untick the new notes"** over the list unticks them all. When more than half of the parts
  bring a new note, a line says so: "The AI proposed 14 new notes for 20 parts."
- **A new note with no ticked part is not made.**

**The window before the run.** With no note ticked the footer no longer refuses ("Tick a note to
file into…", `task_parts.rs:11`). The button reads "Make the plan for new notes" and the list's
heading says "NOTHING TICKED TO FILE INTO · EVERY PART GOES TO A NEW NOTE". Shot `task-parts-new`.

### 3.6 The write, the record, undo

The order of organize plan 3.7 stands, with one step put first.

| # | Step | If it fails | What is left |
|---|---|---|---|
| 1 | The record is made, "writing" | Nothing else is done | Nothing changed |
| 2 | Each new note is made with its whole text. The record marks it made only after the file exists | Its parts are not moved | No file, or a whole one |
| 3 | The library's link lines for the notes made | Said in the report: the notes are made and not listed | The notes, unlisted |
| 4 | Each note filed into, as now | As now | As now |
| 5 | The source, last: less the parts whose note was made or written | As now: the lines are in both places | |
| 6 | The record is closed; the report lists each file | | |

A line is in the source, in a note, or in both, never in neither. That holds as before.

**The record** is File its parts' own kind (D-297). It gains the notes the run made, each with
the digest of what was written, as the split's and File them's records have (`created`,
`runs.rs:312`). **Undo deletes a file only when the record says this run made it and it still
holds what the run wrote.** One you changed since is kept and listed. The rule of D-297 stands
for them: no new note is deleted unless the source goes back or still holds its original.

**An older build.** 1.7.0 and 1.7.1 know the kind `parts` and do not know made notes. Undoing
such a run with them would put the source and the old notes back and leave the new notes: lines
in two places, none lost. That is the safe direction, but it is not a whole undo. So a record
with made notes carries a version the older builds do not have, and they list it as a newer
version's and leave it alone (D-134). Phase N2 has the test, against the 1.7.1 reader.

### 3.7 Pros, cons, risks

**For.** It does what you asked on the wiki dump. It adds nothing to what is sent. Its pieces
exist: the title's cleaning is the heading's, the file name is the split's, making a file that
refuses a taken name exists, and so does a record that deletes only what it made.

**Against.** A run can now make files, where it only changed files before. One more kind of row
on a card that already has two. A record format that 1.7.x cannot undo.

| Risk | What limits it |
|---|---|
| A note for every bullet | The line over the list, "Untick the new notes", 50 at most |
| Two topics that are one ("Rust", "Rust tooling") | The key folds case, marks and plurals only. You rename one onto the other with F2 and they become one note |
| A new note beside an unticked note on the same topic | The model never saw that note. The clash is found only when the names are the same. Otherwise you get a second note on the topic. Said, not solved: tick the group's notes |
| A file is made over another | `create_new` refuses a taken name, at the write |
| Undo deletes a file you worked on | Only with the run's own bytes still in it |
| The title is two places for the model's words | One line, cleaned, shown, ticked, renamed with F2; the file name is made from it by the app and proved. The split already does both |
| A list of 300 bullets | An answer keeps 200 parts (`MAX_PARTS`). The rest stay in the source and the card says so. A second run takes them. Question 6 |
| It rests on a tight list being cut by bullets | That is the toolkit's PR #142. This work moves the pin past it, on purpose (toolkit rule 5) |
| The budgets | Nothing on the launch path: all of it is reached from the task window. One folder listing when a plan is made. Measured before and after in N3 and N6 |
| Never run against a real model | One run by hand in N6, on a copy of your wiki dump in a scratch library, with your word |

### 3.8 Shared, and mdedit's

| Piece | Where |
|---|---|
| The `new` field, the title's checks, the note's text and its proof, the count of 50 | The toolkit's `parts.rs` and `parts/compose.rs`, added beside what is there. An answer with no `new` is read as before, to the byte |
| The record's made notes, its version, undo's deletion | The toolkit's `runs.rs`, beside `start_parts` |
| The window with no note ticked, the words, "Show what is sent" | `task_ui.rs`, `task_parts.rs`, `app/task.rs` |
| The new note's row, its tick, F2, the clash, the folder listing | `parts_ui.rs`, `app/parts_review.rs` |
| The write, the link line, the report, "AI runs…" | `app/parts_write.rs`, `overlays.rs` |

No new dependency. The toolkit change is additive (rule 8): both apps' shots before and after,
then the pin moves.

### 3.9 Phases

| # | What ships | Days |
|---|---|---|
| N1 | The contract in the toolkit: `new`, checks 1 to 8, the composer and the proof, the fuzz test | 2.5 |
| N2 | The record: made notes, the version, undo. The test against the 1.7.1 reader | 1.5 |
| N3 | The pin moves, on purpose, past #142; both apps' shots; measured | 0.5 |
| N4 | The window: no note ticked is allowed; the words; the request; the tooltip's text | 1 |
| N5 | The card: the new note's row, tick, F2, the clash, the line over the list, the 520 form | 2.5 |
| N6 | The write, the link line, the report, undo from the list and the report; the documents; one real run; measured | 2.5 |
| | **Total** | **10.5** |

**Tests, in short.** Every check of 3.3 has an answer that trips it. Two parts with one title
make one file. A taken name cannot be ticked, and a file put there after the plan refuses the
write and leaves no file half made. The proof fails on one changed byte. Unticking a new note
leaves its lines in the source. A failed note keeps its lines in the source. Undo deletes a made
note only with its own bytes, and never without the source. The 1.7.1 reader lists the record
and does nothing. With no note ticked the task runs, and only the source is in the request.

---

## 4. The proposals, one by one

**Agree** means build it, perhaps later. **Change** means the need is real and I would meet it
another way. **Disagree** means do not build it; the reason follows. **Hold** means not now.

### 4.1 File its parts

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Make new notes: a title line only, shown, renamed, unticked; in the source's folder and group; proved; undo deletes; a clash refused | **Agree**, with three additions | Section 3. Added: parts with one title share a note; unticking the note leaves the lines in the source; the task runs with no note ticked. And a record version, so 1.7.x does not half-undo |
| 2 | Take from several source notes at once | **Hold** | One request with two sources doubles the contract: a source number on every part, a proof per source, and an undo that needs every source to go back. If you want it later, build a queue: several sources ticked, one run and one review after the other, as Edit each goes file by file. About 3 days. With the history of section 2 a second run is the same instruction in two keys |
| 3 | Copy instead of move, per part | **Change** | The run already has the switch: "Take the lines out" or "Leave it whole". Per part, I would add one mark on a row, "keep it in the source too", worked by a key. About 1 day. But it is not what a wiki dump needs, and I would not build it first. The need behind it may be "this bullet belongs in two notes", which a copy does not meet either |
| 4 | Leave a "see [Note](note.md)" line where a part left | **Hold**, off by default if built | The line is the app's and the label is a note's name, so D-030 holds. But an inbox is meant to empty, and a line per part fills it again. If you want it: one tick for the run, one link line per stretch of lines that left for one note, the line made again and compared in the proof. About 1.5 days |
| 5 | Saved prompts to run again on an inbox | **Mostly there** | `kind: parts` prompts are read and listed today. A window opened on one note takes from it without asking. What is missing is saving one from the window, and that is "Save as a prompt" in section 2 |

**Missed: "Put in…" on a part.** The organize plan priced it and left it for later (its phase 7,
1.5 days); I found no trace of it in the card's code. With new notes it matters more: a part
the AI sent to the wrong new note should be movable to another note, or to a new one, on the
card, without asking again. I rank it right after new notes.

### 4.2 Cut into notes

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Cut by topic, gathering lines that are apart | **Change**: do not build it here | File its parts with no note ticked is this (3.1), with "Leave it whole" where the original should stay. Building it twice gives two cards for one job |
| 2 | Leave a contents list of links in the original | **Disagree** | Cut promises that the file stays as it is, and its notes are already listed in the library file. A list in the original is a second copy of that list, and it makes Cut write the one file it never wrote. If you want links left behind, that is 4.1 number 4, in the task that already writes its source |
| 3 | Cut into existing notes too; maybe merge with File its parts | **Disagree** with merging | Cut works with the AI off, on many files, at headings. File its parts needs the AI, takes one source, and files by topic. After section 3 the line between them is clear, and the tooltips should say it: Cut is for a document with chapters; File its parts is for a heap |

### 4.3 File them

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Rename files to names the AI proposes | **Change**, narrow | Renaming a file where it lies breaks links to it from other notes. The safe form: when THE FILES is Copy or Move, the copy is named from its title, which File them already gets from the model, one line of 120 characters. Never for Link. About 2 days. I did not check whether the title can be edited on File them's plan; if not, that comes first |
| 2 | Suggest tags or front matter | **Disagree** | It breaks the rule: several of the model's words, in YAML, inside your note. And nothing in the app reads tags; the Notes pane has no filter (STATE, known gaps). It would write what nothing uses |
| 3 | Find duplicates | **Change**: without the AI | Files with the same bytes can be found by their digest when they are added, and their rows can say "the same as pasta.md". About 1 day, nothing sent. Near-duplicates need the model, and File them sends only a digest of 1200 bytes, too little to judge by. Hold that part |

### 4.4 Edit each

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Run on a selection only | **Disagree**: it exists | The editor's own command, "AI: Rewrite with instruction…", runs on the selection (`ai_scope`, `app/ai_events.rs:235`). The task window takes files, not the open document, by design |
| 2 | One review applied to many files | **Disagree** as said | Each file's answer is different text. Applying the rest unseen ends "nothing is written until you have gone through its changes" (D-142). What you want from it is speed, and that can be had safely: see below |
| 3 | A check-only mode that lists problems | **Hold** | As a new card with line numbers it is a sixth task, about 4 days. A cheap form: a switch on Edit each, "Open the answer in a new tab", which changes no file. The model's text is then in an untitled tab, and reaches a file only if you save it. About 1.5 days. Ask for it if you miss it |

**Missed: ask one file ahead.** While you review file 3, the request for file 4 is already out,
so its review opens without a wait. Every file is still reviewed before it is written, and still
checked against the bytes it was read with. D-080 priced requests at once and D-142 chose one at
a time; this is one ahead, not three. Its cost is one request wasted when you stop a run. About
2 days. It needs your word, because it spends tokens you might not use (question 8).

### 4.5 Write them up

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Add text to existing notes too, through File its parts' writes | **Change**: a link, not a mode | Write them up's text is the model's, reviewed as whole notes (D-205). File its parts proves that every moved line is your own line. Joined in one run, that proof would be about the model's draft, which you had not yet accepted. Kept as two steps it is honest: Write them up makes the note and you accept it; its report then offers "File its parts from this note…", which opens the window with it as the source. Two reviews, one click between them. About 0.75 days with the link of 4.6 |
| 2 | Link new notes to related existing ones | **Hold** | The link line would be the app's, which is fine. But it sends the names of your existing notes, which Write them up does not send today, and the library file already lists the new notes beside the old. About 2 days if you ask |

### 4.6 Across the tasks

| # | Proposed | Verdict | Why |
|---|---|---|---|
| 1 | Built-in saved prompts per task | **Agree**, as examples that are not stored | Today a task with no saved prompt shows 96 px of "None of this kind yet" (`PROMPTS_H`; the organize plan's B5, not built). Show two examples there instead, marked "an example"; a click fills the box. They are not written into your `ai-prompts.md`. File its parts' first example is your own sentence about bullets and topics. About 0.75 days |
| 2 | Chain tasks in one run, one review | **Hold**, as you would | One review over two kinds of change is where a wrong write slips through. The links of 4.5 number 1 do the chaining by hand, with each review whole |
| 3 | The AI asks one question when the prompt is unclear | **Disagree** | Every contract says "one JSON object and nothing else". A question is a second request, a new state in five tasks, and free text of the model's on the screen. What exists already answers the need: an unsure part comes unticked with its reason. If that proves too little, one optional line in the answer, cleaned and shown over the plan and never written ("The AI says: …"), is half a day |

**Missed: a bug that costs a paid request.** STATE lists "Opening Settings during an AI review
discards the result" as known to be wrong. Every feature above makes reviews longer and more
worth keeping. I did not look for the cause; I guess a day. I would fix it before adding to the
reviews.

---

## 5. Pros, cons and risks of the whole

**For.** Two things you asked for, each built from parts that exist. Nothing new is sent.
Nothing is added to the launch path. The rule about the model's words holds everywhere.

**Against.** The app is feature complete, and this is about 16 days of new surface in its
largest window. File its parts becomes the most capable task and the hardest to explain in one
tooltip.

| Risk | What limits it |
|---|---|
| The window fills up | The history adds one button. New notes add no control to the window, only rows to the card |
| Too many ways to do one thing | That is why 4.2 refuses a second "by topic" and 4.6 refuses chains |
| A plan made from a reading, not a run | Each phase ends with its tests and shots; N6 has one real run; nothing here was measured, and I say so at the top |

---

## 6. Decisions to record

Drafts for `docs/DECISIONS.md`, after D-304. Each is **Waiting** until built and looked at.

## D-305 · 2026-12-01 · The task window keeps the instructions sent, twenty to a task, in a file of its own

**Decision.** A button in the instruction box opens the instructions sent before for the task
picked; a pick fills the box and runs nothing. Up and Down in the box step through them. The
last 20 of each task are kept, one line each, when a request goes out with them. They are in
`ai-recent.txt` in the settings folder, read when the window first opens and never at launch.
An entry can be forgotten, a task's list can, and all of them can; one can be saved as a prompt.
With no session nothing is read or written. **Waiting for the owner's look at the mockups, then
at the shots.**
**Why.** The owner asked for a history beside the box. A file of its own keeps the launch path,
the owner's `ai-prompts.md` and the library as they are.
**Overturned by.** The owner.
**From.** `docs/ai-tasks-next-plan.md` section 2.

## D-306 · 2026-12-01 · File its parts may make new notes, each worded by one title line

**Decision.** A part's answer may give `new`, the words of a new note's title, in place of
`note`. The words are cleaned as a new heading's are (D-293). The app makes the file name from
them, composes the note from the title line and the source's own lines, and proves both before
the write. Parts with one title share a note. A title that matches a note that was sent goes
into that note. A new note is a row of its own on the card, ticked by the owner and renamed with
F2; unticked, its parts stay in the source. At most 50 are kept. The task may run with no note
to file into. Extends D-293 and keeps D-030: the model's words reach a file as one cleaned,
shown, editable line, here used for a title and, cut down, for the file's name. **Waiting.**
**Why.** The owner, on a wiki dump: "Bullets that match no existing file go into a new file
named for their topic, one per topic."
**Overturned by.** The owner; or new notes that prove to be noise.
**From.** `docs/ai-tasks-next-plan.md` section 3; D-030, D-293.

## D-307 · 2026-12-01 · A new note is made beside the source, never over a file, and undo deletes only what the run made

**Decision.** A new note is made in the source's folder and listed where the library lists the
source. A name that is taken is refused, on the card and again at the write; no number is added.
New notes are made first and the source is written last. The record names each note the run
made, with its digest, under a version that 1.7.x does not read. Undo deletes a made note only
while it holds what the run wrote, and only if the source goes back or still holds its original
(D-297's rule). **Waiting.**
**Why.** A line must never be in no file, and a file the owner has worked on must never be
deleted by an undo.
**Overturned by.** The owner.
**From.** `docs/ai-tasks-next-plan.md` 3.4, 3.6; D-134, D-297.

## D-308 · 2026-12-01 · Cutting by topic is File its parts with no note ticked; Cut into notes stays as it is

**Decision.** Cut into notes keeps cutting lines that are next to each other, works with the AI
off, and never writes the original. Gathering scattered lines by topic is done by File its parts
(D-306). The two tasks are not merged. **Waiting.**
**Why.** One card for one job; Cut's promise that the file stays as it is.
**Overturned by.** The owner.
**From.** `docs/ai-tasks-next-plan.md` 4.2.

## D-309 · 2026-12-01 · Weighed for the AI tasks and not built

**Decision.** Not built: tags or front matter from the AI; one review applied to many files;
tasks chained in one run; the AI asking a question; a contents list written into a file that Cut
into notes cut; renaming a file where it lies. Held until asked for: several sources in one run,
a link line where a part left, links from new notes to old ones, a check-only mode.
**Why.** Each either puts more of a model's words into a file than one shown line (D-030), or
writes without a review, or makes a second way to do what a task already does.
**Overturned by.** The owner asking for one of them; then it gets a plan of its own.
**From.** `docs/ai-tasks-next-plan.md` section 4.

---

## 7. What is not in this plan

No change to the engine `mdedit-ai`. No new dependency. No change to what any task sends, except
that File its parts may now send the source alone. No change to Cut into notes or Write them up
beyond one link in a report. The web plan (`docs/ai-web-plan.md`) is untouched.

---

## 8. How the pieces depend on each other

- The history (H1 to H3) depends on nothing and touches only mdedit. It can be built first, by
  itself, and released by itself.
- New notes (N1 to N6) start in the toolkit. N1 and N2 are in different files there and can be
  built at once. N4 and N5 follow the pin of N3.
- "Put in…" follows N5 in the same files.
- The examples follow H2 in the same part of the window.
- The Settings bug is apart from all of them.

---

## 9. What I recommend building, in order

| # | What | Days | Why here |
|---|---|---|---|
| 1 | **The prompt history** (section 2), once you have approved its mockups. "Save as a prompt" is in it | 3 | You asked for it. Small, alone, no risk to the budgets |
| 2 | **File its parts makes new notes**, and runs with no note ticked (section 3) | 10.5 | Your wiki dump. It also gives "cut by topic" for nothing |
| 3 | **The fix: Settings opened during a review discards the result** | about 1, not looked into | A known fault that throws away a paid answer; reviews are about to get longer |
| 4 | **Examples where a task has no saved prompt** (4.6, 1) | 0.75 | Fills a dead 96 px, and teaches each task by its own sentence |
| 5 | **"Put in…" on a part** (4.1) | 1.5 | Corrects a part on the card without asking again |
| 6 | **A link from a report to the next task** (4.5, 1) | 0.75 | Chains by hand, each review whole |
| 7 | **"Keep it in the source too", per part** (4.1, 3) | 1 | The small form of copy per part |
| 8 | **Edit each asks one file ahead** (4.4) | 2 | Speed without giving up a review; needs your word on tokens |
| 9 | **File them names a copy from its title** (4.3, 1) | 2 | Only for Copy and Move |
| 10 | **File them marks files with the same bytes** (4.3, 3) | 1 | No AI |
| | **1 to 4** | **15.25** | What I would do now |
| | **All ten** | **23.5** | |

Against the main session's ranking: I agree that new notes come first among the tasks. I would
not pair them with copy per part; the run's switch covers most of it, and "Put in…" is worth
more. I agree that cutting by topic is second in worth, but it costs nothing more once new notes
are built, so it is not a piece of its own.

---

## 10. Questions for you

Each has my recommendation in italics.

1. **The history's mockups (2.6).** Is the button inside the box, at its right end, where you
   want it? *Yes. It is where a list's arrow is on Windows, and it moves nothing else.*
2. **A switch to keep no history.** Settings › AI tasks could have "Remember the instructions I
   send", on by default. *No switch. Forget on the list and in Settings is enough, and the find
   box has none. Half a day if you want it.*
3. **Twenty to a task.** Enough? *Yes. It is the find box's number. More makes a list nobody
   reads.*
4. **Should the editor's own "AI: Rewrite with instruction…" box share Edit each's list?** *Not
   in the first cut. It is the same kind of instruction, so it would be natural, and half a day
   later.*
5. **Do new notes go in (section 3)?** The app is feature complete, and this lets a run make
   files. *Yes. You asked, and the contract is the safe one.*
6. **A dump of more than 200 bullets.** An answer keeps 200 parts; the rest stay for a second
   run. *Keep 200 until a real dump hits it. Raising it is a number in the toolkit, but a card of
   500 rows is its own problem.*
7. **A new note unticked: where do its lines go?** *They stay in the source. Say if you would
   rather they went to a note named "unsorted".*
8. **One real run, and one request ahead.** N6 runs once on a copy of your wiki dump, with your
   connection. And item 8 of the list spends a request that a stopped run wastes. *Yes to the
   run. Item 8 only if waiting between reviews bothers you.*
9. **A name that is taken.** Refuse, or make `gardening-2.md`? *Refuse, and say so on the row.*
10. **The examples (4.6, 1).** Shown where a task has no saved prompt, never stored. Do you want
    them? *Yes.*
11. **The Settings bug before or after new notes?** *Before, if it turns out to be a day. I did
    not look into it, so the first hour is finding out.*
12. **Anything in D-309's "not built" that you want anyway?** *I would leave all of it.*
