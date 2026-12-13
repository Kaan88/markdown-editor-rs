//! File its parts: the checked plan, its review rows, and the selected file's comparison.
//! All access to the toolkit's filing plan (including the temporary demo) stays here.

use crate::hunks_ui;
pub use crate::task_ui::parts_state::{PartsInput as Files, Snapshot as File};
use mdedit_core::hunks::Hunks;
use mdshared_app::parts::{
    self, Check, HeadingFault, NewCheck, NewNoteEdit, NoteEdit, PlacedParts, Plan, ProofError,
    PutFault, Renamed, Target, TitleFault,
};
use mdshared_ui::gfx::Rect;
use mdshared_ui::menu::{Item, MarkedItem, Menu};
use mdshared_ui::press::Armed;
use mdshared_ui::scrollarea::ScrollArea;
use mdshared_ui::textfield::{EditLabels, FieldArea, FieldInput, TextField};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileId {
    Note(usize),
    /// A new note the AI proposed, by its row in `Plan::new_notes`.
    New(usize),
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowId {
    File(FileId),
    Heading(usize),
    /// A new note's own row: its file name, its title line and its tick.
    NewNote(usize),
    Part(usize),
    Stays,
}

pub struct Row {
    pub id: RowId,
    pub title: String,
    pub detail: String,
    pub check: Option<(bool, bool)>, // ticked, enabled
    pub indent: bool,
    /// A new note's row only: what it will be ("NEW NOTE · +7 lines"), or empty.
    pub side: String,
    /// A new note's row only: why it is not made (a name the folder has), or empty.
    pub refusal: String,
    /// A part of a new note that will not be made: drawn dim, its lines stay in the source.
    pub dim: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Row(RowId),
    Tick(RowId),
    Rename(usize),
    RenameNote(usize),
    UntickHeadings,
    UntickNewNotes,
    ListBar,
    Diff(hunks_ui::Hit),
    Changes,
    Parts,
    Step(bool),
    Back,
    Discard,
    Apply,
    Undo,
    CloseReport,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Written,
    Kept,
    Failed,
}

pub struct ReportRow {
    pub name: String,
    pub status: Status,
    pub detail: String,
}

pub struct Report {
    pub title: String,
    pub warning: String,
    pub rows: Vec<ReportRow>,
    pub run: PathBuf,
    pub undo_refusal: Option<String>,
}

/// What a field on a row of the list names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renaming {
    /// A new heading's words (F2 on its row); `Rename::id` is its row in `Plan::headings`.
    Heading,
    /// A new note's title (F2 on its row); `Rename::id` is its row in `Plan::new_notes`.
    NewNote,
    /// "Put in…", "New note…": the title of a new note for the part `Rename::id`, on its row.
    PutNamed,
}

pub struct Rename {
    pub id: usize,
    pub kind: Renaming,
    pub hashes: String,
    pub field: TextField,
    pub input: FieldInput,
    pub area: Option<FieldArea>,
}

/// A line of a part's row menu, or of its list of places (DESIGN 94's shape: "Put in…" opens the
/// list in the menu's place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartAct {
    Keep,
    /// "Put in…": the list of places follows.
    PutIn,
    /// Tick the part, or untick it.
    Tick,
    /// A sent note of the list.
    Note(usize),
    /// A new note of the list, by its row in `Plan::new_notes`.
    New(usize),
    /// "New note…": a title field opens on the part's row.
    Named,
}

/// A part's row menu, or its list of places.
pub struct PartMenu {
    pub menu: Menu<PartAct>,
    pub pressed: Armed<PartAct>,
    pub part: usize,
    /// Where the row menu was opened: the list of places opens there too, whether or not the
    /// menu has been drawn (placed) since.
    pub at: (f32, f32),
    places: Vec<PartAct>,
}

#[derive(Clone, Default)]
struct Summary {
    lines: usize,
    headings: usize,
    placed: Option<PlacedParts>,
    /// A new note's first line is the app's title line, made from the AI's words.
    titled: bool,
}

fn receipt(summary: &Result<Summary, ProofError>) -> Option<&PlacedParts> {
    summary.as_ref().ok()?.placed.as_ref()
}

struct Comparison {
    hunks: Hunks,
    marked: Vec<usize>,
}

/// The card is kept (with all its choices) until its task drops it or supplies a new answer.
pub struct Review {
    pub(crate) plan: Plan,
    pub(crate) files: Files,
    pub(crate) sent: Option<mdshared_app::runs::Sent>,
    notes: Vec<Result<Summary, ProofError>>,
    /// Each new-note row's proved preview: `None` for a row a rename retired.
    new_notes: Vec<Option<Result<Summary, ProofError>>>,
    source: Result<Option<String>, ProofError>,
    comparison: Option<Comparison>,
    pub owner: Option<u64>,
    pub shown: bool,
    pub selected: RowId,
    pub file: FileId,
    pub rows: Vec<Row>,
    pub rows_epoch: u64,
    pub list: ScrollArea,
    pub row_edges: Vec<f32>,
    pub layout_key: Option<(u32, u32, u64)>,
    pub reveal: bool,
    pub list_area: Rect,
    pub narrow: bool,
    pub changes: bool,
    pub diff: hunks_ui::ListState,
    pub hits: Vec<(Hit, Rect)>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub rename: Option<Rename>,
    /// A part's row menu or list of places, drawn last over the card.
    pub menu: Option<PartMenu>,
    pub notice: Option<&'static str>,
    pub write_error: Option<String>,
    pub report: Option<Report>,
    pub tick: u64,
    /// The library file of the row the task window was opened from, when it was: the new
    /// notes are listed there (review of #51, 14).
    pub group: Option<PathBuf>,
    #[cfg(test)]
    composed_notes: std::cell::RefCell<Vec<usize>>,
}

impl Review {
    pub fn new(plan: Plan, mut files: Files, owner: Option<u64>) -> Self {
        // `parts::parse` keeps only this prefix; an unsent snapshot has no proof to run.
        files.notes.truncate(parts::MAX_NOTES);
        let len = files.notes.len();
        let new_len = plan.new_notes().map(|(i, _)| i + 1).max().unwrap_or(0);
        let file = plan
            .parts()
            .iter()
            .find_map(|p| p.note)
            .map(FileId::Note)
            .or_else(|| plan.new_notes().next().map(|(i, _)| FileId::New(i)))
            .unwrap_or(FileId::Source);
        let selected = match file {
            FileId::New(i) => RowId::NewNote(i),
            _ => plan
                .headings()
                .find(|(_, h)| FileId::Note(h.note) == file)
                .map_or(RowId::File(file), |(id, _)| RowId::Heading(id)),
        };
        let mut review = Self {
            plan,
            files,
            sent: None,
            owner,
            shown: true,
            selected,
            file,
            notes: vec![Ok(Summary::default()); len],
            new_notes: vec![None; new_len],
            source: Ok(None),
            comparison: None,
            rows: Vec::new(),
            rows_epoch: 0,
            list: ScrollArea::new(),
            row_edges: Vec::new(),
            layout_key: None,
            reveal: true,
            list_area: Rect::default(),
            narrow: false,
            changes: false,
            diff: hunks_ui::ListState::default(),
            hits: Vec::new(),
            hover: None,
            pressed: None,
            rename: None,
            menu: None,
            notice: None,
            write_error: None,
            report: None,
            tick: 0,
            group: None,
            #[cfg(test)]
            composed_notes: Default::default(),
        };
        review.refresh_new(0..new_len);
        review.refresh_previews(0..len, true);
        review.build_rows();
        review
    }

    pub fn name(&self, id: FileId) -> &str {
        match id {
            FileId::Note(i) => self.files.notes.get(i).map_or("Note", |f| f.name.as_str()),
            FileId::New(i) => self
                .plan
                .new_notes()
                .find_map(|(k, n)| (k == i).then_some(n.file_name.as_str()))
                .unwrap_or("New note"),
            FileId::Source => &self.files.source.name,
        }
    }

