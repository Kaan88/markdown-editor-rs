//! File its parts commits one run. Only verified note successes may contribute source cuts.

use super::super::*;
use crate::parts_ui::{File, Report, ReportRow, Review, Status};
use mdshared_app::{
    files,
    parts::{Check, NewNoteEdit, NoteEdit, PlacedParts, Plan},
    paths::{canonical_or_absolute, same_path},
    runs::{self, PartsNewNote, PartsNote, PartsOptions, RewriteFile},
};

#[cfg(test)]
#[path = "parts_write_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    /// A new note, by its row, just before it is made.
    NewNote(usize),
    /// The new notes' link lines, just before they go into the library file.
    Links,
    /// The link lines are written, just before the record is updated.
    LinksWritten,
    Note(usize),
    SaveOutcome,
    Source,
}

struct Destination {
    index: usize,
    edit: NoteEdit,
    parts: usize,
}

/// A new note the run makes: its proved text, where it goes and its link line.
struct Making {
    row: usize,
    edit: NewNoteEdit,
    path: PathBuf,
    parts: usize,
    link: Option<runs::Link>,
}

struct Refusal(String);

/// The new notes to make, the library file their lines go into, and why they are listed in none
/// when the source is listed in more than one place.
type NewNotes = (Vec<Making>, Option<PathBuf>, Option<String>);

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self(format!(
            "{}. Nothing was written.",
            why.trim_end_matches('.')
        ))
    }
}

pub(in crate::app) struct WrittenParts {
    report: Report,
    reload: Vec<PathBuf>,
    library: Option<crate::library_pane::LibraryRead>,
    revision: u64,
}

struct PartsCommit {
    card: Box<Review>,
    library: PathBuf,
    unsaved: Vec<PathBuf>,
    tabs: Vec<PathBuf>,
    revision: u64,
}

impl App {
    pub(in crate::app) fn parts_apply(&mut self) {
        if self.disk_busy() {
            return;
        }
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.parts_apply_with(|_| Ok(()));
        } else {
            if let Err(why) = self.split_worker.ensure("write-split") {
                self.docs.fail_toast(&why.to_string());
                return;
            }
            if let Some(commit) = self.parts_commit_input()
                && self.start_split_work(move || {
                    super::super::plan_write::SplitWork::Filed(Box::new(commit.run(|_| Ok(()))))
                })
            {
                if let Some(s) = self.task.as_mut() {
                    s.filing = true;
                }
                self.task_say("Filing the parts…");
            }
        }
    }

    fn parts_commit_input(&mut self) -> Option<PartsCommit> {
        let card = self.parts_review.as_ref()?;
        if card.report.is_some() || card.apply_label().is_none() {
            return None;
        }
        let Some(library) = self.library_dir() else {
            if let Some(card) = self.parts_review.as_mut() {
                card.write_error = Some(Refusal::from(strings::LIBRARY_NO_FOLDER.to_owned()).0);
                card.tick = card.tick.wrapping_add(1);
            }
            self.redraw();
            return None;
        };
        Some(PartsCommit {
            card: self.parts_review.take()?,
            library,
            unsaved: self.undo_unsaved_paths(),
            tabs: self
                .docs
                .tabs
                .iter()
                .filter_map(|tab| tab.path.clone())
                .collect(),
            revision: self.library_read_revision,
        })
    }

    fn parts_apply_with(&mut self, before: impl FnMut(Step) -> Result<(), String>) {
        if let Some(commit) = self.parts_commit_input() {
            self.parts_written(commit.run(before), true);
        }
    }

    pub(in crate::app) fn parts_written(
        &mut self,
        (mut card, result): (Box<Review>, Result<WrittenParts, String>),
        present: bool,
    ) {
        if self
            .docs
            .toast_line()
            .is_some_and(|line| line.text == "Filing the parts…")
        {
            self.docs.clear_toast();
        }
        if let Some(task) = self.task.as_mut().filter(|s| s.filing) {
            task.filing = false;
            if task.notice.as_deref() == Some("Filing the parts…") {
                task.notice = None;
            }
            task.tick += 1;
        }
        match result {
            Ok(written) => {
                let WrittenParts {
                    report,
                    reload,
                    library,
                    revision,
                } = written;
                if present {
                    self.task_close();
                }
                self.parts_refresh_tabs(&reload);
                self.workflow_refresh_tabs();
                self.library_after_disk_change(library.filter(|_| present), revision);
                if !present {
                    let message = format!("{} {}", report.title, report.warning);
                    if let Some(failed) = report
                        .rows
                        .iter()
                        .find(|row| row.status == crate::parts_ui::Status::Failed)
                    {
                        self.docs.fail_toast(&format!(
                            "{} {}: {}",
                            message.trim(),
                            failed.name,
                            failed.detail
                        ));
                    } else {
                        self.docs.set_toast(message.trim());
                    }
                    self.redraw();
                    return;
                }
                card.owner = None;
                card.let_go();
                card.list.set_offset((0., 0.));
                card.layout_key = None;
                card.report = Some(report);
                self.full = true;
            }
            Err(why) => {
                if !present {
                    self.docs.fail_toast(&why);
                    self.redraw();
                    return;
                }
                card.write_error = Some(why);
            }
        }
        card.tick = card.tick.wrapping_add(1);
        self.parts_review = Some(card);
        self.redraw();
    }

    pub(in crate::app) fn parts_refresh_tabs(&mut self, paths: &[PathBuf]) {
        for i in 0..self.docs.tabs.len() {
            let tab = &self.docs.tabs[i];
            if !tab.has_changes() && tab.path.as_ref().is_some_and(|p| paths.contains(p)) {
                self.docs.start_load(i);
            }
        }
    }
}

