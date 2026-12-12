//! Replace in files, as the results panel shows it. The core is `mdedit_core::replace_files`; this
//! module holds the shell's part of it:
//!
//! - the replacement box and the buttons in the panel's title row (`draw_head`);
//! - the three steps, each on a worker thread (`Job`) with a progress count the panel shows:
//!   a plan, the confirmation (`Confirm`, drawn as a dialog by `draw_confirm`), the apply, and
//!   after it a report (`Outcome`) that replaces the panel's matches and keeps what Undo replace
//!   needs, until the next search, the folder changes, or the panel closes;
//! - the strings and the rows of the report.
//!
//! Nothing here exists until a folder search has run: the state is empty at launch. What the
//! window does with a finished step (open the dialog, reload the tabs) is in `app/replace_files.rs`.

use crate::app::Wake;
use crate::chrome::{Ctx, draw_field, glyph};
use crate::docs::Waker;
use crate::ui::{BarField, DialogKind, Hit, Scroller, Ui};
use mdedit_core::find::Query;
use mdedit_core::load::LoadOptions;
use mdedit_core::replace_files::{
    self, ApplyOptions, Plan, PlanOptions, Report, RevertReport, Source,
};
use mdshared_ui::check::{TICK, Tick, draw_tick};
use mdshared_ui::gfx::{Face, Rect, mix};
use mdshared_ui::overlay::{
    DIALOG_FOOTER, DIALOG_PAD, dialog_button_w, dialog_card, draw_backdrop, draw_dialog_button,
    draw_dialog_card,
};
use mdshared_ui::scroll::{draw_scrollbar, scrollbar};
use mdshared_ui::textfield::TextField;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The progress wakes the window at most this often.
const WAKE_EVERY: Duration = Duration::from_millis(40);
/// A row of the confirmation's list and of the report.
pub const CONFIRM_ROW: f32 = 30.0;
pub const OUTCOME_ROW: f32 = 25.0;
const OUTCOME_ROW_H: f32 = 23.0;
const PREVIEW_H: f32 = 96.0;
const OPTIONS_H: f32 = 30.0;
/// The most of the title row the controls take, and the least the title keeps.
const BOX_MAX: f32 = 220.0;
const BOX_MIN: f32 = 110.0;
const TITLE_MIN: f32 = 220.0;
/// The room between the title's end and the first control (`results.rs` draws the title).
pub const TITLE_GAP: f32 = 12.0;
const CTRL_H: f32 = 26.0;

/// Whether "File its parts from this note…", `w` wide, fits at the left of a button starting at
/// `undo_x` with the title, from `left`, still its [`TITLE_MIN`] and the gap after it.
fn next_fits(undo_x: f32, w: f32, left: f32) -> bool {
    undo_x - 8.0 - w - TITLE_GAP - (left + TITLE_MIN) >= 0.0
}

/// What the panel searched: enough to plan the same replacement.
#[derive(Clone)]
pub struct Searched {
    pub root: PathBuf,
    pub query: Query,
    pub load: LoadOptions,
    /// The kinds of file the search looked in.
    pub filter: mdedit_core::search::NameFilter,
}

/// A step running on a worker thread. The window reads its progress and takes its result; the
/// worker wakes the window as it goes.
pub struct Job<T> {
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    cancel: Arc<AtomicBool>,
    done: Arc<Mutex<Option<T>>>,
}

impl<T: Send + 'static> Job<T> {
    fn start(
        wake: Waker,
        work: impl FnOnce(&AtomicBool, &dyn Fn(usize, usize)) -> T + Send + 'static,
    ) -> Job<T> {
        let job = Job {
            progress: Arc::new((AtomicUsize::new(0), AtomicUsize::new(0))),
            cancel: Arc::new(AtomicBool::new(false)),
            done: Arc::new(Mutex::new(None)),
        };
        let (progress, cancel, done) = (job.progress.clone(), job.cancel.clone(), job.done.clone());
        std::thread::spawn(move || {
            let woke = Cell::new(Instant::now());
            let wake_now = wake.clone();
            let report = |at: usize, of: usize| {
                progress.0.store(at, Ordering::Relaxed);
                progress.1.store(of, Ordering::Relaxed);
                if woke.get().elapsed() >= WAKE_EVERY {
                    woke.set(Instant::now());
                    wake_now(Wake::Results);
                }
            };
            let out = work(&cancel, &report);
            *done.lock().unwrap() = Some(out);
            wake(Wake::Results);
        });
        job
    }

    pub fn progress(&self) -> (usize, usize) {
        (
            self.progress.0.load(Ordering::Relaxed),
            self.progress.1.load(Ordering::Relaxed),
        )
    }

    fn take(&self) -> Option<T> {
        self.done.lock().unwrap().take()
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub enum Phase {
    Idle,
    Planning(Job<Plan>),
    Applying(Job<Report>),
    Reverting(Job<RevertReport>),
}

/// A step that finished, for the window to act on.
pub enum Finished {
    Plan(Plan),
    Applied(Report),
    Reverted(RevertReport),
}

/// One row of what the panel shows after a replace or an undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutRow {
    Heading(String),
    Changed { name: String, count: usize },
    Skipped { name: String, why: String },
    Failed { name: String, why: String },
}

/// What the panel shows in place of the matches after a replace or an undo.
pub struct Outcome {
    pub title: String,
    pub rows: Vec<OutRow>,
    /// Kept for Undo replace; `None` once it was undone (or for the report of an undo).
    pub report: Option<Report>,
    /// The record of a written plan: "Undo this run" is offered while it is there.
    pub run: Option<PathBuf>,
    /// A note this report offers File its parts from ("File its parts from this note…"): the
    /// next task's source, a link and not a mode (`docs/ai-tasks-next-plan.md` 4.5, 1).
    pub next: Option<PathBuf>,
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .ok()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(path)
        .display()
        .to_string()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// " · 2 skipped · 1 failed · stopped" for the title of a report.
fn tail(skipped: usize, failed: usize, stopped: bool) -> String {
    let mut s = String::new();
    if skipped > 0 {
        s.push_str(&format!(" \u{00B7} {skipped} skipped"));
    }
    if failed > 0 {
        s.push_str(&format!(" \u{00B7} {failed} failed"));
    }
    if stopped {
        s.push_str(" \u{00B7} stopped");
    }
    s
}

fn problems(
    rows: &mut Vec<OutRow>,
    root: &Path,
    skipped: &[(PathBuf, String)],
    failed: &[(PathBuf, String)],
) {
    if !skipped.is_empty() {
        rows.push(OutRow::Heading(format!("Skipped ({})", skipped.len())));
        rows.extend(skipped.iter().map(|(p, why)| OutRow::Skipped {
            name: rel(root, p),
            why: why.clone(),
        }));
    }
    if !failed.is_empty() {
        rows.push(OutRow::Heading(format!("Failed ({})", failed.len())));
        rows.extend(failed.iter().map(|(p, why)| OutRow::Failed {
            name: rel(root, p),
            why: why.clone(),
        }));
    }
}

/// The files that went with a moved note, or back with it, because only it linked to them
/// (D-091), under `head`.
fn move_carried(
    rows: &mut Vec<OutRow>,
    report: &mdedit_core::moves::Report,
    shown: &dyn Fn(&Path) -> String,
    head: &str,
) {
    if report.carried.is_empty() {
        return;
    }
    rows.push(OutRow::Heading(format!(
        "{head} ({})",
        report.carried.len()
    )));
    rows.extend(report.carried.iter().map(|(from, to)| OutRow::Changed {
        name: format!("{} \u{2192} {}", shown(from), shown(to)),
        count: 0,
    }));
}

/// What a move or its undo could not do, each file with its reason: the files that did not move,
/// the ones a rollback put back and the ones it could not, the copies left in two places, and a
/// record that could not be closed.
fn move_problems(
    rows: &mut Vec<OutRow>,
    report: &mdedit_core::moves::Report,
    shown: &dyn Fn(&Path) -> String,
) {
    let mut list = |head: &str, items: &[mdedit_core::runs::Failure]| {
        if !items.is_empty() {
            rows.push(OutRow::Heading(format!("{head} ({})", items.len())));
            rows.extend(items.iter().map(|f| OutRow::Failed {
                name: shown(&f.path),
                why: f.why.clone(),
            }));
        }
    };
    list("Not moved", &report.failed);
    list("Could not be put back", &report.not_put_back);
    list("In two places", &report.leftovers);
    if !report.put_back.is_empty() {
        rows.push(OutRow::Heading(format!(
            "Put back where they were ({})",
            report.put_back.len()
        )));
        rows.extend(report.put_back.iter().map(|p| OutRow::Skipped {
            name: shown(p),
            why: "put back".to_string(),
        }));
    }
    if let Some(why) = &report.close_error {
        rows.push(OutRow::Failed {
            name: "the record".to_string(),
            why: why.clone(),
        });
    }
}

impl Outcome {
    /// What the button of [`Outcome::next`] says.
    pub fn next_label(&self) -> String {
        "File its parts from this note\u{2026}".to_string()
    }

