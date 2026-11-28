//! File its parts commits one run. Only verified note successes may contribute source cuts.

use super::super::*;
use crate::parts_ui::{File, Report, ReportRow, Review, Status};
use mdshared_app::{
    files, moves,
    parts::{NoteEdit, Plan},
    paths::{canonical_or_absolute, same_path},
    runs::{self, PartsNote, RewriteFile},
    update::sha256_hex,
};

#[cfg(test)]
#[path = "parts_write_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    Note(usize),
    SaveOutcome,
    Source,
    Close,
}

struct Destination {
    index: usize,
    edit: NoteEdit,
    parts: usize,
}

struct Refusal(String);

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self(format!(
            "{}. Nothing was written.",
            why.trim_end_matches('.')
        ))
    }
}

impl App {
    pub(in crate::app) fn parts_apply(&mut self) {
        self.parts_apply_with(|_| Ok(()));
    }

    fn parts_apply_with(&mut self, before: impl FnMut(Step) -> Result<(), String>) {
        let Some(mut card) = self.parts_review.take() else {
            return;
        };
        if card.report.is_none() && card.apply_label().is_some() {
            match self.parts_commit(&card, before) {
                Ok(report) => {
                    // Close the setup, not the report. Its undo uses the same dialog as AI runs.
                    self.task_close();
                    card.owner = None;
                    card.let_go();
                    card.list.set_offset((0., 0.));
                    card.layout_key = None;
                    card.report = Some(report);
                    self.full = true;
                }
                Err(why) => card.write_error = Some(why.0),
            }
            card.tick = card.tick.wrapping_add(1);
        }
        self.parts_review = Some(card);
        self.redraw();
    }