pub(in crate::app) fn parts_reload_paths(written: &[PathBuf], tabs: &[PathBuf]) -> Vec<PathBuf> {
    tabs.iter()
        .filter(|tab| {
            written
                .iter()
                .any(|path| crate::recycle::same_file(tab, path))
        })
        .cloned()
        .collect()
}

impl PartsCommit {
    fn run(
        self,
        before: impl FnMut(Step) -> Result<(), String>,
    ) -> (Box<Review>, Result<WrittenParts, String>) {
        let result = self.write(before).map_err(|why| why.0);
        (self.card, result)
    }

    fn write(
        &self,
        mut before: impl FnMut(Step) -> Result<(), String>,
    ) -> Result<WrittenParts, Refusal> {
        let library = &self.library;
        let plan = &self.card.plan;
        let input = &self.card.files;
        let source = &input.source;
        // Validate the exact input to the request (including BOM and unticked snapshots).
        // Only destinations with ticked parts belong in the record/cap.
        for file in std::iter::once(source).chain(&input.notes) {
            verify_bytes(file)
                .map_err(|why| Refusal(format!("{why} Nothing was written. Ask again.")))?;
            parts_file_free(&file.path, &self.unsaved)?;
        }
        if input.take {
            let source_text = mdshared_app::split::Text::new(body(&source.text));
            if let Some(part) = plan.parts().iter().find(|part| {
                part.ticked
                    && !part.keep_in_source()
                    && part.checks.contains(&Check::AlreadyThere)
                    && part
                        .note
                        .and_then(|i| input.notes.get(i))
                        .is_none_or(|note| {
                            !exact_duplicate(&source_text, part.range.clone(), &note.text)
                        })
            }) {
                return Err(format!("The match for source line {} ignores trailing whitespace. Mark the part to keep in the source before applying", part.range.start + 1).into());
            }
        }
        let mut destinations = Vec::new();
        let mut note_records = Vec::new();
        for (index, note) in input.notes.iter().enumerate() {
            if let Some(edit) = plan.compose_note(index).map_err(|_| failed_proof(note))? {
                plan.prove_note(index, &edit.text)
                    .map_err(|_| failed_proof(note))?;
                if edit.text != note.text {
                    check_writable(note)?;
                }
                let ranges: Vec<_> = edit
                    .placed
                    .parts()
                    .iter()
                    .map(|&i| {
                        plan.parts()
                            .get(i)
                            .map(|p| (p.range.start + 1, p.range.end))
                            .ok_or_else(|| failed_proof(note))
                    })
                    .collect::<Result<_, _>>()?;
                let count = ranges.len();
                note_records.push(PartsNote {
                    file: original(note, &edit.text),
                    ranges,
                });
                destinations.push(Destination {
                    index,
                    parts: count,
                    edit,
                });
            }
        }
        // The library as its files read now, before the new notes are placed by it: the one
        // the pane holds may be from before another program listed the source, or took its
        // line out, and the notes would be linked where the source no longer is, or not at
        // all (release review 1.8.0, 11).
        let new_notes = plan.new_notes().next().is_some();
        let (mut making, mut listed_in, mut unlisted) = if new_notes {
            self.parts_new_notes(plan, source, library, self.card.group.as_deref())?
        } else {
            (Vec::new(), None, None)
        };
        // A library file that is also the source or a sent note is not written by the link
        // step: it would be written under "Leave it whole", or under a note's own write
        // (review of #51, 15). The notes are made, not listed, and the report says so.
        if let Some(file) = listed_in.as_deref()
            && std::iter::once(source)
                .chain(&input.notes)
                .any(|f| crate::recycle::same_file(&f.path, file))
        {
            unlisted = Some(format!(
                "The new notes are made but not listed: {} is also a file this run files from or into.",
                file.file_name().unwrap_or_default().to_string_lossy()
            ));
            listed_in = None;
            for m in &mut making {
                m.link = None;
            }
        }
        let new_records: Vec<PartsNewNote> = making
            .iter()
            .map(|m| PartsNewNote {
                path: m.path.clone(),
                text: m.edit.text.clone(),
                ranges: ranges_of(plan, &m.edit.placed),
                title_added: m.edit.title_added,
                sections: m
                    .link
                    .as_ref()
                    .map(|l| l.sections.clone())
                    .unwrap_or_default(),
                line: m.link.as_ref().map(|l| l.line.clone()).unwrap_or_default(),
            })
            .collect();
        let all: Vec<_> = destinations
            .iter()
            .map(|d| d.edit.placed.clone())
            .chain(making.iter().map(|m| m.edit.placed.clone()))
            .collect();
        let kept: Vec<_> = all
            .iter()
            .flat_map(|receipt| kept_ranges(plan, input.take, receipt))
            .collect();
        let preview = source_edit(plan, source, input.take, &all)?;
        if preview.is_some() {
            check_writable(source)?;
        }
        let source_record = original(source, &source.text);
        before(Step::Start)?;
        let (run, mut record) = runs::start_parts_with_kept(
            library,
            &input.instruction,
            self.card.sent.clone(),
            &source_record,
            &note_records,
            PartsOptions {
                new_notes: &new_records,
                listed_in: listed_in
                    .as_deref()
                    .filter(|_| making.iter().any(|m| m.link.is_some())),
                kept: &kept,
            },
        )
        .map_err(|e| format!("Could not start the run: {e}"))?;
        drop(note_records);
        drop(new_records);

        let mut receipts: Vec<PlacedParts> = Vec::new();
        let mut failed = Vec::new();
        let mut rows = Vec::new();
        let mut written = Vec::new();
        let mut warnings = Vec::new();
        if !making.is_empty()
            && let Some(why) = unlisted
        {
            warnings.push(why);
        }
        let mut counts = (0, 0, 0, 0); // parts, notes, headings, new notes
        // Step 2: each new note whole, never over a file, then marked made in the record.
        let mut linked_any = false;
        let mut not_made = 0;
        for m in making {
            let name = m.edit.file_name.clone();
            let attempt = before(Step::NewNote(m.row)).and_then(|()| {
                plan.prove_new_note(m.row, &m.edit.file_name, &m.edit.text)
                    .map_err(|_| format!("{name} did not pass the check of its proposed text"))?;
                files::create_new(&m.path, m.edit.text.as_bytes())
                    .map_err(|e| why_not_made(&name, &e))
            });
            let lines = line_count(&m.edit.text);
            let (status, detail) = match attempt {
                Ok(()) => match record.mark_note_made(&run, library, &m.path) {
                    Ok(()) => {
                        receipts.push(m.edit.placed.clone());
                        counts.0 += m.parts;
                        counts.1 += 1;
                        counts.3 += 1;
                        linked_any |= m.link.is_some();
                        (
                            Status::Written,
                            with_kept(
                                format!(
                                    "New note · {} · made",
                                    crate::import_ui::count(lines, "line", "lines")
                                ),
                                kept_ranges(plan, input.take, &m.edit.placed),
                            ),
                        )
                    }
                    Err(why) => {
                        // The note is whole, but undo does not know it: its lines stay in the
                        // source too, so they are in both places, never in neither.
                        warnings.push(format!(
                            "{name} was made, but the record could not mark it ({}): undo will leave it, and its lines stay in {}.",
                            why.to_string().trim_end_matches('.'),
                            source.name
                        ));
                        (
                            Status::Kept,
                            "New note made · not in the record, its lines kept in the source"
                                .into(),
                        )
                    }
                },
                Err(why) => {
                    // Not one of the record's originals: `save_parts_outcome` drops a new note
                    // that was not marked made by itself.
                    not_made += 1;
                    (
                        Status::Failed,
                        format!(
                            "Not made: {}. {} kept in {}.",
                            why.trim_end_matches('.'),
                            crate::import_ui::count(m.parts, "part", "parts"),
                            source.name
                        ),
                    )
                }
            };
            rows.push(ReportRow {
                name,
                status,
                detail,
            });
        }
        let made_rows = rows.len();
        // The links could not be added, or the record could not keep what was added: the run
        // stops there, as the toolkit asks (#371). The notes made stay made, their lines stay in
        // the source too, no other note is written and the source is left whole.
        let mut stopped = None;
        // Step 3: the made notes' link lines, through the window's library writer, and what the
        // add really did, in the record (review of #51, 7): undo gives the file back as it was,
        // and takes out no line a refused add did not write.
        if let Some(file) = listed_in.as_deref()
            && linked_any
        {
            let group = file.file_stem().unwrap_or_default().to_string_lossy();
            let mut links_written = 0;
            let added = before(Step::Links).and_then(|()| {
                let mut after_links = || before(Step::LinksWritten);
                let mut gate = PartsLinks {
                    library,
                    unsaved: &self.unsaved,
                    after_links: &mut after_links,
                    written: 0,
                };
                let result = record
                    .link_made_notes(&run, library, &mut gate)
                    .map_err(|e| e.to_string());
                links_written = gate.written;
                result
            });
            match added {
                Ok(linked) => {
                    let listed: Vec<&str> = linked
                        .iter()
                        .filter_map(|l| l.file_name()?.to_str())
                        .collect();
                    for row in rows[..made_rows]
                        .iter_mut()
                        .filter(|r| listed.contains(&r.name.as_str()))
                    {
                        row.detail.push_str(&format!(" · listed in {group}"));
                    }
                }
                Err(why) => {
                    let listing = if links_written > 0 {
                        let added = crate::import_ui::count(links_written, "link", "links");
                        format!(
                            "Added {added} to {group}, but the run record could not track those links"
                        )
                    } else {
                        format!("The run could not add its links to {group}")
                    };
                    warnings.push(format!(
                        "{listing}. {}. The run stopped before filing into existing notes. The source was left whole.",
                        why.trim_end_matches('.')
                    ));
                    stopped = Some(());
                }
            }
        }
        for d in destinations {
            let note = &input.notes[d.index];
            let unchanged = note.text == d.edit.text;
            let count = d.parts;
            let headings = d.edit.heading_lines.len();
            // Every destination not written is passed as failed, so the record keeps no
            // original of it (#371).
            let attempt = if stopped.is_some() {
                Err("the run stopped before it".to_string())
            } else {
                Ok(())
            }
            .and_then(|()| before(Step::Note(d.index)))
            .and_then(|()| {
                plan.prove_note(d.index, &d.edit.text)
                    .map_err(|_| failed_proof(note))?;
                checked_write(note, &d.edit.text)
            });
            let (status, detail) = match attempt {
                Ok(()) => {
                    receipts.push(d.edit.placed.clone());
                    let kept = kept_ranges(plan, input.take, &d.edit.placed);
                    let filed = if unchanged {
                        count - kept.clone().count()
                    } else {
                        count
                    };
                    if filed > 0 {
                        counts.0 += filed;
                        counts.1 += 1;
                        counts.2 += headings;
                    }
                    if unchanged {
                        (
                            Status::Kept,
                            with_kept("Already held these lines · not rewritten".into(), kept),
                        )
                    } else {
                        written.push(note.path.clone());
                        let lines = line_count(&d.edit.text).saturating_sub(line_count(&note.text));
                        let heads = if headings == 0 {
                            String::new()
                        } else {
                            format!(
                                ", {}",
                                crate::import_ui::count(headings, "new heading", "new headings")
                            )
                        };
                        (
                            Status::Written,
                            with_kept(
                                format!(
                                    "+{}{heads} · written",
                                    crate::import_ui::count(lines, "line", "lines")
                                ),
                                kept,
                            ),
                        )
                    }
                }
                Err(why) => {
                    failed.push(note.path.clone());
                    (
                        Status::Failed,
                        format!(
                            "Not written: {}. {} kept in {}.",
                            why.trim_end_matches('.'),
                            crate::import_ui::count(count, "part", "parts"),
                            source.name
                        ),
                    )
                }
            };
            rows.push(ReportRow {
                name: note.name.clone(),
                status,
                detail,
            });
        }

        // The record needs the exact after-digest before the source can go on disk. If the
        // second proof fails, persist the note outcome with the source left whole.
        // A run that stopped cuts nothing from the source.
        let cut: &[PlacedParts] = if stopped.is_some() { &[] } else { &receipts };
        let mut after = source_edit(plan, source, input.take, cut);
        let commit = before(Step::SaveOutcome).and_then(|()| {
            if after.as_ref().is_ok_and(Option::is_some)
                && let Err(why) = before(Step::Source)
            {
                after = Err(why);
            }
            if let Ok(Some(text)) = &after {
                // Undo cannot spend or restore the notes between recording their outcome,
                // cutting the source, and closing this run.
                record.write_parts_source(
                    &run,
                    library,
                    record_body(text, source_record.bom),
                    &failed,
                )
            } else {
                // Leave the source untouched (it may be read-only). There is no source
                // write to protect, and close refuses if undo changed the record meanwhile.
                verify_bytes(source)?;
                record.save_parts_outcome(&run, library, &source_record.before, &failed)
            }
            .map_err(|e| record_update_error(e, &failed))
        });
        if not_made > 0 {
            warnings.push(format!(
                "{} not made; {} lines stay in {}.",
                crate::import_ui::count(not_made, "new note", "new notes"),
                if not_made == 1 { "its" } else { "their" },
                source.name,
            ));
        }
        if !failed.is_empty() {
            warnings.push(format!(
                "{} not written; the lines meant for {} stay in {}.",
                crate::import_ui::count(failed.len(), "note", "notes"),
                if failed.len() == 1 { "it" } else { "them" },
                source.name,
            ));
        }
        let cuts = after.as_ref().is_ok_and(Option::is_some);
        let source_written = after.as_ref().ok().and_then(Option::as_ref).filter(|text| {
            commit.is_ok()
                || (record
                    .originals
                    .first()
                    .is_some_and(|o| !o.written.is_empty())
                    && crate::library_pane::read_regular_own_path(&source.path, text.len())
                        .is_ok_and(|actual| actual == text.as_bytes()))
        });
        if let Err(why) = &commit {
            let what = if source_written.is_some() {
                "The record could not be marked done"
            } else {
                "The record could not be updated"
            };
            warnings.push(format!("{what}: {}.", why.trim_end_matches('.')));
        }
        let (status, detail) = if let Some(text) = source_written {
            written.push(source.path.clone());
            let lines = line_count(&source.text).saturating_sub(line_count(text));
            (
                Status::Written,
                format!(
                    "−{} · written",
                    crate::import_ui::count(lines, "line", "lines")
                ),
            )
        } else if let Err(why) = commit.as_ref() {
            (Status::Failed, format!("Not written: {why}"))
        } else if let Err(why) = after {
            (Status::Failed, format!("Not written: {why}"))
        } else {
            (Status::Kept, "Left whole · no lines removed".into())
        };
        rows.push(ReportRow {
            name: source.name.clone(),
            status,
            detail,
        });
        if commit.is_ok() && !cuts {
            record.state = runs::State::Done;
            if let Err(why) = record.close(&run, library) {
                warnings.push(format!("The record could not be marked done: {why}."));
            }
        }
        Ok(WrittenParts {
            report: Report {
                title: report_title(counts),
                warning: warnings.join(" "),
                rows,
                run,
                undo_refusal: None,
            },
            reload: parts_reload_paths(&written, &self.tabs),
            library: new_notes
                .then(|| crate::library_pane::read_library_for_commit(library))
                .flatten(),
            revision: self.revision,
        })
    }