    /// The report of an apply. Failures are listed, never left out.
    pub fn applied(report: Report, root: &Path) -> Outcome {
        let title = format!(
            "{}{}",
            if report.changed.is_empty() {
                "Nothing was replaced".to_string()
            } else {
                format!(
                    "Replaced {} in {}",
                    plural(report.replacements, "occurrence", "occurrences"),
                    plural(report.changed.len(), "file", "files")
                )
            },
            tail(
                report.skipped.len(),
                report.failures.len(),
                report.cancelled
            )
        );
        let mut rows = Vec::new();
        if !report.changed.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Changed ({})",
                report.changed.len()
            )));
        }
        rows.extend(report.changed.iter().map(|c| OutRow::Changed {
            name: rel(root, &c.path),
            count: c.replacements,
        }));
        problems(&mut rows, root, &report.skipped, &report.failures);
        Outcome {
            title,
            rows,
            report: Some(report),
            run: None,
            next: None,
        }
    }

    /// The report of an undo.
    pub fn reverted(done: &RevertReport, root: &Path) -> Outcome {
        let title = format!(
            "{}{}",
            if done.restored.is_empty() {
                "Nothing was put back".to_string()
            } else {
                format!("Put back {}", plural(done.restored.len(), "file", "files"))
            },
            tail(done.skipped.len(), done.failures.len(), done.cancelled)
        );
        let mut rows = Vec::new();
        if !done.restored.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Restored ({})",
                done.restored.len()
            )));
        }
        rows.extend(done.restored.iter().map(|p| OutRow::Changed {
            name: rel(root, p),
            count: 0,
        }));
        problems(&mut rows, root, &done.skipped, &done.failures);
        Outcome {
            title,
            rows,
            report: None,
            run: None,
            next: None,
        }
    }

    /// The report of a plan's write: what was written, what was left out, and the way to undo
    /// the run.
    pub fn run(report: &mdedit_core::runs::Report, library: &Path) -> Outcome {
        let root = library;
        let state = report.state();
        let mut rows = Vec::new();
        if let Some(why) = &report.start_error {
            return Outcome {
                title: why.clone(),
                rows: vec![OutRow::Failed {
                    name: String::new(),
                    why: why
                        .trim_start_matches("The run could not start: ")
                        .to_string(),
                }],
                report: None,
                run: None,
                next: None,
            };
        }
        if !report.notes_written.is_empty() || !report.notes_present.is_empty() {
            let mut written = report.notes_written.clone();
            written.extend(report.notes_present.iter().cloned());
            rows.push(OutRow::Heading(format!("Written ({})", written.len())));
            rows.extend(written.iter().map(|p| OutRow::Changed {
                name: rel(root, p),
                count: 0,
            }));
        }
        if !report.pictures_written.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Pictures ({})",
                report.pictures_written.len()
            )));
            rows.extend(report.pictures_written.iter().map(|p| OutRow::Changed {
                name: rel(root, p),
                count: 0,
            }));
        }
        let mut left_out: Vec<(PathBuf, String)> = Vec::new();
        left_out.extend(
            report
                .note_failures
                .iter()
                .map(|f| (f.path.clone(), f.why.clone())),
        );
        left_out.extend(
            report
                .check_failures
                .iter()
                .map(|f| (f.path.clone(), f.why.clone())),
        );
        left_out.extend(
            report
                .folder_failures
                .iter()
                .map(|f| (f.path.clone(), f.why.clone())),
        );
        left_out.extend(
            report
                .picture_failures
                .iter()
                .map(|f| (f.path.clone(), f.why.clone())),
        );
        if let Some(f) = &report.group_failure {
            left_out.push((f.path.clone(), f.why.clone()));
        }
        left_out.extend(
            report
                .link_failures
                .iter()
                .map(|f| (f.path.clone(), f.why.clone())),
        );
        if let Some(why) = &report.close_error {
            rows.push(OutRow::Failed {
                name: "the record".to_string(),
                why: why.clone(),
            });
        }
        if !left_out.is_empty() {
            rows.push(OutRow::Heading(format!("Left out ({})", left_out.len())));
            rows.extend(left_out.into_iter().map(|(path, why)| OutRow::Failed {
                name: rel(root, &path),
                why,
            }));
        }
        let written = report.notes();
        let mut title = if written == 0 {
            "No note was written".to_string()
        } else {
            format!("Wrote {}", plural(written, "note", "notes"))
        };
        if let Some(state) = state {
            title.push_str(&format!(" \u{00B7} {}", state.as_str()));
        }
        title.push_str(&tail(
            0,
            report.note_failures.len() + report.check_failures.len(),
            false,
        ));
        Outcome {
            title,
            rows,
            report: None,
            run: report.record_path.clone(),
            next: None,
        }
    }

    /// Step 8 in the report of a split (5.4): the original in the Recycle Bin, and, when a library
    /// file lists it, that its line now leads nowhere; or why it stayed where it was.
    pub fn recycled(&mut self, source: &Path, result: &Result<(), String>, listed: &[String]) {
        let name = source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.display().to_string());
        match result {
            Ok(()) => {
                self.title
                    .push_str(" \u{00B7} the original in the Recycle Bin");
                self.rows
                    .push(OutRow::Heading("In the Recycle Bin (1)".to_string()));
                self.rows.push(OutRow::Changed {
                    name: source.display().to_string(),
                    count: 0,
                });
                if !listed.is_empty() {
                    self.rows.push(OutRow::Skipped {
                        name: format!("\u{2018}{name}\u{2019}"),
                        why: format!(
                            "is still listed under {}; it will show as missing.",
                            listed.join(", ")
                        ),
                    });
                }
            }
            Err(why) => {
                self.rows
                    .push(OutRow::Heading("Not in the Recycle Bin (1)".to_string()));
                self.rows.push(OutRow::Failed {
                    name,
                    why: format!("could not be put in the Recycle Bin: {why}. It is where it was."),
                });
            }
        }
    }

    /// The report of an undo of a plan's run.
    pub fn parts_undone(done: &mdedit_core::runs::UndoReport, library: &Path) -> Outcome {
        let mut outcome = Self::undone(done, library);
        // A file the bin would not take is kept, and the run stays to be undone again: not a
        // success (review of #51, 3).
        if done.refusal.is_none() && done.failures.is_empty() && !done.bin_failures.is_empty() {
            outcome.title = format!(
                "The filing is not wholly undone \u{00B7} {} kept, not put in the Recycle Bin. Undo again once the reason is gone.",
                plural(done.bin_failures.len(), "file", "files")
            );
        } else if done.refusal.is_none() && done.failures.is_empty() {
            outcome.title = if let Some(why) = &done.mark_error {
                format!("The record could not be marked undone: {why}")
            } else {
                let removed = done.removed_notes.len();
                if removed == 0 {
                    format!(
                        "Undid the filing · {} put back",
                        plural(done.restored.len(), "file", "files")
                    )
                } else {
                    format!(
                        "Undid the filing · {} put back, {} removed",
                        plural(done.restored.len(), "file", "files"),
                        plural(removed, "new note", "new notes")
                    )
                }
            };
        }
        for row in &mut outcome.rows {
            if let OutRow::Skipped { why, .. } = row
                && why == "changed since, or its place is taken"
            {
                *why = "changed since; undo left any lines filed into this note in place".into();
            }
        }
        outcome
    }

    pub fn undone(done: &mdedit_core::runs::UndoReport, library: &Path) -> Outcome {
        let root = library;
        let mut rows = Vec::new();
        let unverified_links = !done.links_kept.is_empty() && !done.failures.is_empty();
        if let Some(why) = &done.mark_error {
            rows.push(OutRow::Failed {
                name: "the run record".into(),
                why: format!("The record could not be updated: {why}"),
            });
        }
        let held_notes = |rows: &mut Vec<OutRow>| {
            if !done.held_back.is_empty() {
                rows.push(OutRow::Heading(format!(
                    "Kept, because a line in the library still lists them ({})",
                    done.held_back.len()
                )));
                rows.extend(done.held_back.iter().map(|p| OutRow::Skipped {
                    name: rel(root, p),
                    why: "a line in the library still lists it".to_string(),
                }));
            }
        };
        if unverified_links {
            rows.extend(done.failures.iter().map(|f| OutRow::Failed {
                name: rel(root, &f.path),
                why: f.why.clone(),
            }));
            rows.push(OutRow::Skipped {
                name: "To finish undo".into(),
                why: "Remove the run's kept lines by hand, then choose Undo again in AI runs."
                    .into(),
            });
            held_notes(&mut rows);
        }
        let mut removed = done.removed_notes.clone();
        removed.extend(done.removed_pictures.iter().cloned());
        if !removed.is_empty() {
            rows.push(OutRow::Heading(format!("Removed ({})", removed.len())));
            rows.extend(removed.iter().map(|p| OutRow::Changed {
                name: rel(root, p),
                count: 0,
            }));
        }
        if done.removed_links > 0 {
            rows.push(OutRow::Heading(
                "Lines taken out of the library".to_string(),
            ));
            rows.push(OutRow::Changed {
                name: plural(done.removed_links, "line", "lines"),
                count: 0,
            });
        }
        // What undo put back: a move's originals where they were (D-210), a rewrite's original
        // text. Said in words that fit both (Fable's review of C2, nit).
        if !done.restored.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Put back ({})",
                done.restored.len()
            )));
            rows.extend(done.restored.iter().map(|p| OutRow::Changed {
                name: rel(root, p),
                count: 0,
            }));
        }
        // A copy kept because its original is gone, and what could not be put back, are kept
        // for those reasons, not for a change of theirs (Fable's second review of C1).
        let copies_kept: Vec<PathBuf> = done
            .plan
            .as_ref()
            .map(|p| p.copies_kept.clone())
            .unwrap_or_default();
        let listed = |p: &PathBuf| {
            copies_kept.contains(p)
                || done.restore_kept.contains(p)
                || done.led_to.contains(p)
                || done.shown.contains(p)
                || done.later.contains(p)
        };
        if !copies_kept.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Copies kept, their originals gone or changed ({})",
                copies_kept.len()
            )));
            rows.extend(copies_kept.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "its original is gone or changed, so it may be the only copy".to_string(),
            }));
        }
        if !done.led_to.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Copies kept for the notes that lead to them ({})",
                done.led_to.len()
            )));
            rows.extend(done.led_to.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "a note kept as the move left it leads to it".to_string(),
            }));
        }
        // A copy of Write notes kept because a note undo kept shows it (plan section 10).
        if !done.shown.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Pictures kept for the notes that show them ({})",
                done.shown.len()
            )));
            rows.extend(done.shown.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "a note undo kept shows it".to_string(),
            }));
        }
        if !done.restore_kept.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Not put back, kept ({})",
                done.restore_kept.len()
            )));
            rows.extend(done.restore_kept.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "changed since, or its place is taken".to_string(),
            }));
        }
        // A file the Recycle Bin would not take is kept for that reason, not for a change.
        let changed: Vec<&PathBuf> = done
            .kept
            .iter()
            .filter(|p| !done.bin_failures.iter().any(|f| &f.path == *p))
            .filter(|p| !listed(p))
            .collect();
        if !changed.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Changed since, kept ({})",
                changed.len()
            )));
            rows.extend(changed.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "changed since, kept".to_string(),
            }));
        }
        if !done.bin_failures.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Not put in the Recycle Bin, kept ({})",
                done.bin_failures.len()
            )));
            rows.extend(done.bin_failures.iter().map(|f| OutRow::Failed {
                name: rel(root, &f.path),
                why: f.why.clone(),
            }));
        }
        if !unverified_links {
            held_notes(&mut rows);
        }
        if !done.before.is_empty() {
            rows.push(OutRow::Heading(format!(
                "There before this run, kept ({})",
                done.before.len()
            )));
            rows.extend(done.before.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "not made by this run".to_string(),
            }));
        }
        // What a later run wrote or lists under this run's names: its own, kept (review of the
        // audit 4 fixes, S2).
        if !done.later.is_empty() {
            let uncertain = done
                .plan
                .as_ref()
                .is_some_and(|plan| !plan.later_unread.is_empty());
            let (heading, why) = if uncertain {
                (
                    "Kept for possible later runs",
                    "an unreadable record may belong to a later run that claims it",
                )
            } else {
                ("A later run's, kept", "a later run wrote it or lists it")
            };
            rows.push(OutRow::Heading(format!("{heading} ({})", done.later.len())));
            rows.extend(done.later.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: why.to_string(),
            }));
        }
        if done.group_kept {
            rows.push(OutRow::Skipped {
                name: "the group's library file".to_string(),
                why: "it holds more than its heading and its home: line".to_string(),
            });
        }
        if !done.folders_kept.is_empty() {
            rows.push(OutRow::Heading("Folders kept (not empty)".to_string()));
            rows.extend(done.folders_kept.iter().map(|p| OutRow::Skipped {
                name: rel(root, p),
                why: "not empty".to_string(),
            }));
        }
        if !unverified_links {
            rows.extend(done.failures.iter().map(|f| OutRow::Failed {
                name: rel(root, &f.path),
                why: f.why.clone(),
            }));
        }
        let title = if let Some(why) = &done.refusal {
            why.clone()
        } else if unverified_links {
            "Undo incomplete · library links and their notes were kept".into()
        } else if let Some(failure) = done.failures.first() {
            // The lines are still in the library file, so the notes stayed with them, the record
            // is not undone, and Undo can be pressed again once the reason is gone.
            format!("The run is not undone \u{00B7} {} Try again.", failure.why)
        } else if removed.is_empty() && done.removed_links == 0 {
            "Nothing was removed".to_string()
        } else {
            format!(
                "Undid the run \u{00B7} {} and {}",
                plural(removed.len(), "file", "files"),
                plural(done.removed_links, "line", "lines")
            )
        };
        Outcome {
            title,
            rows,
            report: None,
            run: None,
            next: None,
        }
    }

    /// The report of a move: what moved, where to; what was kept where it was, and why; what
    /// could not move or was put back. Paths are shown below the nearest of `bases`.
    pub fn moved(
        report: &mdedit_core::moves::Report,
        bases: &[&Path],
        kept: &[(PathBuf, String)],
    ) -> Outcome {
        let shown = |p: &Path| crate::move_ui::short(p, bases);
        let mut rows = Vec::new();
        if let Some(why) = &report.start_error {
            return Outcome {
                title: why.clone(),
                rows: vec![OutRow::Failed {
                    name: String::new(),
                    why: why.clone(),
                }],
                report: None,
                run: None,
                next: None,
            };
        }
        let title = if let Some(f) = &report.rolled_back {
            format!("Nothing was moved \u{00B7} {}: {}", shown(&f.path), f.why)
        } else if report.moved.is_empty() {
            "Nothing was moved".to_string()
        } else {
            format!(
                "Moved {} \u{00B7} {} in the library rewritten",
                plural(report.moved.len(), "file", "files"),
                plural(report.lines, "line", "lines")
            )
        };
        if !report.moved.is_empty() {
            rows.push(OutRow::Heading(format!("Moved ({})", report.moved.len())));
            rows.extend(report.moved.iter().map(|(from, to)| OutRow::Changed {
                name: format!("{} \u{2192} {}", shown(from), shown(to)),
                count: 0,
            }));
        }
        move_carried(&mut rows, report, &shown, "Went with their notes");
        if !report.rewritten.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Links rewritten to the files that stay ({})",
                report.links
            )));
            rows.extend(report.rewritten.iter().map(|p| OutRow::Changed {
                name: shown(p),
                count: 0,
            }));
        }
        move_problems(&mut rows, report, &shown);
        if !kept.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Kept where they were ({})",
                kept.len()
            )));
            rows.extend(kept.iter().map(|(p, why)| OutRow::Skipped {
                name: shown(p),
                why: why.clone(),
            }));
        }
        if !report.emptied.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Folders left empty and removed ({})",
                report.emptied.len()
            )));
            rows.extend(report.emptied.iter().map(|p| OutRow::Changed {
                name: shown(p),
                count: 0,
            }));
        }
        Outcome {
            title,
            rows,
            report: None,
            run: report.record_path.clone(),
            next: None,
        }
    }

    /// The report of a move's undo.
    pub fn move_undone(report: &mdedit_core::moves::Report, bases: &[&Path]) -> Outcome {
        let shown = |p: &Path| crate::move_ui::short(p, bases);
        let mut rows = Vec::new();
        let title = if let Some(why) = &report.start_error {
            why.clone()
        } else if let Some(f) = &report.rolled_back {
            format!(
                "The move is not undone \u{00B7} {}: {} Try again.",
                shown(&f.path),
                f.why
            )
        } else if report.moved.is_empty() {
            "Nothing was put back".to_string()
        } else {
            format!(
                "Undid the move \u{00B7} put back {} and {}",
                plural(report.moved.len(), "file", "files"),
                plural(report.lines, "line", "lines")
            )
        };
        if !report.moved.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Put back ({})",
                report.moved.len()
            )));
            rows.extend(report.moved.iter().map(|(from, to)| OutRow::Changed {
                name: format!("{} \u{2192} {}", shown(from), shown(to)),
                count: 0,
            }));
        }
        move_carried(&mut rows, report, &shown, "Put back with their notes");
        move_problems(&mut rows, report, &shown);
        if !report.kept.is_empty() {
            rows.push(OutRow::Heading(format!(
                "Left where they are ({})",
                report.kept.len()
            )));
            rows.extend(report.kept.iter().map(|(p, why)| OutRow::Skipped {
                name: shown(p),
                why: why.clone(),
            }));
        }
        Outcome {
            title,
            rows,
            report: None,
            run: None,
            next: None,
        }
    }

    /// How many files Undo replace can still put back.
    pub fn revertible(&self) -> usize {
        self.report.as_ref().map_or(0, Report::revertible)
    }

    /// What the Undo button's tooltip says: how many files can still be undone and how.
    pub fn undo_help(&self) -> String {
        let Some(report) = &self.report else {
            return String::new();
        };
        let changed = report.changed.len();
        let ok = report.revertible();
        let from_backup = report
            .reverts
            .iter()
            .filter(|r| r.original.is_none() && r.backup.is_some())
            .count();
        let mut s = if ok == changed {
            format!(
                "Put {} back as {} before",
                plural(ok, "file", "files"),
                if ok == 1 { "it was" } else { "they were" }
            )
        } else {
            format!(
                "Put back {ok} of the {changed} changed files; the others were too large to keep and have no backup copy"
            )
        };
        if from_backup > 0 {
            s.push_str(&format!(
                ". {} can only come from {}",
                plural(from_backup, "file", "files"),
                if from_backup == 1 {
                    "its backup copy"
                } else {
                    "their backup copies"
                }
            ));
        }
        s.push_str(". A file edited since is left as it is.");
        s
    }
}