    /// Who wrote the title of the new note at `row`, as its row says beside it.
    pub fn title_by(&self, row: usize) -> &'static str {
        if self.new_note(row).is_some_and(|n| n.by_hand()) {
            "your title"
        } else {
            "the AI's title"
        }
    }

    /// The new note at `row`, while the plan has it.
    pub fn new_note(&self, row: usize) -> Option<&parts::NewNote> {
        self.plan
            .new_notes()
            .find_map(|(k, n)| (k == row).then_some(n))
    }

    /// How many of the new notes that will be made were proposed by the AI, whose titles are
    /// marked NEW, not named here ("Put in…", "New note…").
    pub fn ai_titles_made(&self) -> usize {
        self.new_notes
            .iter()
            .enumerate()
            .filter(|(k, r)| {
                r.as_ref()
                    .is_some_and(|r| r.as_ref().is_ok_and(|s| s.placed.is_some()))
                    && self.new_note(*k).is_some_and(|n| !n.by_hand())
            })
            .count()
    }

    /// How many new notes the plan proposes, and how many of them will be made with these ticks.
    pub fn new_note_counts(&self) -> (usize, usize) {
        let made = self
            .new_notes
            .iter()
            .flatten()
            .filter(|r| r.as_ref().is_ok_and(|s| s.placed.is_some()))
            .count();
        (self.plan.new_notes().count(), made)
    }

    fn compose_new(&self, row: usize) -> Result<Option<NewNoteEdit>, ProofError> {
        self.plan.compose_new_note(row)
    }

    /// Prove the new notes at `rows` again; whether a receipt changed, so the source must be
    /// composed again. A row a rename retired loses its preview.
    fn refresh_new(&mut self, rows: impl IntoIterator<Item = usize>) -> bool {
        let mut source_dirty = false;
        for i in rows {
            if i >= self.new_notes.len() {
                continue;
            }
            let summary = if self.new_note(i).is_some() {
                let edit = self.compose_new(i);
                let summary = edit.as_ref().map_err(|&err| err).map(|edit| {
                    edit.as_ref().map_or(Summary::default(), |e| Summary {
                        lines: line_count(&e.text),
                        headings: 0,
                        placed: Some(e.placed.clone()),
                        titled: e.title_added,
                    })
                });
                if self.file == FileId::New(i) {
                    // A title the owner typed ("Put in…", "New note…") is not the AI's words.
                    let ai_title = self.new_note(i).is_some_and(|n| !n.by_hand());
                    let preview = edit.ok().flatten();
                    let text = preview.as_ref().map(|e| e.text.as_str());
                    let marks: &[usize] =
                        if ai_title && preview.as_ref().is_some_and(|e| e.title_added) {
                            &[1]
                        } else {
                            &[]
                        };
                    update_comparison(&mut self.comparison, "", text, marks);
                    self.clamp_change();
                }
                Some(summary)
            } else {
                None
            };
            let old = self.new_notes[i].as_ref();
            source_dirty |= old.map(Result::is_ok) != summary.as_ref().map(Result::is_ok)
                || old.and_then(receipt) != summary.as_ref().and_then(receipt);
            self.new_notes[i] = summary;
        }
        source_dirty
    }

    fn all_new_rows(&self) -> std::ops::Range<usize> {
        0..self.new_notes.len()
    }

    fn compose_note(&self, i: usize) -> Result<Option<NoteEdit>, ProofError> {
        // Both toolkit composers prove the result internally before returning it. Do not run
        // the proofs a second time on a tick. The writer composes the source from the receipts
        // of the notes it actually wrote (and rechecks each file), not from these previews.
        #[cfg(test)]
        self.composed_notes.borrow_mut().push(i);
        self.plan.compose_note(i)
    }

    #[cfg(test)]
    pub fn take_composed_notes(&self) -> Vec<usize> {
        self.composed_notes.take()
    }

    /// Cache proof status and counts for each changed destination, not a copy of every
    /// proposed note. Reuse the selected note's just-proved text for its comparison.
    fn refresh_previews(&mut self, notes: impl IntoIterator<Item = usize>, mut source_dirty: bool) {
        for i in notes {
            let Some(old) = self.files.notes.get(i) else {
                continue;
            };
            let edit = self.compose_note(i);
            let summary = edit
                .as_ref()
                .map(|edit| {
                    edit.as_ref().map_or(Summary::default(), |e| Summary {
                        lines: line_count(&e.text).saturating_sub(line_count(&old.text)),
                        headings: e.heading_lines.len(),
                        placed: Some(e.placed.clone()),
                        titled: false,
                    })
                })
                .map_err(|&err| err);
            source_dirty |= self.notes[i].is_ok() != summary.is_ok()
                || receipt(&self.notes[i]) != receipt(&summary);
            self.notes[i] = summary;
            if self.file == FileId::Note(i) {
                let preview = edit.ok().flatten();
                let text = preview.as_ref().map(|e| e.text.as_str());
                let marks = preview
                    .as_ref()
                    .map_or(&[][..], |e| e.heading_lines.as_slice());
                update_comparison(&mut self.comparison, &old.text, text, marks);
                self.clamp_change();
            }
        }
        if source_dirty {
            self.refresh_source();
            if self.file == FileId::Source {
                self.refresh_comparison(true);
            }
        }
    }

    pub fn toggle_keep(&mut self, id: RowId) {
        let RowId::Part(i) = id else { return };
        let Some(part) = self.plan.parts().get(i) else {
            return;
        };
        if self.plan.set_part_kept(i, !part.keep_in_source()) {
            if self.files.take {
                self.refresh_previews([], true);
            }
            self.build_rows();
        }
    }

    pub fn set_take(&mut self, take: bool) {
        if self.files.take != take {
            self.files.take = take;
            self.refresh_previews([], true);
            self.build_rows();
        }
    }

    fn refresh_source(&mut self) {
        let written: Vec<_> = self
            .notes
            .iter()
            .chain(self.new_notes.iter().flatten())
            .filter_map(|r| receipt(r).cloned())
            .collect();
        self.source = self.plan.compose_source(self.files.take, &written);
    }

    fn refresh_comparison(&mut self, keep_place: bool) {
        if !keep_place {
            self.comparison = None;
            self.diff = hunks_ui::ListState::default();
        }
        if let FileId::New(i) = self.file {
            self.refresh_new([i]);
            return;
        }
        let old;
        let preview;
        let (text, marks) = match self.file {
            FileId::New(_) => return,
            FileId::Note(i) => {
                old = self.files.notes.get(i);
                preview = self.compose_note(i).ok().flatten();
                (
                    preview.as_ref().map(|e| e.text.as_str()),
                    preview
                        .as_ref()
                        .map_or(&[][..], |e| e.heading_lines.as_slice()),
                )
            }
            FileId::Source => {
                old = Some(&self.files.source);
                (
                    self.source.as_ref().ok().and_then(Option::as_deref),
                    &[][..],
                )
            }
        };
        if let Some(old) = old {
            update_comparison(&mut self.comparison, &old.text, text, marks);
            self.clamp_change();
        }
    }

    fn clamp_change(&mut self) {
        self.diff.current = self.diff.current.min(self.change_count().saturating_sub(1));
    }

    pub fn comparison(&self) -> Option<(&Hunks, &[usize])> {
        self.comparison
            .as_ref()
            .map(|c| (&c.hunks, c.marked.as_slice()))
    }

    pub fn change_count(&self) -> usize {
        self.comparison().map_or(0, |(h, _)| h.len())
    }

    pub fn proof_failed(&self) -> bool {
        self.source.is_err()
            || self.notes.iter().any(Result::is_err)
            || self.new_notes.iter().flatten().any(Result::is_err)
    }

    pub fn preview_message(&self) -> &str {
        match self.file {
            FileId::Source if !self.files.take => "The source stays whole.",
            FileId::Source if self.source.is_err() => "The source did not pass its check.",
            FileId::Note(i) if self.notes.get(i).is_some_and(Result::is_err) => {
                "This note did not pass its check."
            }
            FileId::New(i)
                if self
                    .new_notes
                    .get(i)
                    .is_some_and(|r| r.as_ref().is_some_and(Result::is_err)) =>
            {
                "This new note did not pass its check."
            }
            FileId::New(i) => match self.new_note(i) {
                Some(n) if n.taken => {
                    "Not made: a file of this name is in the folder. F2 renames it."
                }
                Some(n) if !n.ticked => {
                    "Not made: the new note is unticked, so its lines stay in the source."
                }
                Some(_) => "Not made: none of its parts is ticked.",
                None => "No changes with these ticks.",
            },
            FileId::Note(i)
                if self
                    .plan
                    .parts()
                    .iter()
                    .any(|p| p.note == Some(i) && p.ticked) =>
            {
                "The ticked lines are already in this note."
            }
            _ => "No changes with these ticks.",
        }
    }

    pub fn totals(&self) -> (usize, usize, usize) {
        (
            self.plan.parts().len(),
            self.plan.parts().iter().filter(|p| p.ticked).count(),
            self.notes
                .iter()
                .filter_map(|r| r.as_ref().ok())
                .map(|s| s.headings)
                .sum(),
        )
    }

    /// The parts the run files, as its report counts them: each part that leaves the source if
    /// every write succeeds (ticked, and going to a sent note or to a new note that is ticked
    /// and free: `Plan::part_moves`), but under "Leave it whole" not one whose note already holds
    /// its lines, which is not written (review of #51, 18). Apply says this number.
    pub fn filing(&self) -> usize {
        let parts = self.plan.parts();
        (0..parts.len())
            .filter(|&i| self.plan.part_moves(i))
            .filter(|&i| match parts[i].note {
                Some(n) if !self.files.take || parts[i].keep_in_source() => self
                    .notes
                    .get(n)
                    .is_some_and(|r| r.as_ref().is_ok_and(|s| s.lines != 0)),
                _ => true,
            })
            .count()
    }

    /// Ticked parts that stay in the source because their new note is unticked or its name
    /// is taken.
    pub fn held_for_new_notes(&self) -> usize {
        let parts = self.plan.parts();
        (0..parts.len())
            .filter(|&i| {
                parts[i].ticked && parts[i].new_note().is_some() && !self.plan.part_moves(i)
            })
            .count()
    }

    pub fn apply_label(&self) -> Option<String> {
        let filing = self.filing();
        (filing > 0 && !self.proof_failed())
            .then(|| format!("File {filing} {}", plural(filing, "part", "parts")))
    }

    /// The footer's sentence under the counts, and whether it is a warning (the accent).
    pub fn footer_note(&self) -> (&'static str, bool) {
        let (_, ticked, headings) = self.totals();
        let marked = self.ai_titles_made();
        if let Some(notice) = self.notice {
            (notice, true)
        } else if self.proof_failed() {
            (
                "The proposed text did not pass its check. Nothing was written.",
                true,
            )
        } else if ticked > 0 && self.apply_label().is_none() && self.held_for_new_notes() > 0 {
            (
                "The ticked lines stay in the source: their new notes are unticked or taken.",
                false,
            )
        } else if ticked > 0 && self.apply_label().is_none() {
            (
                "The ticked lines are already filed and the source stays whole.",
                false,
            )
        } else if marked > 0 && headings > 0 {
            (
                "The added text is yours, except the headings and titles marked NEW.",
                false,
            )
        } else if marked > 0 {
            (
                "The added text is yours, except the titles marked NEW.",
                false,
            )
        } else if headings > 0 {
            (
                "The added text is yours, except the headings marked NEW.",
                false,
            )
        } else if ticked > 0 {
            ("The added text comes from the source.", false)
        } else {
            ("Tick a part to see what will change.", false)
        }
    }

    pub fn heading_count(&self) -> usize {
        self.plan.headings().count()
    }

    pub fn note_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.id, RowId::File(FileId::Note(_))))
            .count()
    }

    pub fn list_notice(&self) -> Option<String> {
        let c = self.plan.counts();
        let dropped = c.over + c.invalid_range + c.empty_range;
        let headings = self.heading_count();
        let parts = self.plan.parts();
        let mut text = Vec::new();
        if parts.is_empty() {
            text.push(format!(
                "Nothing to file: the AI placed no line of {}.",
                self.name(FileId::Source)
            ));
        }
        if parts.iter().filter(|p| p.heading.is_some()).count() > parts.len() / 2 {
            text.push(format!(
                "The AI proposed {headings} new {} for {} parts.",
                plural(headings, "heading", "headings"),
                parts.len()
            ));
        }
        // What the AI proposed: a note named here, and a part put by hand, are not.
        let new_notes = self.plan.new_notes().filter(|(_, n)| !n.by_hand()).count();
        if new_notes > 0
            && parts
                .iter()
                .filter(|p| p.new_note().is_some() && !p.by_hand())
                .count()
                > parts.len() / 2
        {
            text.push(format!(
                "The AI proposed {new_notes} new {} for {} parts.",
                plural(new_notes, "note", "notes"),
                parts.len()
            ));
        }
        let over = parts
            .iter()
            .filter(|p| p.new_checks().contains(&NewCheck::Limit))
            .count();
        if over > 0 {
            text.push(format!(
                "The answer went past the limit of {} new notes: {over} {} in the source.",
                parts::MAX_NEW_NOTES,
                plural(over, "part stays", "parts stay"),
            ));
        }
        if dropped > 0 {
            text.push(format!(
                "{dropped} {} left out.",
                plural(dropped, "answer entry was", "answer entries were")
            ));
        }
        if c.over_headings > 0 {
            text.push(format!("{} beyond the heading limit.", c.over_headings));
        }
        (!text.is_empty()).then(|| text.join(" "))
    }

    fn place(&self, note: usize, under: Option<usize>, fallback: bool) -> String {
        let Some(line) = under else {
            return "at the end of the note".into();
        };
        let title = self
            .files
            .notes
            .get(note)
            .and_then(|n| logical_lines(&n.text).nth(line.saturating_sub(1)))
            .map(|s| s.trim().trim_matches('#').trim())
            .filter(|s| !s.is_empty());
        title.map_or_else(
            || format!("under the heading at line {line}"),
            |s| {
                let s: String = s.chars().take(110).collect();
                if fallback {
                    format!("at the end of “{s}”")
                } else {
                    format!("under “{s}”")
                }
            },
        )
    }

    fn part_row(&self, i: usize) -> Row {
        let part = &self.plan.parts()[i];
        let heading = part.heading.and_then(|id| {
            self.plan
                .headings()
                .find_map(|(k, h)| (k == id).then_some(h))
        });
        let duplicate = part.checks.contains(&Check::AlreadyThere);
        let new_note = part.new_note().and_then(|k| Some((k, self.new_note(k)?)));
        let place = match (part.note, heading) {
            (None, _) if let Some((k, n)) = new_note => {
                if n.ticked && !n.taken {
                    format!("into {}", self.name(FileId::New(k)))
                } else {
                    "stays in the source".into()
                }
            }
            (Some(n), _) if duplicate => {
                if self.files.take && !part.keep_in_source() {
                    format!(
                        "already in {}: only taken out of the source",
                        self.name(FileId::Note(n))
                    )
                } else {
                    format!("already in {}: nothing to add", self.name(FileId::Note(n)))
                }
            }
            (_, Some(h)) if h.ticked => format!("under “{}”", h.words),
            (Some(n), _) => self.place(n, part.under, heading.is_some()),
            _ => "stays in the source".into(),
        };
        let keep = if part.keep_in_source() {
            " · Keep in source"
        } else {
            ""
        };
        let mut details: Vec<String> = part
            .checks
            .iter()
            .filter(|check| !(part.by_hand() && **check == Check::NotSure))
            .filter_map(check_text)
            .collect();
        details.extend(part.new_checks().iter().map(new_check_text));
        if part.by_hand() {
            // The answer's confidence and reason were about the place it chose.
            details.push("put here by you".into());
        } else if let Some(c) = part.confidence {
            details.push(format!("{:.0}% confidence", c * 100.0));
        } else if !part.checks.contains(&Check::NotSure)
            && (part.note.is_some() || new_note.is_some())
        {
            details.push("no confidence given".into());
        }
        if !part.why.is_empty() && !part.by_hand() {
            details.push(format!("“{}”", part.why));
        }
        Row {
            id: RowId::Part(i),
            title: format!("{} · {place}{keep}", lines(&part.range)),
            detail: details.join(" · "),
            check: Some((part.ticked, part.can_tick())),
            indent: heading.is_some() || new_note.is_some(),
            dim: new_note.is_some_and(|(_, n)| !n.ticked || n.taken),
            side: String::new(),
            refusal: String::new(),
        }
    }

    /// A new note's row: its file name, then its title line as it will be written.
    fn new_note_row(&self, k: usize, n: &parts::NewNote) -> Row {
        let summary = match self.new_notes.get(k).and_then(Option::as_ref) {
            Some(Err(_)) => "Check failed".to_string(),
            Some(Ok(s)) if s.placed.is_some() => {
                format!(
                    "NEW NOTE · +{} {}",
                    s.lines,
                    plural(s.lines, "line", "lines")
                )
            }
            _ => "NEW NOTE · not made".into(),
        };
        let titled = self
            .new_notes
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|r| r.as_ref().ok())
            .is_none_or(|s| s.placed.is_none() || s.titled);
        Row {
            id: RowId::NewNote(k),
            title: n.file_name.clone(),
            detail: if titled {
                n.line()
            } else {
                "Its first line is its title".into()
            },
            check: Some((n.ticked, !n.taken)),
            indent: false,
            side: summary,
            dim: false,
            refusal: if n.taken {
                format!(
                    "Not made: there is a {} in the folder. F2 renames it, or add that note and ask again.",
                    n.file_name
                )
            } else {
                String::new()
            },
        }
    }

    fn build_rows(&mut self) {
        let mut rows = Vec::new();
        let parts = self.plan.parts();
        for i in 0..self.files.notes.len() {
            let ids: Vec<_> = parts
                .iter()
                .enumerate()
                .filter_map(|(id, p)| (p.note == Some(i)).then_some(id))
                .collect();
            if ids.is_empty() {
                continue;
            }
            let file = FileId::Note(i);
            let summary = self.notes[i].as_ref().map_or_else(
                |_| "Check failed".into(),
                |s| format!("+{} {}", s.lines, plural(s.lines, "line", "lines")),
            );
            rows.push(Row::file(file, self.name(file), summary));
            let mut shown = Vec::new();
            for id in ids.iter().copied() {
                if let Some(h) = parts[id].heading {
                    if shown.contains(&h) {
                        continue;
                    }
                    shown.push(h);
                    if let Some((_, heading)) = self.plan.headings().find(|(key, _)| *key == h) {
                        rows.push(Row {
                            id: RowId::Heading(h),
                            title: heading.line(),
                            detail: "NEW · the AI's words".into(),
                            check: Some((heading.ticked, true)),
                            indent: false,
                            side: String::new(),
                            dim: false,
                            refusal: String::new(),
                        });
                    }
                    rows.extend(
                        ids.iter()
                            .copied()
                            .filter(|&k| parts[k].heading == Some(h))
                            .map(|k| self.part_row(k)),
                    );
                } else {
                    rows.push(self.part_row(id));
                }
            }
        }
        let new_rows: Vec<(usize, Row)> = self
            .plan
            .new_notes()
            .map(|(k, n)| (k, self.new_note_row(k, n)))
            .collect();
        for (k, row) in new_rows {
            let ids: Vec<_> = parts
                .iter()
                .enumerate()
                .filter_map(|(id, p)| (p.note.is_none() && p.new_note() == Some(k)).then_some(id))
                .collect();
            if ids.is_empty() {
                continue;
            }
            rows.push(row);
            rows.extend(ids.into_iter().map(|id| self.part_row(id)));
        }
        let source_summary = match &self.source {
            _ if !self.files.take => "Left whole".into(),
            Ok(text) => {
                let n = text.as_ref().map_or(0, |t| {
                    line_count(&self.files.source.text).saturating_sub(line_count(t))
                });
                format!("−{n} {}", plural(n, "line", "lines"))
            }
            Err(_) => "Check failed".into(),
        };
        rows.push(Row::file(
            FileId::Source,
            self.name(FileId::Source),
            source_summary,
        ));
        let stays = self.plan.stays();
        let stays_text = if stays.is_empty() {
            "No lines left unfiled.".into()
        } else {
            format!(
                "Lines {}",
                stays.iter().map(range_text).collect::<Vec<_>>().join(", ")
            )
        };
        rows.push(Row {
            id: RowId::Stays,
            title: format!("STAYS IN {}", self.name(FileId::Source)),
            detail: stays_text,
            check: None,
            indent: false,
            side: String::new(),
            dim: false,
            refusal: String::new(),
        });
        rows.extend(
            parts
                .iter()
                .enumerate()
                .filter_map(|(i, p)| (p.note.is_none() && p.new_note().is_none()).then_some(i))
                .map(|i| self.part_row(i)),
        );
        self.rows = rows;
        self.rows_epoch = self.rows_epoch.wrapping_add(1);
        self.hits.clear();
        self.row_edges.clear();
        self.pressed = None;
        self.hover = None;
    }

    pub fn pick(&mut self, id: RowId) {
        let file = match id {
            RowId::File(file) => Some(file),
            RowId::Stays => Some(FileId::Source),
            RowId::Part(i) => self.plan.parts().get(i).map(|p| {
                p.note
                    .map(FileId::Note)
                    .or(p.new_note().map(FileId::New))
                    .unwrap_or(FileId::Source)
            }),
            RowId::NewNote(k) => Some(FileId::New(k)),
            RowId::Heading(i) => self
                .plan
                .headings()
                .find_map(|(k, h)| (i == k).then_some(FileId::Note(h.note))),
        };
        self.selected = id;
        self.reveal = true;
        if let Some(file) = file.filter(|f| *f != self.file) {
            self.file = file;
            self.refresh_comparison(false);
        }
    }

    pub fn move_row(&mut self, backwards: bool) {
        let i = self
            .rows
            .iter()
            .position(|r| r.id == self.selected)
            .unwrap_or(0);
        let next = if backwards {
            i.saturating_sub(1)
        } else {
            i + 1
        };
        if let Some(r) = self.rows.get(next) {
            self.pick(r.id);
        }
    }

    pub fn toggle(&mut self, id: RowId) {
        self.toggle_row(id, false);
    }

    /// A mouse tick also selects its destination, but builds only the post-tick preview.
    pub fn pick_and_toggle(&mut self, id: RowId) {
        self.toggle_row(id, true);
    }

    fn toggle_row(&mut self, id: RowId, pick: bool) {
        let new_row = match id {
            RowId::NewNote(k) => {
                let Some(on) = self.new_note(k).map(|n| n.ticked) else {
                    return;
                };
                if !self.plan.set_new_note_ticked(k, !on) {
                    return;
                }
                Some(k)
            }
            RowId::Part(i) => self.plan.parts().get(i).and_then(|p| p.new_note()),
            _ => None,
        };
        if let Some(k) = new_row {
            if let RowId::Part(i) = id {
                let Some(p) = self.plan.parts().get(i) else {
                    return;
                };
                if !self.plan.set_part_ticked(i, !p.ticked) {
                    return;
                }
            }
            if pick {
                self.selected = id;
                self.reveal = true;
                if self.file != FileId::New(k) {
                    self.file = FileId::New(k);
                    self.comparison = None;
                    self.diff = hunks_ui::ListState::default();
                }
            }
            let dirty = self.refresh_new([k]);
            self.refresh_previews([], dirty);
            self.notice = None;
            self.write_error = None;
            self.build_rows();
            return;
        }
        let note = match id {
            RowId::Part(i) => {
                let Some(p) = self.plan.parts().get(i) else {
                    return;
                };
                let note = p.note;
                if !self.plan.set_part_ticked(i, !p.ticked) {
                    return;
                }
                note
            }
            RowId::Heading(i) => {
                let Some((_, h)) = self.plan.headings().find(|(k, _)| *k == i) else {
                    return;
                };
                let (note, on) = (h.note, h.ticked);
                if !self.plan.set_heading_ticked(i, !on) {
                    return;
                }
                Some(note)
            }
            _ => return,
        };
        if pick && let Some(i) = note {
            self.selected = id;
            self.reveal = true;
            if self.file != FileId::Note(i) {
                self.file = FileId::Note(i);
                self.comparison = None;
                self.diff = hunks_ui::ListState::default();
            }
        }
        self.refresh_previews(note, matches!(id, RowId::Part(_)));
        self.notice = None;
        self.write_error = None;
        self.build_rows();
    }

    pub fn untick_headings(&mut self) {
        let headings: Vec<_> = self
            .plan
            .headings()
            .filter(|(_, h)| h.ticked)
            .map(|(i, h)| (i, h.note))
            .collect();
        let mut notes = Vec::new();
        for (i, note) in headings {
            self.plan.set_heading_ticked(i, false);
            notes.push(note);
        }
        notes.sort_unstable();
        notes.dedup();
        if !notes.is_empty() {
            self.write_error = None;
            self.refresh_previews(notes, false);
            self.build_rows();
        }
    }

    /// "Untick the new notes": none is made, and their lines stay in the source (D-308).
    pub fn untick_new_notes(&mut self) {
        if self.plan.new_notes().all(|(_, n)| !n.ticked) {
            return;
        }
        self.plan.untick_new_notes();
        self.write_error = None;
        let dirty = self.refresh_new(self.all_new_rows());
        self.refresh_previews([], dirty);
        self.build_rows();
    }

    /// F2 on a new note's row: its title's words in a field, the file name following them.
    pub fn start_rename_new(&mut self, row: usize) {
        let Some(n) = self.new_note(row) else {
            return;
        };
        let mut field = TextField::new();
        field.set_text(&n.words);
        field.select_all();
        self.cancel_rename();
        self.rename = Some(Rename {
            id: row,
            kind: Renaming::NewNote,
            field,
            hashes: "#".into(),
            area: None,
            input: FieldInput::new().labels(EditLabels::new("Cut", "Copy", "Paste", "Select all")),
        });
        self.changes = false;
        self.pick(RowId::NewNote(row));
    }

    fn commit_rename_new(&mut self, row: usize, words: &str) {
        match self.plan.rename_new_note(row, words) {
            Ok(to) => {
                self.rename = None;
                self.notice = None;
                self.write_error = None;
                // A merge or a sent note's name retires the row: every preview is proved again.
                let dirty = self.refresh_new(self.all_new_rows());
                let (notes, next) = match to {
                    Renamed::Row(k) => (None, RowId::NewNote(k)),
                    Renamed::Note(i) => (Some(i), RowId::File(FileId::Note(i))),
                };
                self.refresh_previews(notes, dirty || notes.is_some());
                self.build_rows();
                let file = match next {
                    RowId::NewNote(k) => FileId::New(k),
                    RowId::File(f) => f,
                    _ => self.file,
                };
                self.file = file;
                self.refresh_comparison(false);
                self.pick(next);
            }
            Err(fault) => self.notice = Some(title_fault(fault)),
        }
    }

    pub fn start_rename(&mut self, id: usize) {
        let Some((_, h)) = self.plan.headings().find(|(i, _)| *i == id) else {
            return;
        };
        let mut field = TextField::new();
        field.set_text(&h.words);
        field.select_all();
        let hashes = "#".repeat(h.level.into());
        self.cancel_rename();
        self.rename = Some(Rename {
            id,
            kind: Renaming::Heading,
            field,
            hashes,
            area: None,
            input: FieldInput::new().labels(EditLabels::new("Cut", "Copy", "Paste", "Select all")),
        });
        self.changes = false;
        self.pick(RowId::Heading(id));
    }

    pub fn commit_rename(&mut self) {
        let Some(edit) = &self.rename else { return };
        match edit.kind {
            Renaming::NewNote => {
                let (row, words) = (edit.id, edit.field.text().to_string());
                self.commit_rename_new(row, &words);
                return;
            }
            Renaming::PutNamed => {
                let (part, words) = (edit.id, edit.field.text().to_string());
                if let Err(fault) = self.put(part, Target::Named(&words)) {
                    self.notice = Some(put_fault(fault));
                }
                return;
            }
            Renaming::Heading => {}
        }
        match self.plan.rename_heading(edit.id, edit.field.text()) {
            Ok(still) => {
                self.rename = None;
                self.notice = None;
                self.write_error = None;
                let note = match self.file {
                    FileId::Note(i) => Some(i),
                    FileId::New(_) | FileId::Source => None,
                };
                // A new place can make a part unsafe, changing its tick.
                self.refresh_previews(note, true);
                self.build_rows();
                self.pick(still.map_or(RowId::File(self.file), RowId::Heading));
            }
            Err(fault) => self.notice = Some(heading_fault(fault)),
        }
    }

    pub fn cancel_rename(&mut self) {
        // The title field of "New note…" made its part's row taller: lay the list out again.
        if self
            .rename
            .take()
            .is_some_and(|e| e.kind == Renaming::PutNamed)
        {
            self.rows_epoch = self.rows_epoch.wrapping_add(1);
        }
        self.notice = None;
    }

    /// A part's row menu at `(x, y)`: "Put in…", which is there when the part has somewhere to
    /// go, and Tick or Untick (Space). From the keyboard its first line is lit.
    pub fn open_part_menu(&mut self, part: usize, x: f32, y: f32, keyboard: bool) {
        let Some(p) = self.plan.parts().get(part) else {
            return;
        };
        let tick = if p.ticked {
            Item::new(PartAct::Tick, "Untick")
        } else {
            Item::new(PartAct::Tick, "Tick").enabled(p.can_tick())
        }
        .hint("Space");
        let places = self.places(part);
        let put = Item::new(PartAct::PutIn, "Put in\u{2026}").enabled(!places.is_empty());
        let keep = Item::new(
            PartAct::Keep,
            if p.keep_in_source() {
                "Use the run’s source setting"
            } else {
                "Keep it in the source too"
            },
        )
        .hint("K")
        .enabled(p.can_tick());
        let mut menu = Menu::new(vec![put, tick, keep], x, y, false);
        if keyboard {
            menu.step(true);
        }
        self.let_go();
        self.cancel_rename();
        self.menu = Some(PartMenu {
            menu,
            pressed: Armed::new(),
            part,
            at: (x, y),
            places,
        });
    }

    /// Where the part `part` can be put, in the list's order: the sent notes but its own, the
    /// new notes but its own, then "New note…". A place the plan would refuse is left out.
    fn places(&self, part: usize) -> Vec<PartAct> {
        let Some(p) = self.plan.parts().get(part) else {
            return Vec::new();
        };
        let mut places: Vec<PartAct> = (0..self.files.notes.len())
            .filter(|&id| p.note != Some(id) && self.plan.can_put(part, Target::Note(id)).is_ok())
            .map(PartAct::Note)
            .collect();
        places.extend(
            self.plan
                .new_notes()
                .filter(|&(k, _)| {
                    p.new_note() != Some(k) && self.plan.can_put(part, Target::NewNote(k)).is_ok()
                })
                .map(|(k, _)| PartAct::New(k)),
        );
        if self.plan.can_name(part).is_ok() {
            places.push(PartAct::Named);
        }
        places
    }

    /// The row menu's "Put in…": the list of places opens where the menu was, headed NOTES and
    /// NEW NOTES, "New note…" last.
    fn open_places(&mut self, keyboard: bool) {
        let Some(m) = self.menu.take() else {
            return;
        };
        let places = m.places;
        if places.is_empty() {
            return;
        }
        let mut items: Vec<MarkedItem<PartAct>> = Vec::new();
        let heading = |items: &mut Vec<MarkedItem<PartAct>>, label: &str| {
            let mut row = Item::new(PartAct::PutIn, label);
            if !items.is_empty() {
                row = row.sep();
            }
            items.push(row.heading());
        };
        if places.iter().any(|a| matches!(a, PartAct::Note(_))) {
            heading(&mut items, "NOTES");
        }
        let paths: Vec<_> = self.files.notes.iter().map(|n| n.path.clone()).collect();
        let labels = mdshared_app::paths::tab_labels(&paths);
        for act in places.iter().filter(|a| matches!(a, PartAct::Note(_))) {
            if let PartAct::Note(id) = *act {
                items.push(Item::new(*act, &labels[id]).into());
            }
        }
        if places.iter().any(|a| matches!(a, PartAct::New(_))) {
            heading(&mut items, "NEW NOTES");
        }
        for act in places.iter().filter(|a| matches!(a, PartAct::New(_))) {
            if let PartAct::New(k) = *act {
                items.push(Item::new(*act, self.name(FileId::New(k))).into());
            }
        }
        if places.contains(&PartAct::Named) {
            let mut row = Item::new(PartAct::Named, "New note\u{2026}");
            if !items.is_empty() {
                row = row.sep();
            }
            items.push(row.into());
        }
        let mut menu = Menu::new_marked(items, m.at.0, m.at.1, false);
        if keyboard {
            menu.step(true);
        }
        self.menu = Some(PartMenu {
            menu,
            pressed: Armed::new(),
            part: m.part,
            at: m.at,
            places: Vec::new(),
        });
    }

    /// A line of the menu chosen: the list of places, the tick, a place, or the title field of
    /// "New note…". Returns whether that field opened.
    pub fn choose(&mut self, act: PartAct, keyboard: bool) -> bool {
        let Some(part) = self.menu.as_ref().map(|m| m.part) else {
            return false;
        };
        if act == PartAct::PutIn {
            self.open_places(keyboard);
            return false;
        }
        self.menu = None;
        let to = match act {
            PartAct::Tick => {
                self.toggle(RowId::Part(part));
                return false;
            }
            PartAct::Keep => {
                self.toggle_keep(RowId::Part(part));
                return false;
            }
            PartAct::Named => {
                self.start_put_named(part);
                return true;
            }
            PartAct::Note(id) => Target::Note(id),
            PartAct::New(k) => Target::NewNote(k),
            PartAct::PutIn => return false,
        };
        if let Err(fault) = self.put(part, to) {
            self.notice = Some(put_fault(fault));
        }
        false
    }

    /// "New note…": an empty title field on the part's row, wired as F2's.
    pub fn start_put_named(&mut self, part: usize) {
        if self.plan.parts().get(part).is_none() {
            return;
        }
        self.menu = None;
        self.rename = Some(Rename {
            id: part,
            kind: Renaming::PutNamed,
            field: TextField::new(),
            hashes: "#".into(),
            area: None,
            input: FieldInput::new().labels(EditLabels::new("Cut", "Copy", "Paste", "Select all")),
        });
        self.notice = None;
        self.changes = false;
        self.pick(RowId::Part(part));
        self.rows_epoch = self.rows_epoch.wrapping_add(1);
    }

    /// "Put in…": the part goes to `to`, ticked, as an edit of the plan the write reads; the
    /// right side then shows the note it went to, with it. A refusal changes nothing.
    pub fn put(&mut self, part: usize, to: Target<'_>) -> Result<(), PutFault> {
        let from = self.plan.parts().get(part).and_then(|p| p.note);
        let to = self.plan.put_part(part, to)?;
        self.menu = None;
        self.rename = None;
        self.notice = None;
        self.write_error = None;
        // A note named here is a row the card has not seen.
        let rows = self.plan.new_notes().map(|(k, _)| k + 1).max().unwrap_or(0);
        if rows > self.new_notes.len() {
            self.new_notes.resize(rows, None);
        }
        // A row its last part left is retired: every new note is proved again.
        let dirty = self.refresh_new(self.all_new_rows());
        let into = match to {
            Renamed::Note(i) => Some(i),
            Renamed::Row(_) => None,
        };
        let mut notes: Vec<usize> = from.into_iter().chain(into).collect();
        notes.dedup();
        self.refresh_previews(notes, dirty || from.is_some() || into.is_some());
        self.build_rows();
        // Selecting the part shows the note it went to.
        self.pick(RowId::Part(part));
        Ok(())
    }

    /// Where a row's menu opens from the keyboard: under the row, at its text, inside the list.
    pub fn row_menu_at(&self, id: RowId) -> Option<(f32, f32)> {
        let i = self.rows.iter().position(|r| r.id == id)?;
        let bottom = *self.row_edges.get(i + 1)?;
        let a = self.list_area;
        let y = a.y + bottom - self.list.offset().1 as f32;
        Some((a.x + 60.0, y.clamp(a.y, a.bottom())))
    }

    pub fn let_go(&mut self) {
        // A held bar lets go, with its repeat; the offset stays where it was dragged to.
        let _ = self.list.cancel();
        let _ = self.diff.bar.cancel();
        self.pressed = None;
        self.hover = None;
        self.menu = None;
        if let Some(edit) = &mut self.rename {
            edit.input.cancel();
            edit.field.set_preedit(None);
        }
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn step(&mut self, back: bool) {
        let len = self.change_count();
        if len > 0 {
            let from_list = self.narrow && !self.changes;
            self.changes = true;
            let i = if from_list && !back {
                self.diff.current
            } else if back {
                (self.diff.current + len - 1) % len
            } else {
                (self.diff.current + 1) % len
            };
            self.diff.go_to(i);
        }
    }

    pub fn hit(&self, at: (f32, f32)) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find_map(|(hit, r)| r.contains(at.0, at.1).then_some(*hit))
    }

    pub fn list_bar(&self) -> Option<(Rect, Rect)> {
        self.list.bars(self.list_area).0
    }

    pub fn diff_draw(&mut self) -> Option<(&Hunks, &[usize], &mut hunks_ui::ListState)> {
        self.comparison
            .as_ref()
            .map(|c| (&c.hunks, c.marked.as_slice(), &mut self.diff))
    }
}