    /// The plan's new notes that will be made, each proved, with its path beside the source,
    /// and the library file that lists the source, where their link lines go (3.4). A source
    /// the library does not list gets notes beside it and no line; so does one listed in more
    /// than one place when the window was not opened from one of them (`group`, the library
    /// file of the row it was opened from), and then the third value says so (review of #51,
    /// 14). The folder is the source's own, resolved: a source reached through `..` or a link
    /// gets its notes in the folder it is in (review of #51, 13).
    fn parts_new_notes(
        &self,
        plan: &Plan,
        source: &File,
        library: &Path,
        group: Option<&Path>,
    ) -> Result<NewNotes, Refusal> {
        let folder = source.path.parent().map(canonical_or_absolute);
        let mut places: Vec<(PathBuf, Vec<String>)> = Vec::new();
        let listing = crate::library_pane::read_parts_listing(library).ok_or_else(|| {
            "The library changed or could not be read in full while checking where the new notes go. Try Apply again".to_string()
        })?;
        for (g, e) in listing.entries() {
            let place = (g.file.clone(), e.sections.clone());
            if crate::library_pane::same_note(&e.path, &source.path)
                && group.is_none_or(|f| same_path(f, &g.file))
                && !places
                    .iter()
                    .any(|(f, s)| same_path(f, &place.0) && *s == place.1)
            {
                places.push(place);
            }
        }
        let (listing, unlisted) = match places.len() {
            0 | 1 => (places.pop(), None),
            _ => (
                None,
                Some(format!(
                    "The new notes are made but not listed: {} is listed in more than one place in the library. Add them where you want them.",
                    source.name
                )),
            ),
        };
        let mut making = Vec::new();
        for (row, note) in plan.new_notes() {
            let failed = || failed_proof_named(&note.file_name);
            let Some(edit) = plan.compose_new_note(row).map_err(|_| failed())? else {
                continue;
            };
            plan.prove_new_note(row, &edit.file_name, &edit.text)
                .map_err(|_| failed())?;
            let folder = folder
                .as_ref()
                .ok_or_else(|| format!("{} has no folder to make notes in", source.name))?;
            // A Markdown file in the library folder itself is read as a group of the library,
            // not as a note (as "New note" refuses a `home:` that is the library folder).
            if super::library_write::same_folder(folder, library) {
                return Err(Refusal::from(format!(
                    "{} is in the library folder itself, where a new note would be read as a group. Move it into a folder of its own, or untick the new notes",
                    source.name
                )));
            }
            let path = folder.join(&edit.file_name);
            let link = listing.as_ref().map(|(_, sections)| {
                let link = crate::library_pane::link_path(library, &path);
                let title = note.words.trim().replace(['[', ']'], "");
                runs::Link {
                    line: mdshared_app::library::link_line(&title, &link),
                    path: link,
                    title,
                    sections: sections.clone(),
                }
            });
            making.push(Making {
                row,
                parts: edit.placed.parts().len(),
                edit,
                path,
                link,
            });
        }
        Ok((making, listing.map(|(file, _)| file), unlisted))
    }
}