/// The confirmation: what the plan found, with a tick for each file.
pub struct Confirm {
    pub plan: Plan,
    pub names: Vec<String>,
    pub ticks: Vec<bool>,
    pub backup: bool,
    pub show_skipped: bool,
    /// The row the keyboard is on.
    pub cursor: usize,
}

impl Confirm {
    pub fn new(plan: Plan, root: &Path) -> Confirm {
        let names = plan.files.iter().map(|f| rel(root, &f.path)).collect();
        let ticks = vec![true; plan.files.len()];
        Confirm {
            plan,
            names,
            ticks,
            backup: false,
            show_skipped: false,
            cursor: 0,
        }
    }

    pub fn toggle(&mut self, i: usize) {
        if let Some(t) = self.ticks.get_mut(i) {
            *t = !*t;
        }
    }

    /// The indexes into the plan's files that are ticked.
    pub fn chosen(&self) -> Vec<usize> {
        (0..self.ticks.len()).filter(|&i| self.ticks[i]).collect()
    }

    /// Occurrences and files in the ticked entries; the count is a lower bound when a file
    /// has more matches than were counted.
    pub fn totals(&self) -> (usize, usize, bool) {
        let mut sum = (0, 0, false);
        for i in self.chosen() {
            let f = &self.plan.files[i];
            sum.0 += f.matches;
            sum.1 += 1;
            sum.2 |= f.capped;
        }
        sum
    }