/// The visible comparison has already been cleared if the selected file changed.
fn update_comparison(
    slot: &mut Option<Comparison>,
    old: &str,
    text: Option<&str>,
    marks: &[usize],
) {
    if let Some(text) = text.filter(|&text| text != old) {
        if let Some(c) = slot.as_mut().filter(|c| c.hunks.result() == text) {
            if c.marked != marks {
                c.marked.clear();
                c.marked.extend_from_slice(marks);
            }
            return;
        }
        *slot = Some(Comparison {
            hunks: Hunks::new(old, text),
            marked: marks.to_vec(),
        });
    } else {
        *slot = None;
    }
}

impl Row {
    fn file(id: FileId, title: &str, detail: String) -> Self {
        Self {
            id: RowId::File(id),
            title: title.into(),
            detail,
            check: None,
            indent: false,
            side: String::new(),
            dim: false,
            refusal: String::new(),
        }
    }
}

fn logical_lines(s: &str) -> impl Iterator<Item = &str> {
    // Split the same physical lines as the toolkit, including bare CR.
    let mut tail = s.strip_prefix('\u{feff}').unwrap_or(s);
    std::iter::from_fn(move || {
        if tail.is_empty() {
            return None;
        }
        let at = tail.find(['\r', '\n']).unwrap_or(tail.len());
        let (line, rest) = tail.split_at(at);
        tail = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix(['\r', '\n']))
            .unwrap_or("");
        Some(line)
    })
}