fn parts_file_free(path: &Path, unsaved: &[PathBuf]) -> Result<(), String> {
    if let Some(tab) = unsaved
        .iter()
        .find(|tab| crate::recycle::same_file(tab, path))
    {
        return Err(strings::library_unsaved(&tab.display().to_string()));
    }
    Ok(())
}

struct PartsLinks<'a> {
    library: &'a Path,
    unsaved: &'a [PathBuf],
    after_links: &'a mut dyn FnMut() -> Result<(), String>,
    written: usize,
}

impl runs::Gate for PartsLinks<'_> {
    fn add_links(&mut self, path: &Path, links: &[runs::Link]) -> Result<(), String> {
        self.add_links_read(path, links).map(|_| ())
    }

    fn add_links_read(
        &mut self,
        path: &Path,
        links: &[runs::Link],
    ) -> Result<Option<runs::LinksAdded>, String> {
        parts_file_free(path, self.unsaved)?;
        let result = super::super::plan_write::add_links_on_disk(path, links, self.library, None)?;
        self.written = links.len();
        #[cfg(test)]
        super::super::plan_write::AFTER_LINKS.with(|slot| {
            if let Some(after) = slot.borrow_mut().take() {
                after();
            }
        });
        (self.after_links)()?;
        Ok(result)
    }

    fn remove_links(
        &mut self,
        _: &Path,
        _: &[runs::LinkRemoval],
        _: &[Vec<String>],
    ) -> Result<(), String> {
        Err("Filing only adds links.".into())
    }
}