    pub fn title(&self) -> String {
        let (n, m, more) = self.totals();
        let plus = if more { "+" } else { "" };
        let found = if n == 1 && !more {
            "1 occurrence".to_string()
        } else {
            format!("{n}{plus} occurrences")
        };
        format!("Replace {found} in {}?", plural(m, "file", "files"))
    }

    fn rows(&self) -> usize {
        self.names.len()
            + if self.show_skipped {
                1 + self.plan.skipped.len()
            } else {
                0
            }
    }

    /// Scrolls so the row the keyboard is on shows.
    pub fn reveal(&self, scroll: f32, view: f32) -> f32 {
        let y = self.cursor as f32 * CONFIRM_ROW;
        if y < scroll {
            y
        } else if y + CONFIRM_ROW > scroll + view {
            y + CONFIRM_ROW - view
        } else {
            scroll
        }
    }

    /// The row index the pointer is on in the list, if a file row.
    pub fn row_at(&self, list: Rect, scroll: f32, x: f32, y: f32) -> Option<usize> {
        if !list.contains(x, y) {
            return None;
        }
        let i = ((y - list.y + scroll) / CONFIRM_ROW).floor() as usize;
        (i < self.names.len()).then_some(i)
    }
}

/// The panel's replace state. Empty (idle, no box text, nothing searched) until a folder search
/// has run.
pub struct Replacing {
    pub field: TextField,
    pub searched: Option<Searched>,
    pub phase: Phase,
    pub confirm: Option<Confirm>,
    pub outcome: Option<Outcome>,
    /// Counts every change the panel's look depends on, for its signature.
    pub generation: u64,
}