fn line_count(text: &str) -> usize {
    logical_lines(text).count()
}

pub fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

pub(crate) fn range_text(r: &Range<usize>) -> String {
    if r.len() == 1 {
        r.end.to_string()
    } else {
        format!("{}–{}", r.start + 1, r.end)
    }
}

fn lines(r: &Range<usize>) -> String {
    format!("{} {}", plural(r.len(), "line", "lines"), range_text(r))
}

fn heading_fault(fault: HeadingFault) -> &'static str {
    match fault {
        HeadingFault::Address => "The heading's words held a link.",
        HeadingFault::NoWords | HeadingFault::NotString => "A heading needs a letter or a digit.",
        HeadingFault::TooDeep => "A heading cannot go deeper than level six.",
        HeadingFault::InvalidParent => "The parent is not a heading.",
        HeadingFault::Limit => "The plan has reached the heading limit.",
        HeadingFault::UnknownHeading => "That heading is no longer in the plan.",
    }
}

/// Why "Put in…" refused a place, for the footer. The list leaves out the places the plan would
/// refuse, so only a name typed in "New note…" meets most of these.
fn put_fault(fault: PutFault) -> &'static str {
    match fault {
        PutFault::Title(fault) => title_fault(fault),
        PutFault::UnknownPart => "That part is no longer in the plan.",
        PutFault::UnknownNote => "That note is no longer in the plan.",
        PutFault::NotMade => "That new note is unticked or its name is taken, so it is not made.",
        PutFault::NoNewNotes => "This plan cannot make new notes.",
        PutFault::Limit => "The plan has reached the limit of new notes.",
        PutFault::Blocked(Check::OpenFence) => {
            "It cannot go there: that note ends inside an unclosed code block."
        }
        PutFault::Blocked(Check::OpenHtml) => {
            "It cannot go there: that note ends inside an unclosed HTML block."
        }
        PutFault::Blocked(Check::OpenSourceHtml) => {
            "These lines contain an unclosed HTML block: they can go into no note."
        }
        PutFault::Blocked(_) => {
            "These lines contain an unclosed code block: they can go into no note."
        }
    }
}