fn body(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// The toolkit proves at least one whitespace-folded occurrence outside an opaque block.
/// Its receipt cannot identify that occurrence. Require every folded occurrence to be exact,
/// so a verbatim copy in a hidden block cannot vouch for a different visible copy.
fn exact_duplicate(
    source: &mdshared_app::split::Text,
    range: std::ops::Range<usize>,
    destination: &str,
) -> bool {
    use mdshared_app::split::{Lines, Text, line_count};
    let destination = Text::new(body(destination));
    let Some(source_lines) = range
        .map(|i| source.as_str().get(source.line_range(i)))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let target_lines = (0..line_count(&destination))
        .filter_map(|i| destination.as_str().get(destination.line_range(i)))
        .collect::<Vec<_>>();
    let exact = line_matches(&source_lines, &target_lines);
    if exact == 0 {
        return false;
    }
    let folded_source = source_lines
        .iter()
        .map(|s| s.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>();
    let folded_target = target_lines
        .iter()
        .map(|s| s.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>();
    exact == line_matches(&folded_source, &folded_target)
}

/// Count overlapping occurrences in linear time, using the pattern's prefix lengths.
fn line_matches(pattern: &[&str], text: &[&str]) -> usize {
    if pattern.is_empty() || pattern.len() > text.len() {
        return 0;
    }
    let mut prefixes = vec![0; pattern.len()];
    let advance = |mut matched: usize, line: &str, prefixes: &[usize]| {
        while matched > 0 && pattern[matched] != line {
            matched = prefixes[matched - 1];
        }
        matched + usize::from(pattern[matched] == line)
    };
    for i in 1..pattern.len() {
        prefixes[i] = advance(prefixes[i - 1], pattern[i], &prefixes);
    }
    let mut matched = 0;
    let mut count = 0;
    for line in text {
        matched = advance(matched, line, &prefixes);
        if matched == pattern.len() {
            count += 1;
            matched = prefixes[matched - 1];
        }
    }
    count
}

fn record_body(text: &str, original_had_bom: bool) -> &str {
    // A cut can expose an ordinary U+FEFF as the first character. Only the original
    // byte order mark is represented by the record's `bom` flag.
    if original_had_bom { body(text) } else { text }
}

fn original(file: &File, after: &str) -> RewriteFile {
    let bom = file.text.starts_with('\u{feff}');
    RewriteFile {
        path: file.path.clone(),
        before: record_body(&file.text, bom).into(),
        after: record_body(after, bom).into(),
        bom,
    }
}

fn verify_bytes(file: &File) -> Result<(), String> {
    let changed = || format!("{} changed since it was read.", file.name);
    let meta = std::fs::symlink_metadata(&file.path).map_err(|_| changed())?;
    if !meta.is_file() || meta.len() != file.text.len() as u64 {
        return Err(changed());
    }
    #[cfg(test)]
    descriptor_tests::after_metadata();
    let loaded = crate::library_pane::read_regular_own_path(&file.path, file.text.len())
        .map_err(|_| changed())?;
    if loaded != file.text.as_bytes() {
        return Err(changed());
    }
    Ok(())
}

fn check_writable(file: &File) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(&file.path)
        .map_err(|_| format!("{} could not be checked.", file.name))?;
    if !meta.is_file() {
        return Err(format!("{} is not a writable regular file.", file.name));
    }
    if meta.permissions().readonly() {
        return Err(format!("{} is read-only.", file.name));
    }
    Ok(())
}

fn checked_write(file: &File, after: &str) -> Result<(), String> {
    verify_bytes(file)?;
    if after != file.text && files::replace(&file.path, after.as_bytes()).is_err() {
        // Explain the failure in this task's words, without adding a path.
        verify_bytes(file)?;
        check_writable(file)?;
        return Err(format!("{} could not be replaced.", file.name));
    }
    Ok(())
}

/// Why a new note was not made, in the report's words. A drive with neither a rename that
/// refuses a taken name nor hard links cannot make a file without the risk of writing over one
/// made there at the same moment, so the toolkit makes none (`Unsupported`, #371).
fn why_not_made(name: &str, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("there is now a {name} in the folder"),
        std::io::ErrorKind::Unsupported => format!(
            "this drive cannot make {name} without the risk of writing over a file made there at the same moment"
        ),
        _ => format!("{name} could not be made: {e}"),
    }
}

fn failed_proof(file: &File) -> String {
    failed_proof_named(&file.name)
}

fn failed_proof_named(name: &str) -> String {
    format!("{name} did not pass the check of its proposed text.")
}

/// The source lines of a receipt's parts, one-based and inclusive, for the record.
fn ranges_of(plan: &Plan, placed: &PlacedParts) -> Vec<(usize, usize)> {
    placed
        .parts()
        .iter()
        .filter_map(|&i| plan.parts().get(i))
        .map(|p| (p.range.start + 1, p.range.end))
        .collect()
}

fn kept_ranges<'a>(
    plan: &'a Plan,
    take: bool,
    placed: &'a PlacedParts,
) -> impl Iterator<Item = (usize, usize)> + Clone + 'a {
    placed
        .parts()
        .iter()
        .filter_map(move |&i| plan.parts().get(i))
        .filter(move |part| !take || part.keep_in_source())
        .map(|part| (part.range.start + 1, part.range.end))
}