impl Default for Replacing {
    fn default() -> Replacing {
        Replacing {
            field: TextField::new(),
            searched: None,
            phase: Phase::Idle,
            confirm: None,
            outcome: None,
            generation: 0,
        }
    }
}

impl Replacing {
    /// A search of a folder ran: what it searched is what a replacement will plan. Anything of
    /// an earlier replacement is over.
    pub fn searched(
        &mut self,
        root: &Path,
        query: Query,
        load: LoadOptions,
        filter: mdedit_core::search::NameFilter,
    ) {
        self.forget();
        self.searched = Some(Searched {
            root: root.to_path_buf(),
            query,
            load,
            filter,
        });
    }

    /// The panel shows something that is not a folder search (open tabs), or is gone.
    pub fn clear(&mut self) {
        self.forget();
        self.searched = None;
    }

    /// Drops the report and the confirmation and stops a plan being made. A replacement being
    /// written is not stopped here (`busy` says so; the window leaves it to finish or to Cancel).
    pub fn forget(&mut self) {
        if let Phase::Planning(job) = &self.phase {
            job.cancel();
            self.phase = Phase::Idle;
        }
        self.confirm = None;
        self.outcome = None;
        self.generation += 1;
    }

    /// Files are being written (a replacement or an undo): the panel stays as it is.
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Applying(_) | Phase::Reverting(_))
    }

    /// Anything is running, a plan included.
    pub fn running(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    pub fn start_plan(&mut self, wake: Waker, skip: Vec<PathBuf>) -> bool {
        let Some(s) = self.searched.clone() else {
            return false;
        };
        let with = self.field.text().to_string();
        self.outcome = None;
        self.phase = Phase::Planning(Job::start(wake, move |cancel, progress| {
            let opts = PlanOptions {
                load: s.load,
                ..PlanOptions::default()
            };
            // With kinds of file chosen, the files are the ones of the same walk that pass.
            let named: Vec<PathBuf>;
            let source = if s.filter.is_empty() {
                Source::Tree(&s.root)
            } else {
                let mut list = Vec::new();
                mdedit_core::search::walk_files(&s.root, opts.skip_hidden, cancel, &mut |p| {
                    if s.filter.matches_path(p) {
                        list.push(p.to_path_buf());
                    }
                    true
                });
                named = list;
                Source::Files(&named)
            };
            replace_files::plan(source, &s.query, &with, &opts, &skip, cancel, progress)
        }));
        self.generation += 1;
        true
    }

    /// Writes the ticked files of the confirmation.
    pub fn start_apply(&mut self, wake: Waker, skip: Vec<PathBuf>) -> bool {
        let Some(c) = self.confirm.take() else {
            return false;
        };
        let (chosen, backup) = (c.chosen(), c.backup);
        let plan = c.plan;
        self.phase = Phase::Applying(Job::start(wake, move |cancel, progress| {
            let opts = ApplyOptions {
                backup,
                skip: &skip,
                ..ApplyOptions::default()
            };
            replace_files::apply(&plan, &chosen, &opts, cancel, progress)
        }));
        self.generation += 1;
        true
    }

    /// Puts the changed files back.
    pub fn start_revert(&mut self, wake: Waker) -> bool {
        let Some(report) = self.outcome.as_mut().and_then(|o| o.report.take()) else {
            return false;
        };
        self.phase = Phase::Reverting(Job::start(wake, move |cancel, progress| {
            replace_files::revert(&report, cancel, progress)
        }));
        self.generation += 1;
        true
    }

    /// Asks the step in progress to stop (between files).
    pub fn cancel(&mut self) {
        match &self.phase {
            Phase::Planning(j) => j.cancel(),
            Phase::Applying(j) => j.cancel(),
            Phase::Reverting(j) => j.cancel(),
            Phase::Idle => {}
        }
    }

    /// Takes the result of a step that finished.
    pub fn finished(&mut self) -> Option<Finished> {
        let out = match &self.phase {
            Phase::Planning(j) => j.take().map(Finished::Plan),
            Phase::Applying(j) => j.take().map(Finished::Applied),
            Phase::Reverting(j) => j.take().map(Finished::Reverted),
            Phase::Idle => None,
        };
        if out.is_some() {
            self.phase = Phase::Idle;
            self.generation += 1;
        }
        out
    }

    /// What the panel says while a step runs.
    pub fn progress_text(&self) -> Option<String> {
        let (word, j) = match &self.phase {
            Phase::Planning(j) => ("Preparing", j.progress()),
            Phase::Applying(j) => ("Replacing", j.progress()),
            Phase::Reverting(j) => ("Restoring", j.progress()),
            Phase::Idle => return None,
        };
        Some(if j.1 == 0 {
            format!("{word}\u{2026}")
        } else {
            format!("{word}\u{2026} {} of {}", j.0, j.1)
        })
    }

    /// The panel's signature: what its controls and progress look like.
    pub fn sig(&self) -> (u64, Option<(usize, usize)>, usize) {
        let progress = match &self.phase {
            Phase::Planning(j) => Some(j.progress()),
            Phase::Applying(j) => Some(j.progress()),
            Phase::Reverting(j) => Some(j.progress()),
            Phase::Idle => None,
        };
        (self.generation, progress, self.field.text().len())
    }

    pub fn tip(&self, hit: Hit) -> Option<String> {
        match hit {
            Hit::ResultsReplaceAll => Some(
                "Replace the text in every file listed, after you have seen and ticked them"
                    .to_string(),
            ),
            Hit::ResultsUndo => self
                .outcome
                .as_ref()
                .map(Outcome::undo_help)
                .filter(|t| !t.is_empty()),
            _ => None,
        }
    }
}

// ---- the panel's title row ---------------------------------------------------------------------

fn small_button(c: &mut Ctx, b: Rect, hit: Hit, label: &str, enabled: bool) {
    let pal = *c.pal;
    let fill = c
        .fill_for(hit, false, false)
        .filter(|_| enabled)
        .map_or(pal.field, |f| mix(pal.field, f, 0.6));
    c.p.frame(b, 6.0, fill, pal.line);
    c.p.text_center(
        Face::Ui,
        12.5,
        b,
        label,
        if enabled { pal.text } else { pal.faint },
    );
    if enabled {
        c.hit(hit, b);
    }
}