fn title_fault(fault: TitleFault) -> &'static str {
    match fault {
        TitleFault::Address => "A new note's title cannot hold a link.",
        TitleFault::NoWords | TitleFault::NotString => {
            "A new note's title needs a letter or a digit."
        }
        TitleFault::NoName => "Those words give no file name.",
        TitleFault::Taken => "A file of that name is in the folder already.",
        TitleFault::UnknownRow => "That new note is no longer in the plan.",
    }
}

fn new_check_text(check: &NewCheck) -> String {
    match check {
        NewCheck::NoteWon { proposed } => {
            format!("the AI also proposed a new note “{proposed}”; the note it named wins")
        }
        NewCheck::SentNote { proposed, .. } => {
            format!("the AI proposed a new note “{proposed}”, which is this note")
        }
        NewCheck::NoTitle(fault) => format!(
            "no new note: {}",
            title_fault(*fault).trim_end_matches('.').to_lowercase()
        ),
        NewCheck::Limit => format!(
            "no new note: past the limit of {} new notes",
            parts::MAX_NEW_NOTES
        ),
    }
}

fn check_text(check: &Check) -> Option<String> {
    Some(
        match check {
            Check::InvalidUnder(Some(n)) => {
                return Some(format!("the AI named line {n}, which is not a heading"));
            }
            Check::NoHeading(HeadingFault::Address) => "no new heading: the AI's words held a link",
            Check::NoHeading(fault) => {
                return Some(format!("no new heading: {}", heading_fault(*fault)));
            }
            Check::ExistingHeading {
                words, proposed, ..
            } => {
                return Some(format!(
                    "the note has “{words}” (the AI proposed “{proposed}”)"
                ));
            }
            Check::AlreadyThere => return None,
            Check::Snapped { .. } => "line range moved to a block edge",
            Check::Overlap => "overlapping lines left with the earlier part",
            Check::Trimmed => "blank ends trimmed",
            Check::UnknownNote => "the AI named a note that was not sent",
            Check::InvalidUnder(None) => "the AI did not name a heading line",
            Check::OpenFence => "the place is inside an unclosed code block",
            Check::OpenHtml => "the place is inside an unclosed HTML block",
            Check::OpenSourceFence => "these lines contain an unclosed code block",
            Check::OpenSourceHtml => "these lines contain an unclosed HTML block",
            Check::NotSure => "not sure",
        }
        .into(),
    )
}