fn with_kept(mut detail: String, ranges: impl Iterator<Item = (usize, usize)>) -> String {
    let ranges: Vec<_> = ranges.collect();
    let label = match ranges.as_slice() {
        [] => return detail,
        [(first, last)] if first == last => "line",
        _ => "lines",
    };
    let lines = ranges
        .into_iter()
        .map(|(first, last)| crate::parts_ui::range_text(&(first - 1..last)))
        .collect::<Vec<_>>()
        .join(", ");
    detail.push_str(&format!(" · Kept in source ({label} {lines})"));
    detail
}

fn source_edit(
    plan: &Plan,
    source: &File,
    remove: bool,
    receipts: &[PlacedParts],
) -> Result<Option<String>, String> {
    let next = plan
        .compose_source(remove, receipts)
        .map_err(|_| failed_proof(source))?;
    if let Some(text) = &next {
        plan.prove_source(receipts, text)
            .map_err(|_| failed_proof(source))?;
    }
    Ok(next)
}

fn record_update_error(error: std::io::Error, failed: &[PathBuf]) -> String {
    let mut why = error.to_string();
    for path in failed {
        if let Some(name) = path.file_name() {
            why = why.replace(path.to_string_lossy().as_ref(), &name.to_string_lossy());
        }
    }
    why
}