/// Draws the controls at the right of the panel's title row `r` and returns the x where they
/// start (the title stops before it). `search_done`: a folder search has finished with files in
/// it.
pub fn draw_head(c: &mut Ctx, ui: &mut Ui, r: Rect, search_done: bool) -> f32 {
    let right = r.right() - 44.0;
    let y = r.y + 4.0;
    let width = |c: &mut Ctx, label: &str| (c.p.measure(Face::Ui, 12.5, label) + 24.0).round();
    let focused = ui.find_focused && ui.field == BarField::ResultsReplace;
    let caret_on = ui.caret_on;
    let rep = &mut ui.results.replace;
    if let Some(text) = rep.progress_text() {
        let w = width(c, "Cancel");
        let b = Rect::new(right - w, y, w, CTRL_H);
        small_button(c, b, Hit::ResultsCancel, "Cancel", true);
        let pal = *c.pal;
        let tw = c.p.measure(Face::Ui, 12.5, &text);
        let x = b.x - 12.0 - tw;
        c.p.text(Face::Ui, 12.5, x, b.cy(), &text, pal.muted, tw + 2.0);
        return x;
    }
    if let Some(o) = &rep.outcome {
        if o.run.is_some() {
            let w = width(c, "Undo this run");
            let b = Rect::new(right - w, y, w, CTRL_H);
            small_button(c, b, Hit::ResultsUndoRun, "Undo this run", true);
            // The next task, beside it, when the title still has its room.
            if o.next.is_some() {
                let label = o.next_label();
                let nw = width(c, &label);
                if next_fits(b.x, nw, r.x + 16.0) {
                    let nb = Rect::new(b.x - 8.0 - nw, y, nw, CTRL_H);
                    small_button(c, nb, Hit::ResultsNext, &label, true);
                    return nb.x;
                }
            }
            return b.x;
        }
        if o.report.is_none() {
            return right;
        }
        let ok = o.revertible() > 0;
        let w = width(c, "Undo replace");
        let b = Rect::new(right - w, y, w, CTRL_H);
        small_button(c, b, Hit::ResultsUndo, "Undo replace", ok);
        return b.x;
    }
    if rep.searched.is_none() || !search_done {
        return right;
    }
    let w = width(c, "Replace all\u{2026}");
    let avail = right - w - 8.0 - (r.x + 16.0 + TITLE_MIN);
    let box_w = avail.min(BOX_MAX);
    if box_w < BOX_MIN {
        return right;
    }
    let b = Rect::new(right - w, y, w, CTRL_H);
    // Replacing with nothing is allowed (it deletes), so the button needs no text.
    small_button(c, b, Hit::ResultsReplaceAll, "Replace all\u{2026}", true);
    let frame = Rect::new(b.x - 6.0 - box_w, y, box_w, CTRL_H);
    draw_field(
        c,
        &mut rep.field,
        focused,
        caret_on,
        frame,
        BarField::ResultsReplace,
        false,
    );
    c.hit(Hit::ResultsReplace, frame);
    frame.x
}

// ---- the report ----------------------------------------------------------------------------------

/// The rows of a report, in the list area `area`, scrolled by `scroll`.
pub fn draw_outcome(c: &mut Ctx, o: &Outcome, panel: Rect, area: Rect, scroll: f32) {
    let pal = *c.pal;
    let quiet = mix(pal.text, pal.muted, 0.35);
    let old = c.p.clip(area);
    let first = (scroll / OUTCOME_ROW).floor() as usize;
    for (i, row) in o.rows.iter().enumerate().skip(first) {
        let y = area.y + i as f32 * OUTCOME_ROW - scroll;
        if y > area.bottom() {
            break;
        }
        let rr = Rect::new(panel.x + 6.0, y, panel.w - 12.0, OUTCOME_ROW_H);
        let cy = rr.cy();
        match row {
            OutRow::Heading(text) => {
                c.p.text(
                    Face::Semibold,
                    11.5,
                    panel.x + 16.0,
                    cy,
                    &text.to_uppercase(),
                    pal.muted,
                    rr.w - 20.0,
                );
            }
            OutRow::Changed { name, count } => {
                c.p.icon(glyph::DOC, 13.0, panel.x + 24.0, cy, pal.muted);
                let w = c.p.text(
                    Face::Semibold,
                    12.5,
                    panel.x + 38.0,
                    cy,
                    name,
                    pal.text,
                    rr.w - 120.0,
                );
                if *count > 0 {
                    let n = plural(*count, "replacement", "replacements");
                    c.p.text(Face::Ui, 12.0, panel.x + 48.0 + w, cy, &n, pal.faint, 140.0);
                }
            }
            OutRow::Skipped { name, why } | OutRow::Failed { name, why } => {
                let failed = matches!(row, OutRow::Failed { .. });
                let tint = if failed { pal.warn } else { pal.muted };
                c.p.icon(glyph::WARN, 13.0, panel.x + 24.0, cy, tint);
                let w = c.p.text(
                    Face::Ui,
                    12.5,
                    panel.x + 38.0,
                    cy,
                    name,
                    if failed { pal.text } else { quiet },
                    (rr.w - 60.0) * 0.5,
                );
                let x = panel.x + 38.0 + w + 12.0;
                c.p.text(Face::Ui, 12.0, x, cy, why, tint, rr.right() - x - 14.0);
            }
        }
    }
    c.p.restore(old);
}

// ---- the confirmation dialog -------------------------------------------------------------------------

/// The card, sized for a `w` x `h` window.
pub fn card(w: f32, h: f32) -> Rect {
    dialog_card(660.0, 620.0, w, h)
}

/// Where the parts of the card go.
pub struct Parts {
    pub list: Rect,
    pub preview: Rect,
    pub options: Rect,
}

pub fn parts(r: Rect) -> Parts {
    let pad = DIALOG_PAD;
    let top = r.y + pad + 58.0;
    let options = Rect::new(
        r.x + pad,
        r.bottom() - DIALOG_FOOTER - OPTIONS_H - 4.0,
        r.w - 2.0 * pad,
        OPTIONS_H,
    );
    let room = options.y - top - 8.0;
    // A low window gives up the preview before it squeezes the list.
    let preview_h = (room - 90.0).clamp(0.0, PREVIEW_H);
    let preview = Rect::new(
        r.x + pad,
        options.y - 6.0 - preview_h,
        r.w - 2.0 * pad,
        preview_h,
    );
    let list_bottom = if preview_h > 0.0 {
        preview.y - 8.0
    } else {
        options.y - 6.0
    };
    Parts {
        list: Rect::new(r.x + 8.0, top, r.w - 16.0, (list_bottom - top).max(0.0)),
        preview,
        options,
    }
}

fn dialog_button(c: &mut Ctx, r: Rect, hit: Hit, label: &str, primary: bool, enabled: bool) {
    let pal = *c.pal;
    if enabled {
        let hovered = c.hover == Some(hit);
        draw_dialog_button(
            c.p,
            &pal,
            r,
            label,
            primary,
            hovered,
            c.pressed == Some(hit),
        );
        c.hit(hit, r);
    } else {
        c.p.frame(r, 6.0, pal.field, pal.line);
        c.p.text_center(Face::Semibold, 13.0, r, label, pal.faint);
    }
}