const DEMO_SOURCE: &str = "# Loose recipes\n\n\
    Simmer the tomatoes with basil until thick.\n\
    Finish with olive oil.\n\n\
    Feed the starter before breakfast.\n\n\
    Aglio e olio: ten minutes, start to finish.\n\
    Salt the water like the sea.\n\n\
    Shopping list: lemons, coffee and salt.\n\n\
    Cacio e pepe: add the cheese off the heat.\n\n\
    Cucumber with yogurt and mint.\n\n\
    Chill the broth overnight.\n\n\
    Skim the stock before adding salt.\n";
const DEMO_ANSWER: &[u8] = br#"{"version":1,"parts":[
    {"from":3,"to":4,"note":0,"under":5,"confidence":0.94,"why":"a tomato sauce"},
    {"from":6,"to":6,"note":1,"heading":"sourdoughs","confidence":0.91,"why":"starter care"},
    {"from":8,"to":9,"note":0,"heading":"Quick dinners","confidence":0.89,"why":"a weeknight pasta"},
    {"from":13,"to":13,"note":0,"heading":"Quick dinner","confidence":0.92,"why":"another fast main"},
    {"from":15,"to":15,"note":2,"under":3,"confidence":0.44,"why":"may be a drink"},
    {"from":17,"to":17,"note":2,"under":40,"confidence":0.82,"why":"chilled stock"},
    {"from":19,"to":19,"note":2,"confidence":0.99,"why":"the same stock tip"}
]}"#;