fn line_count(text: &str) -> usize {
    use mdshared_app::split::{Text, line_count};
    line_count(&Text::new(body(text)))
}

fn report_title((parts, notes, heads, new): (usize, usize, usize, usize)) -> String {
    use crate::import_ui::count;
    if parts == 0 {
        return "No parts filed".into();
    }
    let mut title = format!(
        "{} filed into {}",
        count(parts, "part", "parts"),
        count(notes, "note", "notes")
    );
    if new > 0 {
        title.push_str(&format!(" ({new} new)"));
    }
    if heads > 0 {
        title.push_str(&format!(
            ", with {}",
            count(heads, "new heading", "new headings")
        ));
    }
    title
}

/// Only holds the scratch files a filing shot removes.
struct PartsShotBin(PathBuf);

impl crate::recycle::RecycleBin for PartsShotBin {
    fn bin_refusal(&self, _: &Path) -> Option<crate::platform::BinRefusal> {
        None
    }

    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        let name = path.file_name().ok_or("the fixture file has no name")?;
        std::fs::create_dir_all(&self.0).map_err(|e| e.to_string())?;
        crate::docs::move_no_replace(path, &self.0.join(name)).map_err(|e| e.to_string())
    }

    fn open(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        false
    }
}

/// A fixture bin that refuses the note and puts a directory in the run record's place.
struct BinThatLosesTheRecord(PathBuf);

impl crate::recycle::RecycleBin for BinThatLosesTheRecord {
    fn bin_refusal(&self, _: &Path) -> Option<crate::platform::BinRefusal> {
        None
    }

    fn recycle(&mut self, _: &Path) -> Result<(), String> {
        std::fs::rename(&self.0, self.0.with_extension("parked")).map_err(|e| e.to_string())?;
        std::fs::create_dir(&self.0).map_err(|e| e.to_string())?;
        Err("the bin is busy".into())
    }

    fn open(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        false
    }
}