/// The confirmation as a dialog: the title, the files with their ticks, a few lines of what
/// would change in the file the pointer (or the keyboard) is on, the backup option, the files
/// skipped, and the two buttons. `d` holds the list's scroll like the other dialogs.
pub fn draw_confirm(
    c: &mut Ctx,
    cf: &Confirm,
    d: &mut crate::ui::Dialog,
    w: f32,
    h: f32,
    hover_row: Option<usize>,
) {
    let pal = *c.pal;
    c.hit(Hit::Backdrop, Rect::new(0.0, 0.0, w, h));
    draw_backdrop(c.p, &pal, w, h);
    let r = card(w, h);
    c.hit(Hit::DlgCard, r);
    let footer = draw_dialog_card(c.p, &pal, r);
    let pad = DIALOG_PAD;
    c.p.text(
        Face::Semibold,
        17.0,
        r.x + pad,
        r.y + pad + 10.0,
        &cf.title(),
        pal.text,
        r.w - 2.0 * pad,
    );
    let with = cf.plan.replacement();
    let sub = format!(
        "\u{201C}{}\u{201D} \u{2192} {}",
        cf.plan.query().text(),
        if with.is_empty() {
            "nothing".to_string()
        } else {
            format!("\u{201C}{with}\u{201D}")
        }
    );
    c.p.text(
        Face::Ui,
        12.5,
        r.x + pad,
        r.y + pad + 36.0,
        &sub,
        pal.muted,
        r.w - 2.0 * pad,
    );
    let Parts {
        list,
        preview,
        options,
    } = parts(r);

    // The files.
    d.list = list;
    d.view = list.h;
    d.content = cf.rows() as f32 * CONFIRM_ROW + 8.0;
    d.scroll = d.scroll.clamp(0.0, (d.content - d.view).max(0.0));
    let old = c.p.clip(list);
    let shown = hover_row.unwrap_or(cf.cursor);
    for i in 0..cf.rows() {
        let y = list.y + i as f32 * CONFIRM_ROW - d.scroll;
        if y + CONFIRM_ROW < list.y || y > list.bottom() {
            continue;
        }
        let row = Rect::new(list.x + 8.0, y + 1.0, list.w - 16.0, CONFIRM_ROW - 2.0);
        if i < cf.names.len() {
            if shown == i {
                c.p.rbox(row, 6.0, mix(pal.popup, pal.text, 0.05));
            }
            draw_tick(
                c.p,
                &pal,
                Rect::new(row.x + 10.0, row.cy() - TICK / 2.0, TICK, TICK),
                Tick::new(cf.ticks[i]),
            );
            let f = &cf.plan.files[i];
            let count = if f.capped {
                format!("{}+", f.matches)
            } else {
                f.matches.to_string()
            };
            let cw = c.p.text_right(
                Face::Ui,
                12.5,
                row.right() - 12.0,
                row.cy(),
                &count,
                pal.faint,
            );
            c.p.text(
                Face::Semibold,
                13.0,
                row.x + 38.0,
                row.cy(),
                &cf.names[i],
                if cf.ticks[i] { pal.text } else { pal.muted },
                row.w - 38.0 - cw - 28.0,
            );
            // Only the part in the list takes the pointer.
            let top = row.y.max(list.y);
            let bottom = row.bottom().min(list.bottom());
            if bottom > top {
                c.hit(Hit::DlgOpen(i), Rect::new(row.x, top, row.w, bottom - top));
            }
        } else if i == cf.names.len() {
            c.p.text(
                Face::Semibold,
                11.5,
                row.x + 12.0,
                row.cy(),
                &format!("SKIPPED ({})", cf.plan.skipped_count),
                pal.muted,
                row.w - 24.0,
            );
        } else if let Some((path, why)) = cf.plan.skipped.get(i - cf.names.len() - 1) {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            c.p.icon(glyph::WARN, 13.0, row.x + 18.0, row.cy(), pal.muted);
            let nw = c.p.text(
                Face::Ui,
                12.5,
                row.x + 38.0,
                row.cy(),
                &name,
                pal.muted,
                (row.w - 60.0) * 0.45,
            );
            let x = row.x + 38.0 + nw + 12.0;
            c.p.text(
                Face::Ui,
                12.0,
                x,
                row.cy(),
                why,
                pal.faint,
                row.right() - x - 12.0,
            );
        }
    }
    c.p.restore(old);
    if let Some((track, thumb)) = scrollbar(d.list, d.content, d.view, d.scroll) {
        let hit = Hit::ScrollBar(Scroller::Dialog);
        draw_scrollbar(c.p, &pal, track, thumb, c.hover == Some(hit));
        c.hit(hit, track);
    }

    // What would change in one file.
    if preview.h > 0.0 {
        c.p.frame(preview, 6.0, pal.field, pal.line);
        if let Some(f) = cf.plan.files.get(shown) {
            let x = preview.x + 12.0;
            let mut y = preview.y + 15.0;
            c.p.text(
                Face::Ui,
                11.5,
                x,
                y,
                &cf.names[shown],
                pal.faint,
                preview.w - 24.0,
            );
            let half = ((preview.w - 24.0 - 60.0) / 2.0).max(40.0);
            let mid = x + 54.0 + half;
            for p in f.preview.iter().take(3) {
                y += 21.0;
                c.p.text_right(
                    Face::Ui,
                    11.5,
                    x + 40.0,
                    y,
                    &(p.line + 1).to_string(),
                    pal.faint,
                );
                c.p.text(
                    Face::Ui,
                    12.5,
                    x + 54.0,
                    y,
                    &p.before,
                    pal.muted,
                    half - 8.0,
                );
                c.p.icon(glyph::RIGHT, 11.0, mid, y, pal.faint);
                c.p.text(
                    Face::Ui,
                    12.5,
                    mid + 14.0,
                    y,
                    &p.after,
                    pal.text,
                    half - 8.0,
                );
            }
            let more = f.matches.saturating_sub(f.preview.len().min(3));
            if more > 0 {
                y += 21.0;
                c.p.text(
                    Face::Ui,
                    11.5,
                    x + 54.0,
                    y,
                    &format!("and {more} more"),
                    pal.faint,
                    half,
                );
            }
        }
    }

    // The backup option and the skipped files.
    let tick = Rect::new(options.x + 2.0, options.cy() - TICK / 2.0, TICK, TICK);
    draw_tick(c.p, &pal, tick, Tick::new(cf.backup));
    let label = "Keep backup copies (.bak)";
    let lw = c.p.text(
        Face::Ui,
        13.0,
        tick.right() + 10.0,
        options.cy(),
        label,
        pal.text,
        300.0,
    );
    c.hit(
        Hit::DlgButton(2),
        Rect::new(options.x, options.y, tick.w + 10.0 + lw + 8.0, options.h),
    );
    if cf.plan.skipped_count > 0 {
        let text = format!(
            "{}: {}",
            plural(cf.plan.skipped_count, "file skipped", "files skipped"),
            if cf.show_skipped { "hide" } else { "show" }
        );
        let tw = c.p.measure(Face::Ui, 12.5, &text);
        let b = Rect::new(options.right() - tw - 12.0, options.y, tw + 12.0, options.h);
        let color = if c.hover == Some(Hit::DlgButton(3)) {
            pal.accent
        } else {
            pal.muted
        };
        c.p.text(Face::Ui, 12.5, b.x + 6.0, b.cy(), &text, color, tw + 2.0);
        c.hit(Hit::DlgButton(3), b);
    }

    // The answers sit at the right in reading order, the first one the default.
    let by = footer.y + (DIALOG_FOOTER - 32.0) / 2.0;
    let mut x = r.right() - pad;
    for (n, label) in ["Replace", "Cancel"].iter().enumerate().rev() {
        let bw = dialog_button_w(c.p, label);
        x -= bw;
        let on = n == 1 || !cf.chosen().is_empty();
        dialog_button(
            c,
            Rect::new(x, by, bw, 32.0),
            Hit::DlgButton(n),
            label,
            n == 0,
            on,
        );
        x -= 8.0;
    }
}