    fn parts_commit(
        &mut self,
        card: &Review,
        mut before: impl FnMut(Step) -> Result<(), String>,
    ) -> Result<Report, Refusal> {
        let library = self
            .library_dir()
            .ok_or_else(|| strings::LIBRARY_NO_FOLDER.to_owned())?;
        let plan = &card.plan;
        let input = &card.files;
        let source = &input.source;
        // Validate the exact input to the request (including BOM and unticked snapshots).
        // Only destinations with ticked parts belong in the record/cap.
        for file in std::iter::once(source).chain(&input.notes) {
            verify_bytes(file)
                .map_err(|why| Refusal(format!("{why} Nothing was written. Ask again.")))?;
            self.parts_file_free(&file.path)?;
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
                let ranges: Vec<_> = plan
                    .parts()
                    .iter()
                    .filter(|p| p.ticked && p.note == Some(index))
                    .map(|p| (p.range.start + 1, p.range.end))
                    .collect();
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
        let all = destinations.iter().map(|d| d.index).collect::<Vec<_>>();
        let preview = source_edit(plan, source, input.take, &all)?;
        if preview.is_some() {
            check_writable(source)?;
        }
        let source_record = original(source, preview.as_deref().unwrap_or(&source.text));
        before(Step::Start)?;
        let (run, mut record) = runs::start_parts(
            &library,
            &input.instruction,
            card.sent.clone(),
            &source_record,
            &note_records,
        )
        .map_err(|e| format!("Could not start the run: {e}"))?;
        drop(note_records);

        let mut receipts = Vec::new();
        let mut failed = Vec::new();
        let mut rows = Vec::new();
        let mut written = Vec::new();
        let mut counts = (0, 0, 0); // parts, destinations, headings
        for d in destinations {
            let note = &input.notes[d.index];
            let unchanged = note.text == d.edit.text;
            let count = d.parts;
            let headings = d.edit.heading_lines.len();
            let attempt = before(Step::Note(d.index)).and_then(|()| {
                plan.prove_note(d.index, &d.edit.text)
                    .map_err(|_| failed_proof(note))?;
                checked_write(note, &d.edit.text)
            });
            let (status, detail) = match attempt {
                Ok(()) => {
                    // At this pin the toolkit uses note indices as receipts, including a
                    // verified duplicate whose destination already had the lines.
                    receipts.push(d.index);
                    counts.0 += count;
                    counts.1 += 1;
                    counts.2 += headings;
                    if unchanged {
                        (
                            Status::Kept,
                            "Already held these lines · not rewritten".into(),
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
                            format!(
                                "+{}{heads} · written",
                                crate::import_ui::count(lines, "line", "lines")
                            ),
                        )
                    }
                }
                Err(why) => {
                    failed.push(note.path.clone());
                    (
                        Status::Failed,
                        format!(
                            "Not written: {why}. {} kept in {}.",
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
        let after = source_edit(plan, source, input.take, &receipts);
        let source_text = after
            .as_ref()
            .ok()
            .and_then(|s| s.as_deref())
            .unwrap_or(&source.text);
        let save = before(Step::SaveOutcome).and_then(|()| {
            record
                .save_parts_outcome(
                    &run,
                    &library,
                    record_body(source_text, source_record.bom),
                    &failed,
                )
                .map_err(|e| e.to_string())
        });
        let mut warnings = Vec::new();
        if !failed.is_empty() {
            warnings.push(format!(
                "{} not written; those parts were kept in {}.",
                crate::import_ui::count(failed.len(), "note", "notes"),
                source.name
            ));
        }
        let (status, detail) = match (&save, after) {
            (Err(why), _) => {
                warnings.push(format!("The record could not be updated: {why}."));
                (
                    Status::Kept,
                    "Not written because the record could not be updated · lines kept".into(),
                )
            }
            (Ok(()), Err(why)) => (Status::Failed, format!("{why} The source was not written.")),
            (Ok(()), Ok(None)) => (Status::Kept, "Left whole · no lines removed".into()),
            (Ok(()), Ok(Some(text))) => {
                let attempt = before(Step::Source).and_then(|()| {
                    plan.prove_source(&receipts, &text)
                        .map_err(|_| failed_proof(source))?;
                    checked_write(source, &text)
                });
                match attempt {
                    Ok(()) => {
                        written.push(source.path.clone());
                        let lines = line_count(&source.text).saturating_sub(line_count(&text));
                        (
                            Status::Written,
                            format!(
                                "−{} · written",
                                crate::import_ui::count(lines, "line", "lines")
                            ),
                        )
                    }
                    Err(why) => {
                        warnings.push(format!(
                            "{} could not be written. No lines were removed by this run.",
                            source.name
                        ));
                        (Status::Failed, format!("Not written: {why}"))
                    }
                }
            }
        };
        rows.push(ReportRow {
            name: source.name.clone(),
            status,
            detail,
        });
        if save.is_ok() {
            record.state = runs::State::Done;
            if let Err(why) = before(Step::Close)
                .and_then(|()| record.close(&run, &library).map_err(|e| e.to_string()))
            {
                warnings.push(format!("The record could not be marked done: {why}."));
            }
        }
        self.parts_refresh_tabs(&written);
        Ok(Report {
            title: report_title(counts),
            warning: warnings.join(" "),
            rows,
            run,
        })
    }

    pub(in crate::app) fn parts_file_free(&self, path: &Path) -> Result<(), String> {
        let target = canonical_or_absolute(path);
        if let Some(tab) = self.docs.tabs.iter().find(|tab| {
            tab.has_changes()
                && tab.path.as_deref().is_some_and(|p| {
                    same_path(p, path) || same_path(&canonical_or_absolute(p), &target)
                })
        }) {
            return Err(strings::library_unsaved(&tab.name()));
        }
        Ok(())
    }

    pub(in crate::app) fn parts_refresh_tabs(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let paths: Vec<_> = paths.iter().map(|p| canonical_or_absolute(p)).collect();
        // Explicitly reload even if old and new have equal length and mtime (e.g. coarse
        // filesystem stamps). Never reload over a tab with changes not saved.
        for i in 0..self.docs.tabs.len() {
            let tab = &self.docs.tabs[i];
            if !tab.has_changes()
                && tab.path.as_deref().is_some_and(|p| {
                    let p = canonical_or_absolute(p);
                    paths.iter().any(|target| same_path(&p, target))
                })
            {
                self.docs.start_load(i);
            }
        }
    }
}

fn body(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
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
    let loaded = files::read_stable(&file.path, file.text.len()).map_err(|_| changed())?;
    if sha256_hex(&loaded.bytes) != sha256_hex(file.text.as_bytes()) {
        return Err(changed());
    }
    Ok(())
}

fn check_writable(file: &File) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(&file.path)
        .map_err(|e| format!("{} could not be checked: {e}.", file.name))?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(format!("{} is not a writable regular file.", file.name));
    }
    Ok(())
}

fn checked_write(file: &File, after: &str) -> Result<(), String> {
    verify_bytes(file)?;
    if after != file.text {
        moves::rewrite_note(&file.path, &file.text, after)?;
    }
    Ok(())
}

fn failed_proof(file: &File) -> String {
    format!("{} did not pass the check of its proposed text.", file.name)
}

fn source_edit(
    plan: &Plan,
    source: &File,
    remove: bool,
    receipts: &[usize],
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

fn line_count(text: &str) -> usize {
    use mdshared_app::split::{Text, line_count};
    line_count(&Text::new(body(text)))
}

fn report_title((parts, notes, heads): (usize, usize, usize)) -> String {
    use crate::import_ui::count;
    if parts == 0 {
        return "No parts filed".into();
    }
    let mut title = format!(
        "{} filed into {}",
        count(parts, "part", "parts"),
        count(notes, "note", "notes")
    );
    if heads > 0 {
        title.push_str(&format!(
            ", with {}",
            count(heads, "new heading", "new headings")
        ));
    }
    title
}

pub(super) fn report_demo(failed: bool) -> Report {
    let row = |name: &str, status, detail: &str| ReportRow {
        name: name.into(),
        status,
        detail: detail.into(),
    };
    let mut rows = vec![
        row(
            "pasta.md",
            Status::Written,
            "+23 lines, 1 new heading · written",
        ),
        row("bread.md", Status::Written, "+7 lines · written"),
    ];
    if failed {
        rows.push(row(
            "soups.md",
            Status::Failed,
            "Not written: the file is read-only. 1 part kept in uncategorized.md.",
        ));
    }
    rows.push(row(
        "uncategorized.md",
        Status::Written,
        "−24 lines · written",
    ));
    Report {
        title: report_title((4, 2, 1)),
        warning: if failed {
            "1 note not written; its part was kept in uncategorized.md.".into()
        } else {
            String::new()
        },
        rows,
        // Demos never write a record or point to the user's records.
        run: PathBuf::new(),
    }
}
