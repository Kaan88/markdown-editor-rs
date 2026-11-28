//! File its parts: the checked plan, its review rows, and the selected file's comparison.
//! All access to the toolkit's filing plan (including the temporary demo) stays here.

use crate::hunks_ui;
pub use crate::task_ui::parts_state::{PartsInput as Files, Snapshot as File};
use mdedit_core::hunks::Hunks;
use mdshared_app::parts::{self, Check, HeadingFault, NoteEdit, PlacedParts, Plan, ProofError};
use mdshared_ui::gfx::Rect;
use mdshared_ui::scrollarea::ScrollArea;
use mdshared_ui::textfield::{EditLabels, FieldArea, FieldInput, TextField};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileId {
    Note(usize),
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowId {
    File(FileId),
    Heading(usize),
    Part(usize),
    Stays,
}

pub struct Row {
    pub id: RowId,
    pub title: String,
    pub detail: String,
    pub check: Option<(bool, bool)>, // ticked, enabled
    pub indent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Row(RowId),
    Tick(RowId),
    Rename(usize),
    UntickHeadings,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    List,
    Diff,
}

pub struct Rename {
    pub id: usize,
    pub hashes: String,
    pub field: TextField,
    pub input: FieldInput,
    pub area: Option<FieldArea>,
}

#[derive(Clone, Default)]
struct Summary {
    lines: usize,
    headings: usize,
    placed: Option<PlacedParts>,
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
    pub grab: Option<(Bar, f32)>,
    pub rename: Option<Rename>,
    pub notice: Option<&'static str>,
    pub write_error: Option<String>,
    pub report: Option<Report>,
    pub tick: u64,
    #[cfg(test)]
    composed_notes: std::cell::RefCell<Vec<usize>>,
}

impl Review {
    pub fn new(plan: Plan, mut files: Files, owner: Option<u64>) -> Self {
        // `parts::parse` keeps only this prefix; an unsent snapshot has no proof to run.
        files.notes.truncate(parts::MAX_NOTES);
        let len = files.notes.len();
        let file = plan
            .parts()
            .iter()
            .find_map(|p| p.note)
            .map_or(FileId::Source, FileId::Note);
        let selected = plan
            .headings()
            .find(|(_, h)| FileId::Note(h.note) == file)
            .map_or(RowId::File(file), |(id, _)| RowId::Heading(id));
        let mut review = Self {
            plan,
            files,
            sent: None,
            owner,
            shown: true,
            selected,
            file,
            notes: vec![Ok(Summary::default()); len],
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
            grab: None,
            rename: None,
            notice: None,
            write_error: None,
            report: None,
            tick: 0,
            #[cfg(test)]
            composed_notes: Default::default(),
        };
        review.refresh_previews(0..len, true);
        review.build_rows();
        review
    }

    pub fn name(&self, id: FileId) -> &str {
        match id {
            FileId::Note(i) => self.files.notes.get(i).map_or("Note", |f| f.name.as_str()),
            FileId::Source => &self.files.source.name,
        }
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
                update_comparison(&mut self.comparison, old, text, marks);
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
            .filter_map(|r| receipt(r).cloned())
            .collect();
        self.source = self.plan.compose_source(self.files.take, &written);
    }

    fn refresh_comparison(&mut self, keep_place: bool) {
        if !keep_place {
            self.comparison = None;
            self.diff = hunks_ui::ListState::default();
        }
        let old;
        let preview;
        let (text, marks) = match self.file {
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
            update_comparison(&mut self.comparison, old, text, marks);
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
        self.source.is_err() || self.notes.iter().any(Result::is_err)
    }

    pub fn preview_message(&self) -> &str {
        match self.file {
            FileId::Source if !self.files.take => "The source stays whole.",
            FileId::Source if self.source.is_err() => "The source did not pass its check.",
            FileId::Note(i) if self.notes.get(i).is_some_and(Result::is_err) => {
                "This note did not pass its check."
            }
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

    pub fn apply_label(&self) -> Option<String> {
        let (_, ticked, _) = self.totals();
        (ticked > 0
            && !self.proof_failed()
            && (self.files.take
                || self
                    .notes
                    .iter()
                    .any(|r| r.as_ref().is_ok_and(|s| s.lines != 0))))
        .then(|| format!("File {ticked} {}", plural(ticked, "part", "parts")))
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
        let place = match (part.note, heading) {
            (Some(n), _) if duplicate => {
                if self.files.take {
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
        let mut details: Vec<String> = part.checks.iter().filter_map(check_text).collect();
        if let Some(c) = part.confidence {
            details.push(format!("{:.0}% confidence", c * 100.0));
        } else if !part.checks.contains(&Check::NotSure) && part.note.is_some() {
            details.push("no confidence given".into());
        }
        if !part.why.is_empty() {
            details.push(format!("“{}”", part.why));
        }
        Row {
            id: RowId::Part(i),
            title: format!("{} · {place}", lines(&part.range)),
            detail: details.join(" · "),
            check: Some((part.ticked, part.can_tick())),
            indent: heading.is_some(),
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
        });
        rows.extend(
            parts
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.note.is_none().then_some(i))
                .map(|i| self.part_row(i)),
        );
        self.rows = rows;
        self.rows_epoch = self.rows_epoch.wrapping_add(1);
    }

    pub fn pick(&mut self, id: RowId) {
        let file = match id {
            RowId::File(file) => Some(file),
            RowId::Stays => Some(FileId::Source),
            RowId::Part(i) => self
                .plan
                .parts()
                .get(i)
                .map(|p| p.note.map_or(FileId::Source, FileId::Note)),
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

    pub fn start_rename(&mut self, id: usize) {
        let Some((_, h)) = self.plan.headings().find(|(i, _)| *i == id) else {
            return;
        };
        let mut field = TextField::new();
        field.set_text(&h.words);
        field.select_all();
        self.rename = Some(Rename {
            id,
            field,
            hashes: "#".repeat(h.level.into()),
            area: None,
            input: FieldInput::new().labels(EditLabels::new("Cut", "Copy", "Paste", "Select all")),
        });
        self.notice = None;
        self.changes = false;
        self.pick(RowId::Heading(id));
    }

    pub fn commit_rename(&mut self) {
        let Some(edit) = &self.rename else { return };
        match self.plan.rename_heading(edit.id, edit.field.text()) {
            Ok(still) => {
                self.rename = None;
                self.notice = None;
                self.write_error = None;
                let note = match self.file {
                    FileId::Note(i) => Some(i),
                    FileId::Source => None,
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
        self.rename = None;
        self.notice = None;
    }

    pub fn let_go(&mut self) {
        self.grab = None;
        self.pressed = None;
        self.hover = None;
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
    old: &File,
    text: Option<&str>,
    marks: &[usize],
) {
    if let Some(text) = text.filter(|&text| text != old.text) {
        if let Some(c) = slot.as_mut().filter(|c| c.hunks.result() == text) {
            if c.marked != marks {
                c.marked.clear();
                c.marked.extend_from_slice(marks);
            }
            return;
        }
        *slot = Some(Comparison {
            hunks: Hunks::new(&old.text, text),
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

fn range_text(r: &Range<usize>) -> String {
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
    if name == "parts-review-headings" {
        answer = br#"{"parts":[
            {"from":3,"to":4,"note":0,"heading":"Tomato bases","confidence":0.94},
            {"from":6,"to":6,"note":1,"heading":"Starter care","confidence":0.91},
            {"from":8,"to":9,"note":0,"heading":"Quick dinners","confidence":0.89},
            {"from":13,"to":13,"note":0,"heading":"Cheese and pepper","confidence":0.92},
            {"from":15,"to":15,"note":2,"heading":"Yogurt dressings","confidence":0.90}
        ]}"#
        .to_vec();
    } else if name == "parts-review-bench" {
        let line = "A pasta shape with a different sauce or seasoning, photographed in the kitchen and tasted warm.\n";
        let text = &mut files.notes[0].text;
        text.push_str(&line.repeat((200_000 - text.len()) / line.len()));
        text.push_str(&"x".repeat(200_000 - text.len()));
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
}