/// Whether the dialog on screen is this one.
pub fn is_confirm(kind: DialogKind) -> bool {
    kind == DialogKind::ReplaceFiles
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review of #51, 3: a parts undo whose bin kept a file is not a success: the headline
    /// says the filing is not wholly undone and to undo again, and the kept file is listed.
    #[test]
    fn a_parts_undo_with_a_file_the_bin_kept_does_not_read_as_done() {
        let lib = Path::new("library");
        let note = lib.join("bread-baking.md");
        let done = mdedit_core::runs::UndoReport {
            restored: vec![lib.join("uncategorized.md")],
            kept: vec![note.clone()],
            bin_failures: vec![mdedit_core::runs::Failure {
                path: note,
                why: "the item is too large for the Recycle Bin".into(),
            }],
            ..Default::default()
        };
        let out = Outcome::parts_undone(&done, lib);
        assert!(!out.title.starts_with("Undid"), "{}", out.title);
        assert!(out.title.contains("not wholly undone"), "{}", out.title);
        assert!(out.title.contains("Undo again"), "{}", out.title);
        assert!(
            out.rows.contains(&OutRow::Heading(
                "Not put in the Recycle Bin, kept (1)".into()
            )),
            "{:?}",
            out.rows
        );
        // With nothing kept it reads as done, as before.
        let done = mdedit_core::runs::UndoReport {
            restored: vec![lib.join("uncategorized.md")],
            ..Default::default()
        };
        assert!(
            Outcome::parts_undone(&done, lib)
                .title
                .starts_with("Undid the filing")
        );
    }

    /// Review of the audit 4 fixes, S2: the notes a later run wrote under this run's names are
    /// shown as kept, each with why, and are not counted as removed.
    #[test]
    fn review63_second_an_undo_shows_what_a_later_run_wrote_as_kept() {
        let lib = Path::new("library");
        let later = vec![
            lib.join("Trip").join("Nara.md"),
            lib.join("Trip").join("Osaka.md"),
        ];
        let done = mdedit_core::runs::UndoReport {
            removed_notes: vec![lib.join("Trip").join("Kyoto.md")],
            kept: later.clone(),
            later,
            ..Default::default()
        };
        let out = Outcome::undone(&done, lib);
        let at = out
            .rows
            .iter()
            .position(|r| r == &OutRow::Heading("A later run's, kept (2)".to_string()));
        let at = at.expect("the later run's heading");
        let names: Vec<&str> = out.rows[at + 1..]
            .iter()
            .filter_map(|r| match r {
                OutRow::Skipped { name, why } if why == "a later run wrote it or lists it" => {
                    Some(name.as_str())
                }
                _ => None,
            })
            .collect();
        let nara = Path::new("Trip").join("Nara.md").display().to_string();
        let osaka = Path::new("Trip").join("Osaka.md").display().to_string();
        assert_eq!(names, vec![nara.as_str(), osaka.as_str()]);
        assert!(out.title.contains("1 file"), "{}", out.title);
        assert!(
            !out.rows
                .iter()
                .any(|r| matches!(r, OutRow::Heading(h) if h.starts_with("Changed since"))),
            "{:?}",
            out.rows
        );
    }

    /// Fable's second review of C1, nit: a copy kept because its original is gone is said to be
    /// kept for that, not as "changed since"; what a move put back is listed.
    #[test]
    fn a_copy_kept_for_its_original_says_so() {
        let lib = Path::new("/lib");
        let copy = lib.join("Trips").join("trip.md");
        let done = mdedit_core::runs::UndoReport {
            kept: vec![copy.clone()],
            restored: vec![PathBuf::from("/desk/a.md")],
            plan: Some(mdedit_core::runs::UndoPlan {
                copies_kept: vec![copy.clone()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let out = Outcome::undone(&done, lib);
        assert!(
            out.rows
                .contains(&OutRow::Heading("Put back (1)".to_string())),
            "{:?}",
            out.rows
        );
        assert!(out.rows.iter().any(|r| matches!(
            r,
            OutRow::Skipped { why, .. } if why.contains("its original is gone or changed")
        )));
        assert!(
            !out.rows
                .iter()
                .any(|r| matches!(r, OutRow::Skipped { why, .. } if why == "changed since, kept")),
            "{:?}",
            out.rows
        );
    }

    /// A copy kept because a note undo kept still leads to it is said to be kept for that note,
    /// not as "changed since".
    #[test]
    fn a_copy_kept_for_a_note_says_so() {
        let lib = Path::new("/lib");
        let copy = lib.join("Trips").join("trip.md");
        let done = mdedit_core::runs::UndoReport {
            kept: vec![copy.clone()],
            led_to: vec![copy.clone()],
            ..Default::default()
        };
        let out = Outcome::undone(&done, lib);
        assert!(
            out.rows.iter().any(|r| matches!(
                r,
                OutRow::Skipped { why, .. } if why.contains("a note kept as the move left it")
            )),
            "{:?}",
            out.rows
        );
        assert!(
            !out.rows
                .iter()
                .any(|r| matches!(r, OutRow::Skipped { why, .. } if why == "changed since, kept")),
            "{:?}",
            out.rows
        );
    }

    /// A copy of Write notes kept because a kept note shows it is said to be kept for that note,
    /// not as "changed since".
    #[test]
    fn a_picture_kept_for_a_note_that_shows_it_says_so() {
        let lib = Path::new("/lib");
        let copy = lib.join("Shots").join("pictures").join("a.png");
        let done = mdedit_core::runs::UndoReport {
            kept: vec![copy.clone()],
            shown: vec![copy.clone()],
            ..Default::default()
        };
        let out = Outcome::undone(&done, lib);
        assert!(
            out.rows.contains(&OutRow::Heading(
                "Pictures kept for the notes that show them (1)".to_string()
            )),
            "{:?}",
            out.rows
        );
        assert!(out.rows.iter().any(|r| matches!(
            r,
            OutRow::Skipped { why, .. } if why == "a note undo kept shows it"
        )));
        assert!(
            !out.rows
                .iter()
                .any(|r| matches!(r, OutRow::Skipped { why, .. } if why == "changed since, kept")),
            "{:?}",
            out.rows
        );
    }

    #[test]
    fn plural_and_tail_read_naturally() {
        assert_eq!(plural(1, "file", "files"), "1 file");
        assert_eq!(plural(0, "file", "files"), "0 files");
        assert_eq!(tail(0, 0, false), "");
        assert_eq!(
            tail(2, 1, true),
            " \u{00B7} 2 skipped \u{00B7} 1 failed \u{00B7} stopped"
        );
    }

    /// Review of #47, 7: the report's "File its parts from this note…" is drawn only while the
    /// title keeps its least room and the gap the title is drawn with before the controls.
    #[test]
    fn the_next_button_leaves_the_title_its_room_and_its_gap() {
        let (left, w) = (16.0, 200.0);
        // Exactly the room: Undo's left, less the 8 between the buttons, the button, the gap and
        // the title's least.
        let undo_x = left + TITLE_MIN + TITLE_GAP + w + 8.0;
        assert!(next_fits(undo_x, w, left));
        // Less than the gap short: the title would be cut under its least.
        assert!(!next_fits(undo_x - TITLE_GAP / 2.0, w, left));
    }
}