/// The new-notes demo's answer: a sent note, two parts with one title (one new note), a
/// title the folder has (`shopping.md`), a title that names a sent note, and one more.
const DEMO_NEW_ANSWER: &[u8] = br#"{"version":1,"parts":[
    {"from":3,"to":4,"note":0,"under":5,"confidence":0.94,"why":"a tomato sauce"},
    {"from":6,"to":6,"new":"Sourdough starter","confidence":0.91,"why":"starter care"},
    {"from":8,"to":9,"new":"Quick dinners","confidence":0.89,"why":"a weeknight pasta"},
    {"from":11,"to":11,"new":"Shopping","confidence":0.8,"why":"a list"},
    {"from":13,"to":13,"new":"Quick dinner","confidence":0.92,"why":"another fast main"},
    {"from":17,"to":17,"new":"Soups","confidence":0.82,"why":"chilled stock"}
]}"#;

/// The names the new-notes demo's folder holds, beside its notes.
pub const DEMO_FOLDER: &[&str] = &[
    "uncategorized.md",
    "pasta.md",
    "bread.md",
    "soups.md",
    "shopping.md",
];

pub fn demo(name: &str) -> Option<(Plan, Files)> {
    let file = |path: &str, text: &str| File::new(path.into(), path.into(), text.into());
    let mut files = Files {
        source: file("uncategorized.md", DEMO_SOURCE),
        notes: vec![
            file(
                "pasta.md",
                "# Pasta\n\nNotes from the kitchen.\n\n## Sauces\n\nReduce a little before serving.\n\n## Shapes\n\nUse ridged pasta for a thick sauce.\n\nServe at once.\n",
            ),
            file(
                "bread.md",
                "# Bread\n\n## Sourdough\n\nLet the dough rest overnight.\n",
            ),
            file(
                "soups.md",
                "# Soups\n\n## Cold\n\nSkim the stock before adding salt.\n",
            ),
        ],
        take: true,
        instruction: String::new(),
    };
    let mut answer = DEMO_ANSWER.to_vec();
    if name == "parts-review-whitespace-match" {
        files.source = file(
            "uncategorized.md",
            "# Recipes\n\nTomato sauce  \nSimmer gently.\n",
        );
        files.notes = vec![file(
            "pasta.md",
            "# Pasta\n\nTomato sauce\nSimmer gently.\n",
        )];
        let plan = files
            .parse(r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#)
            .ok()?;
        return Some((plan, files));
    }
    if name == "parts-review-new-put-list-duplicates" {
        files.notes[1].path = PathBuf::from("Baking").join("bread.md");
        files.notes[2].path = PathBuf::from("Recipes").join("bread.md");
        files.notes[2].name = "bread.md".into();
    }
    if name == "parts-review-new-put-limit" {
        let count = parts::MAX_NEW_NOTES + 2;
        let text = (1..=count)
            .map(|i| format!("Recipe {i}.\n\n"))
            .collect::<String>();
        files.source = file("uncategorized.md", &text);
        let entries: Vec<_> = (0..count)
            .map(|i| {
                let line = 2 * i + 1;
                format!(
                    r#"{{"from":{line},"to":{line},"new":"Recipe {}","confidence":1}}"#,
                    i + 1
                )
            })
            .collect();
        let plan = files
            .parse_in(&format!(r#"{{"parts":[{}]}}"#, entries.join(",")), &[])
            .ok()?;
        return Some((plan, files));
    }
    if name == "parts-review-headings" {
        answer = br#"{"parts":[
            {"from":3,"to":4,"note":0,"heading":"Tomato bases","confidence":0.94},
            {"from":6,"to":6,"note":1,"heading":"Starter care","confidence":0.91},
            {"from":8,"to":9,"note":0,"heading":"Quick dinners","confidence":0.89},
            {"from":13,"to":13,"note":0,"heading":"Cheese and pepper","confidence":0.92},
            {"from":15,"to":15,"note":2,"heading":"Yogurt dressings","confidence":0.90}
        ]}"#
        .to_vec();
    } else if matches!(name, "parts-review-bench" | "parts-review-keep-bench") {
        let line = "A pasta shape with a different sauce or seasoning, photographed in the kitchen and tasted warm.\n";
        let text = &mut files.notes[0].text;
        text.push_str(&line.repeat((200_000 - text.len()) / line.len()));
        text.push_str(&"x".repeat(200_000 - text.len()));
    }
    if name.starts_with("parts-review-new") || name.starts_with("parts-report-new") {
        let folder: Vec<String> = DEMO_FOLDER.iter().map(|s| s.to_string()).collect();
        let plan = files
            .parse_in(std::str::from_utf8(DEMO_NEW_ANSWER).ok()?, &folder)
            .ok()?;
        return Some((plan, files));
    }
    let plan = parse_demo(&files, &answer)?;
    Some((plan, files))
}

fn parse_demo(files: &Files, answer: &[u8]) -> Option<Plan> {
    files.parse(std::str::from_utf8(answer).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_past_the_plan_limit_does_not_block_apply() {
        let (_, mut files) = demo("parts-review").unwrap();
        files.notes.resize_with(parts::MAX_NOTES + 1, || {
            File::new(
                "extra.md".into(),
                "extra.md".into(),
                "# Another note\n".into(),
            )
        });
        let answer = format!(
            r#"{{"parts":[{{"from":3,"to":4,"note":{},"confidence":0.9}},
            {{"from":6,"to":6,"note":{},"confidence":0.9}}]}}"#,
            parts::MAX_NOTES - 1,
            parts::MAX_NOTES
        );
        let plan = parse_demo(&files, answer.as_bytes()).unwrap();
        let review = Review::new(plan, files, None);
        assert!(!review.proof_failed());
        assert_eq!(review.apply_label().as_deref(), Some("File 1 part"));
        assert!(!review.take_composed_notes().contains(&parts::MAX_NOTES));
        assert!(
            review
                .rows
                .iter()
                .any(|row| row.detail.contains("the AI named a note that was not sent"))
        );
    }

    #[test]
    fn unticking_a_subsection_falls_back_to_the_end_of_its_parent() {
        let (_, files) = demo("parts-review").unwrap();
        let plan = parse_demo(
            &files,
            br#"{"parts":[
                {"from":8,"to":9,"note":0,"under":5,"heading":"Fast dinners","confidence":0.9},
                {"from":13,"to":13,"note":0,"under":5,"heading":"Fast dinner","confidence":0.9}
            ]}"#,
        )
        .unwrap();
        let mut c = Review::new(plan, files, None);
        let h = c.selected;
        assert_eq!(
            c.rows.iter().find(|r| r.id == h).unwrap().title,
            "### Fast dinners"
        );
        c.toggle(h);
        let (preview, marked) = c.comparison().unwrap();
        assert!(marked.is_empty());
        assert!(!preview.result().contains("Fast dinners"));
        let (sauces, _) = preview.result().split_once("## Shapes").unwrap();
        assert!(sauces.contains("Aglio e olio") && sauces.contains("Cacio e pepe"));
        assert!(
            c.rows
                .iter()
                .filter(|r| matches!(r.id, RowId::Part(_)))
                .all(|r| {
                    r.check == Some((true, true)) && r.title.contains("at the end of “Sauces”")
                })
        );
    }

    #[test]
    fn a_refused_heading_is_explained_but_its_part_can_still_be_filed() {
        let (_, files) = demo("parts-review").unwrap();
        let plan = parse_demo(
            &files,
            br#"{"parts":[
            {"from":8,"to":9,"note":0,"heading":"www.example.com","confidence":0.9}
        ]}"#,
        )
        .unwrap();
        let c = Review::new(plan, files, None);
        let r = c.rows.iter().find(|r| r.id == RowId::Part(0)).unwrap();
        assert_eq!(c.heading_count(), 0);
        assert!(
            r.detail
                .contains("no new heading: the AI's words held a link")
        );
        assert_eq!(r.check, Some((true, true)));
        assert!(c.comparison().unwrap().0.result().contains("Aglio e olio"));
    }

    fn new_card() -> Review {
        let (plan, files) = demo("parts-review-new").unwrap();
        Review::new(plan, files, None)
    }

    fn new_row(c: &Review, file: &str) -> usize {
        c.plan
            .new_notes()
            .find_map(|(k, n)| (n.file_name == file).then_some(k))
            .unwrap_or_else(|| panic!("no new note {file}"))
    }

    fn row_of(c: &Review, id: RowId) -> &Row {
        c.rows.iter().find(|r| r.id == id).expect("the row")
    }

    fn source_text(c: &Review) -> String {
        c.source.clone().unwrap().unwrap_or_default()
    }

    #[test]
    fn a_new_note_has_its_own_row_with_its_title_and_parts_with_one_title_share_it() {
        let c = new_card();
        let k = new_row(&c, "quick-dinners.md");
        let row = row_of(&c, RowId::NewNote(k));
        assert_eq!(row.title, "quick-dinners.md");
        assert_eq!(row.detail, "# Quick dinners");
        assert_eq!(row.check, Some((true, true)));
        assert!(row.side.starts_with("NEW NOTE · +"), "{}", row.side);
        // "Quick dinners" and "Quick dinner" are one note, its parts under its row in order.
        let at = c
            .rows
            .iter()
            .position(|r| r.id == RowId::NewNote(k))
            .unwrap();
        let under: Vec<_> = c.rows[at + 1..]
            .iter()
            .take_while(|r| matches!(r.id, RowId::Part(_)))
            .map(|r| r.title.clone())
            .collect();
        assert_eq!(
            under,
            [
                "lines 8–9 · into quick-dinners.md",
                "line 13 · into quick-dinners.md"
            ]
        );
        assert_eq!(c.new_note_counts(), (3, 2));
        assert!(!source_text(&c).contains("Cacio e pepe"));
        assert!(!source_text(&c).contains("Aglio e olio"));
    }

    #[test]
    fn a_selected_new_note_shows_its_whole_text_with_the_title_marked() {
        let mut c = new_card();
        let k = new_row(&c, "quick-dinners.md");
        c.pick(RowId::NewNote(k));
        let (hunks, marks) = c.comparison().expect("a new note is all added lines");
        assert!(
            hunks
                .result()
                .starts_with("# Quick dinners\n\nAglio e olio: ten minutes, start to finish.\n")
        );
        assert!(
            hunks
                .result()
                .ends_with("Cacio e pepe: add the cheese off the heat.\n")
        );
        assert_eq!(marks, [1], "the title line is the AI's words");
    }

    #[test]
    fn a_taken_name_cannot_be_ticked_says_why_and_leaves_its_lines_in_the_source() {
        let mut c = new_card();
        let k = new_row(&c, "shopping.md");
        let row = row_of(&c, RowId::NewNote(k));
        assert_eq!(row.check, Some((false, false)));
        assert!(
            row.refusal
                .contains("there is a shopping.md in the folder. F2 renames it")
        );
        let part = c
            .rows
            .iter()
            .find(|r| r.title.starts_with("line 11 "))
            .unwrap();
        assert_eq!(part.title, "line 11 · stays in the source");
        assert!(source_text(&c).contains("Shopping list: lemons"));
        c.toggle(RowId::NewNote(k));
        assert_eq!(row_of(&c, RowId::NewNote(k)).check, Some((false, false)));
        c.pick(RowId::NewNote(k));
        assert!(c.comparison().is_none());
        assert!(
            c.preview_message()
                .starts_with("Not made: a file of this name")
        );
    }

    #[test]
    fn unticking_a_new_note_keeps_its_lines_in_the_source_and_ticking_it_brings_them_back() {
        let mut c = new_card();
        let k = new_row(&c, "quick-dinners.md");
        let before = c.apply_label();
        c.toggle(RowId::NewNote(k));
        assert!(
            source_text(&c).contains("Aglio e olio") && source_text(&c).contains("Cacio e pepe")
        );
        assert!(
            c.rows
                .iter()
                .filter(|r| r.title.contains("· stays in the source"))
                .any(|r| r.title.starts_with("lines 8–9"))
        );
        assert_eq!(c.new_note_counts(), (3, 1));
        assert_ne!(c.apply_label(), before, "two parts fewer move");
        c.toggle(RowId::NewNote(k));
        assert!(!source_text(&c).contains("Aglio e olio"));
        assert_eq!(c.apply_label(), before);
    }

    #[test]
    fn untick_the_new_notes_unticks_every_one_and_their_lines_stay() {
        let mut c = new_card();
        c.untick_new_notes();
        assert_eq!(c.new_note_counts(), (3, 0));
        assert!(c.plan.new_notes().all(|(_, n)| !n.ticked));
        let text = source_text(&c);
        assert!(text.contains("Feed the starter") && text.contains("Aglio e olio"));
        assert!(
            !text.contains("Simmer the tomatoes"),
            "a sent note's part still moves"
        );
    }

    #[test]
    fn f2_renames_a_taken_note_to_a_free_name_which_ticks_it_and_refuses_a_taken_one() {
        let mut c = new_card();
        let k = new_row(&c, "shopping.md");
        c.start_rename_new(k);
        // A sent note's name: its parts go into that note.
        let mut sent = new_card();
        sent.start_rename_new(k);
        sent.rename.as_mut().unwrap().field.set_text("Pasta");
        sent.commit_rename();
        assert!(sent.rename.is_none());
        assert_eq!(sent.file, FileId::Note(0));
        assert!(
            sent.comparison()
                .unwrap()
                .0
                .result()
                .contains("Shopping list")
        );
        // A name the folder has is refused, with the reason, and the field stays.
        c.rename.as_mut().unwrap().field.set_text("Shopping");
        c.commit_rename();
        assert_eq!(
            c.notice,
            Some("A file of that name is in the folder already.")
        );
        assert!(c.rename.is_some());
        c.rename.as_mut().unwrap().field.set_text("Lists to buy");
        c.commit_rename();
        assert!(c.rename.is_none() && c.notice.is_none());
        let row = row_of(&c, RowId::NewNote(k));
        assert_eq!(row.title, "lists-to-buy.md");
        assert_eq!(row.detail, "# Lists to buy");
        assert_eq!(
            row.check,
            Some((true, true)),
            "a taken note renamed free is ticked"
        );
        assert!(row.refusal.is_empty());
        assert!(!source_text(&c).contains("Shopping list"));
    }

    #[test]
    fn a_title_naming_a_sent_note_files_the_part_there_and_says_so() {
        let c = new_card();
        let row = c
            .rows
            .iter()
            .find(|r| r.title.starts_with("line 17 "))
            .unwrap();
        assert!(
            row.title.contains("at the end of the note"),
            "{}",
            row.title
        );
        assert!(
            row.detail
                .contains("the AI proposed a new note “Soups”, which is this note")
        );
        assert!(!c.plan.new_notes().any(|(_, n)| n.file_name == "soups.md"));
    }

    #[test]
    fn the_line_over_the_list_says_when_most_parts_bring_a_new_note() {
        let c = new_card();
        assert_eq!(
            c.list_notice().as_deref(),
            Some("The AI proposed 3 new notes for 6 parts.")
        );
        let (_, files) = demo("parts-review").unwrap();
        let plan = files
            .parse_in(
                r#"{"parts":[{"from":3,"to":4,"new":"Sauces","confidence":0.9}]}"#,
                &[],
            )
            .unwrap();
        let c = Review::new(plan, files, None);
        assert_eq!(
            c.selected,
            RowId::NewNote(0),
            "a new note is picked when nothing else is"
        );
        assert_eq!(c.file, FileId::New(0));
    }
}