impl App {
    /// Shot-only fixture. Use a fresh subfolder of the explicit scratch settings, never
    /// the configured library or a real document. Exercise the writer and undo themselves.
    pub(super) fn parts_report_demo(&mut self, name: &str) -> bool {
        if self.args.shot.is_none() || !self.args.no_session || self.session_path.is_some() {
            return false;
        }
        let made = (|| -> Option<_> {
            let dir = self.settings_override.as_ref()?.parent()?;
            let dir = canonical_or_absolute(dir).join("parts-report-fixture");
            std::fs::create_dir(&dir).ok()?;
            let library = dir.join("library");
            std::fs::create_dir(&library).ok()?;
            let new = name.ends_with("-new");
            // New notes are made beside the source, in a folder of notes the group lists.
            let notes = if new {
                library.join("notes")
            } else {
                library.clone()
            };
            if new {
                std::fs::create_dir(&notes).ok()?;
                std::fs::write(notes.join("shopping.md"), "# Shopping\n").ok()?;
                std::fs::write(
                    library.join("Recipes.md"),
                    "# Recipes\n\n- [Uncategorized](notes/uncategorized.md)\n- [Pasta](notes/pasta.md)\n",
                )
                .ok()?;
            }
            let (plan, mut input) =
                crate::parts_ui::demo(if name == "parts-review-whitespace-match" {
                    name
                } else if new {
                    "parts-report-new"
                } else {
                    "parts-review"
                })?;
            if name == "parts-report-copy-source-changed" {
                input.take = false;
            }
            for file in std::iter::once(&mut input.source).chain(&mut input.notes) {
                file.path = notes.join(&file.name);
                std::fs::write(&file.path, &file.text).ok()?;
            }
            Some((dir, plan, input))
        })();
        let Some((dir, plan, input)) = made else {
            return false;
        };
        let paths: Vec<_> = input.notes.iter().map(|n| n.path.clone()).collect();
        let source = input.source.path.clone();
        let system_bin =
            std::mem::replace(&mut self.recycle, Box::new(PartsShotBin(dir.join("bin"))));
        let settings = self.settings_override.replace(dir.join("settings.ini"));
        let library_pref = std::mem::take(&mut self.docs.prefs.library_dir);
        let records = dir.join("library").join(".runs");
        let parked = records.with_extension("parked");
        if name.ends_with("-new") {
            self.library_rows();
        }
        self.parts_open_review(plan, input);
        if name == "parts-report-keep-new"
            && let Some(card) = self.parts_review.as_mut()
        {
            card.toggle_keep(crate::parts_ui::RowId::Part(0));
            card.toggle_keep(crate::parts_ui::RowId::Part(2));
        }
        self.parts_apply_with(|step| {
            match step {
                Step::Note(i)
                    if name == "parts-report-none" || (name == "parts-report-failed" && i == 1) =>
                {
                    std::fs::write(&paths[i], "# Edited after the run started\n")
                        .map_err(|e| e.to_string())?;
                }
                Step::SaveOutcome if name == "parts-report-record-failed" => {
                    std::fs::rename(&records, &parked).map_err(|e| e.to_string())?;
                    // An existing .runs directory has become unavailable. Keep the original
                    // fixture record separate until the writer has hit the real I/O failure.
                    std::fs::write(&records, "not a directory").map_err(|e| e.to_string())?;
                }
                Step::SaveOutcome if name == "parts-report-copy-source-changed" => {
                    std::fs::write(&source, "# Edited after the run started\n")
                        .map_err(|e| e.to_string())?;
                }
                Step::LinksWritten if name == "parts-report-link-record-failed-new" => {
                    std::fs::rename(&records, &parked).map_err(|e| e.to_string())?;
                    std::fs::write(&records, "not a directory").map_err(|e| e.to_string())?;
                }
                _ => {}
            }
            Ok(())
        });
        if parked.is_dir() {
            let _ = std::fs::remove_file(&records);
            let _ = std::fs::rename(&parked, &records);
        }
        if name.starts_with("parts-undo-")
            && name.ends_with("-new")
            && let Some(path) = self
                .parts_review
                .as_ref()
                .and_then(|c| c.report.as_ref())
                .map(|r| r.run.clone())
        {
            let library = dir.join("library");
            if name == "parts-undo-unread-later-new" {
                let _ = std::fs::write(
                    records.join("9999-01-01T00-00-00Z-parts.json"),
                    "unreadable",
                );
            }
            if name == "parts-undo-dirty-held-new"
                && let Some(note) = runs::load(&path, &library)
                    .and_then(|r| r.notes.into_iter().find(|n| n.created))
            {
                let link = mdshared_app::library::link_line("A second listing", &note.path);
                let _ = std::fs::write(library.join("Other.md"), format!("# Other\n\n{link}\n"));
                let tab = self.docs.open(&note.path);
                self.docs.load_now(tab, None, false);
                self.docs
                    .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None);
            }
            let bin = if name == "parts-undo-permanent-new" {
                Some(std::mem::replace(
                    &mut self.recycle,
                    Box::new(crate::recycle::NoBin),
                ))
            } else {
                None
            };
            let bin = if name == "parts-undo-bin-changed-new" {
                Some(std::mem::replace(
                    &mut self.recycle,
                    Box::new(BinThatLosesTheRecord(path.clone())),
                ))
            } else {
                bin
            };
            self.run_undo_ask(path.clone());
            if name == "parts-undo-recovery-new" {
                if std::fs::write(path.with_extension("undo-intent"), "Interrupted undo\n").is_err()
                {
                    return false;
                }
                self.run_undo(path.clone());
                if self.ui.runs.recovery.is_none()
                    || !self
                        .ui
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.kind == DialogKind::RunUndo)
                {
                    return false;
                }
            }
            if name == "parts-undo-unverified-new" {
                let Some(record) = runs::load(&path, &library) else {
                    return false;
                };
                let Some(file) = record.added.first().map(|entry| &entry.file) else {
                    return false;
                };
                use std::io::Write;
                if std::fs::OpenOptions::new()
                    .append(true)
                    .open(file)
                    .and_then(|mut file| file.write_all(b"\n## Added after filing\n"))
                    .is_err()
                {
                    return false;
                }
                self.run_undo(path.clone());
                if !self
                    .ui
                    .results
                    .replace
                    .outcome
                    .as_ref()
                    .is_some_and(|out| out.title.starts_with("Undo incomplete"))
                {
                    return false;
                }
            }
            if name == "parts-undo-bin-changed-new" {
                self.recycle = Box::new(crate::recycle::NoBin);
                self.run_undo(path.clone());
                if let Some(line) = self
                    .docs
                    .toast_line()
                    .filter(|line| line.text.starts_with("The Recycle Bin changed"))
                {
                    self.args.toasts.push(line.text.to_owned());
                }
            }
            if let Some(bin) = bin {
                self.recycle = bin;
            }
            if name == "parts-undo-lost-record-new" {
                let _ = std::fs::write(&path, "unreadable");
                self.run_undo(path);
            }
        }
        if matches!(
            name,
            "parts-undone"
                | "parts-undo-refused"
                | "parts-undone-new"
                | "parts-undone-record-failed-new"
        ) && let Some(path) = self
            .parts_review
            .as_ref()
            .and_then(|c| c.report.as_ref())
            .map(|r| r.run.clone())
        {
            self.run_undo_ask(path.clone());
            if name == "parts-undo-refused" {
                let _ = std::fs::write(source, "# Edited after the undo question\n");
            }
            let bin = if name == "parts-undone-record-failed-new" {
                Some(std::mem::replace(
                    &mut self.recycle,
                    Box::new(BinThatLosesTheRecord(path.clone())),
                ))
            } else {
                None
            };
            self.run_undo(path);
            if let Some(bin) = bin {
                self.recycle = bin;
            }
        }
        self.recycle = system_bin;
        self.settings_override = settings;
        self.docs.prefs.library_dir = library_pref;
        true
    }
}

#[cfg(test)]
mod descriptor_tests {
    pub(super) fn after_metadata() {
        if let Some(hook) = AFTER_METADATA.with(|slot| slot.take()) {
            hook();
        }
    }

    thread_local! {
        pub(super) static AFTER_METADATA: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    }
}
