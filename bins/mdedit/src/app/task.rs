//! The AI task window over files as the window hosts it (`docs/ai-library-plan.md` 5.6, phase
//! W). The window's state and layout are `task_ui.rs`, its drawing `task_draw.rs`. Here are the
//! three tasks: File them (links into a group), Cut into notes (each file's plan card, cut at its
//! headings or by the AI) and Edit each (each file's changes reviewed with 5.5's list, then
//! written in place with its original kept in the run's record, D-074 and D-076).
//!
//! Nothing the window is given is opened in a tab. Requests go to the engine only while the
//! window is; closing it stops one in flight. The model never sees a path: it sees names and
//! numbers, and returns numbers.

use super::disk_scan::ReadLane;
use super::*;
use crate::ai::{Ask, FileReview, Panel, Review, Spec};
use crate::keys::KeyName;
use crate::task_ui::{
    self, Asking, DestChoice, FileEntry, FileKind, Focus, Group, Hit, TaskKind, TaskScreen,
};
use mdedit_core::ai::{self as core_ai, Connection};
use mdedit_core::import;
use mdedit_core::runs::{self, Sent};
use mdshared_app::parts;
use mdshared_ui::dropdown::{Dropdown, Outcome as DropOutcome};
use mdshared_ui::scroll::Bars;
use mdshared_ui::viewport::Viewport;
use serde_json::json;
use std::collections::HashSet;
use std::io;
use task_ui::parts_state::{
    PartsInput, PartsRead, PartsSubmission, PeerOffer, Pending, Ready, note_count,
};

type FileTaskTarget = (PathBuf, String, Vec<String>);

pub(super) const FILE_DROP_DURING_WRITE: &str =
    "Files dropped while writing were left out. Add them after the write.";

struct FileTaskCommit {
    group: Group,
    base: PathBuf,
    rows: Vec<usize>,
    names: Vec<Option<String>>,
    targets: Vec<FileTaskTarget>,
    library: PathBuf,
    instruction: String,
    mode: mdedit_core::prefs::FilesGo,
    file_names: Vec<String>,
    unsaved: Vec<PathBuf>,
}

struct FileTaskWritten {
    rows: Vec<usize>,
    first: Option<(PathBuf, Vec<String>)>,
    moved: Vec<(PathBuf, PathBuf)>,
    reload: Vec<PathBuf>,
    read: Option<crate::library_pane::LibraryRead>,
    message: String,
    recorded: bool,
}

struct FileTaskRefusal {
    message: String,
    names: Vec<(usize, task_ui::CopyName)>,
    retained: Vec<PathBuf>,
}

impl From<String> for FileTaskRefusal {
    fn from(message: String) -> Self {
        Self {
            message,
            names: Vec::new(),
            retained: Vec::new(),
        }
    }
}

impl From<&str> for FileTaskRefusal {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

fn file_task_home(base: &Path, name: &str, home: Option<&Path>) -> PathBuf {
    home.map(Path::to_path_buf)
        .unwrap_or_else(|| base.join(mdshared_app::library::folder_name(name)))
}

fn copy_refusal(
    message: String,
    written: &mdedit_core::moves::copy_in::Written,
) -> FileTaskRefusal {
    mdedit_core::moves::copy_in::take_back(written);
    let retained = written.files.iter().chain(&written.pictures)
        .filter(|copy| copy.created && !matches!(copy.path.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound))
        .map(|copy| copy.path.clone())
        .collect();
    FileTaskRefusal {
        message,
        names: Vec::new(),
        retained,
    }
}

impl FileTaskCommit {
    fn run(
        self,
        bin: &mut dyn crate::recycle::RecycleBin,
    ) -> Result<FileTaskWritten, FileTaskRefusal> {
        let Self {
            group,
            base,
            mut rows,
            names,
            targets,
            library,
            instruction,
            mode,
            file_names,
            unsaved,
        } = self;
        if let Some(open) = unsaved
            .iter()
            .find(|path| **path == group.file || crate::recycle::same_file(path, &group.file))
        {
            return Err(
                crate::commands::strings::library_unsaved(&open.display().to_string()).into(),
            );
        }
        if mode != mdedit_core::prefs::FilesGo::Link
            && super::library_write::same_folder(&library, &group.home)
        {
            return Err(crate::commands::strings::LIBRARY_HOME_IS_LIBRARY.into());
        }
        let listed_library = crate::library_pane::read_parts_listing(&library)
            .ok_or("The notes library could not be checked. Nothing was added.")?;
        let current = listed_library
            .groups
            .iter()
            .find(|g| mdshared_app::paths::same_path(&g.file, &group.file))
            .ok_or("The destination group is gone. Choose it again.")?;
        if file_task_home(&base, &current.name, current.home.as_deref()) != group.home {
            return Err("The destination's home changed. Choose it again.".into());
        }
        // THE FILES on "Copy them in" (pictures plan 4.3, D-209): the copies are made first,
        // each in the folder its group and section give it, and the lines lead to them. A file
        // inside the library's folder or the group's home is linked where it is.
        let copying = mode != mdedit_core::prefs::FilesGo::Link;
        let moving = mode == mdedit_core::prefs::FilesGo::Move;
        let mut copies: Option<(
            Vec<mdedit_core::moves::copy_in::Planned>,
            mdedit_core::moves::copy_in::Written,
        )> = None;
        let mut targets = targets;
        if copying {
            use mdedit_core::moves::copy_in;
            let inside: Vec<PathBuf> = [library.clone(), group.home.clone()]
                .into_iter()
                .filter(|d| !d.as_os_str().is_empty())
                .collect();
            let wanted: Vec<copy_in::Wanted> = targets
                .iter()
                .map(|(path, _, sections)| copy_in::Wanted {
                    from: path.clone(),
                    dir: mdshared_app::library::note_folder(&group.home, sections),
                })
                .collect();
            let plan = match copy_in::plan_named(&wanted, &names, &inside) {
                Ok(plan) => plan,
                Err(refused) => {
                    // A name taken since the plan was drawn: nothing is written, and each row
                    // says why, as the plan would have.
                    let names = refused
                        .iter()
                        .filter_map(|r| {
                            let i = *rows.get(r.index)?;
                            let name =
                                r.to.file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                            let other = match r.fault {
                                copy_in::NameFault::TakenByRun(k) => {
                                    rows.get(k).and_then(|&k| file_names.get(k))
                                }
                                _ => None,
                            };
                            let why =
                                task_ui::refused_why(&name, &r.fault, other.map(String::as_str));
                            Some((i, task_ui::CopyName::Refused { name, why }))
                        })
                        .collect();
                    return Err(FileTaskRefusal {
                        message: task_ui::NAMES_CHANGED.to_owned(),
                        names,
                        retained: Vec::new(),
                    });
                }
            };
            for ((p, w), name) in plan.iter().zip(&wanted).zip(&names) {
                if let Some(name) = name
                    && !matches!(&p.copy, copy_in::Copy::New { to, .. } if *to == w.dir.join(name))
                {
                    let why = match &p.copy {
                        copy_in::Copy::Stays { why } => {
                            why.strip_suffix(": linked where it is").unwrap_or(why)
                        }
                        _ => "its destination changed",
                    };
                    return Err(named_copy_failure(name, why).into());
                }
            }
            // A7, as every writer of notes keeps it (Fable's review of C1): a copy never goes into
            // the library folder itself, where the reader would take it for a library file.
            if plan.iter().any(|p| {
                !matches!(p.copy, copy_in::Copy::Stays { .. })
                    && p.target()
                        .parent()
                        .is_some_and(|d| super::library_write::same_folder(d, &library))
            }) {
                return Err(crate::commands::strings::LIBRARY_HOME_IS_LIBRARY.into());
            }
            match copy_in::write(&plan, &library, &group.home) {
                Ok(written) => {
                    for (t, p) in targets.iter_mut().zip(&plan) {
                        t.0 = p.target().to_path_buf();
                    }
                    // A file whose very bytes are in the group's folder already, and listed
                    // there, is not listed a second time (Fable's review of C1).
                    let listed = |path: &Path| {
                        listed_library
                            .entries()
                            .any(|(_, e)| crate::library_pane::same_note(&e.path, path))
                    };
                    let keep: Vec<bool> = plan
                        .iter()
                        .map(|p| {
                            !(matches!(p.copy, copy_in::Copy::There { .. }) && listed(p.target()))
                        })
                        .collect();
                    let mut k = keep.iter();
                    targets.retain(|_| k.next().copied().unwrap_or(true));
                    let mut k = keep.iter();
                    rows.retain(|_| k.next().copied().unwrap_or(true));
                    if targets.is_empty() {
                        return Err(copy_refusal("Nothing was added: the library lists every one of these files already.".into(), &written));
                    }
                    copies = Some((plan, written));
                }
                Err(why) => {
                    // The pinned writer cleans up its own copies on error. A planned new
                    // destination still present is reported without claiming its ownership.
                    let mut retained = Vec::new();
                    for row in &plan {
                        if let copy_in::Copy::New { to, .. } = &row.copy {
                            retained.push(to.clone());
                        }
                        retained.extend(
                            row.pictures
                                .iter()
                                .filter(|p| !p.there)
                                .map(|p| p.to.clone()),
                        );
                    }
                    retained.retain(|path| !matches!(path.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound));
                    return Err(FileTaskRefusal {
                        message: format!("Nothing was added to the library: {why}."),
                        names: Vec::new(),
                        retained,
                    });
                }
            }
        }
        // The links as the library file will hold them, each title cleaned as every writer
        // cleans it, so the file reads back as exactly its old notes plus these.
        let links: Vec<runs::Link> = targets
            .iter()
            .map(|(path, title, sections)| {
                let link = crate::library_pane::link_path(&base, path);
                let title = title.trim().replace(['[', ']'], "");
                runs::Link {
                    line: mdshared_app::library::link_line(&title, &link),
                    path: link,
                    title,
                    sections: sections.clone(),
                }
            })
            .collect();
        match task_file_links(&group, &base, &links) {
            Ok(before) => {
                // The run's record, so "AI runs…" can undo it (the pictures plan, section 14):
                // made after the add, since a run of links writes nothing it could leave half
                // made; a record that cannot be written is said, and the links stay.
                let home = mdshared_app::library::parse(&before, &base)
                    .home
                    .unwrap_or_else(|| group.home.clone());
                // The reach undo will see (Fable's review of C2, nit): the group's folder as its
                // file declares it now, not as the lines were parsed.
                let reach_home = runs::undo_home(&group.file, &library);
                let rec_group = runs::Group {
                    name: group.name.clone(),
                    file: group.file.clone(),
                    created: false,
                    home,
                };
                // "Move them in" (phase C2, D-210): what goes from where it was is decided now,
                // with the lines in, and written into the record before any of it is done.
                // A file or a note a tab holds with changes not saved is not changed from under
                // it (Fable's review of C2, 3).
                let mut moving_plan = None;
                let mut not_moved = None;
                let made = match &copies {
                    Some((plan, written)) if moving => {
                        let mp = mdedit_core::moves::copy_in::move_plan(
                            plan,
                            written,
                            &library,
                            &reach_home,
                            &unsaved,
                        );
                        match runs::move_in_record(
                            &library,
                            &instruction,
                            rec_group.clone(),
                            &links,
                            &before,
                            written,
                            &mp,
                        ) {
                            Ok(made) => {
                                moving_plan = Some(mp);
                                Ok(made)
                            }
                            // A record that could not be read back would leave the move with no
                            // undo: the files are copied in only, and the copies' record is
                            // written (Fable's review of C2, 2).
                            Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
                                not_moved = Some(mp.none(mdedit_core::moves::copy_in::RECORD_FULL));
                                runs::copies_record(
                                    &library,
                                    &instruction,
                                    rec_group,
                                    &links,
                                    &before,
                                    written,
                                )
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Some((_, written)) => runs::copies_record(
                        &library,
                        &instruction,
                        rec_group,
                        &links,
                        &before,
                        written,
                    ),
                    None => runs::links_record(&library, &instruction, rec_group, &links, &before),
                };
                let n = links.len();
                let what = if n == 1 {
                    "1 file".to_string()
                } else {
                    format!("{n} files")
                };
                // The originals go last, once the record holds them: the library's notes that
                // lead to them first, then each original to the Recycle Bin. A record that could
                // not be written moves nothing: the files are copied in.
                let mut moved = Vec::new();
                let mut reload = Vec::new();
                let moved_out = moving_plan.as_ref().map(|mp| {
                    // Resolve before recycling so a new object at the old name cannot
                    // supply the source binding. move_out proves the copy at disposition.
                    let resolved: Vec<_> = mp
                        .removes
                        .iter()
                        .map(|entry| {
                            (
                                entry,
                                mdshared_app::paths::canonical_or_absolute(&entry.path),
                                mdshared_app::paths::canonical_or_absolute(&entry.copy),
                            )
                        })
                        .collect();
                    let out = mdedit_core::moves::copy_in::move_out(
                        mp,
                        &mut crate::recycle::Through(bin),
                    );
                    let removed: HashSet<_> = out.removed.iter().collect();
                    for (entry, from, to) in resolved {
                        if removed.contains(&entry.path) {
                            if entry.sha256 != entry.copy_sha256 {
                                reload.push(to.clone());
                            }
                            moved.push((from, to));
                        }
                    }
                    reload.extend(
                        out.relinked
                            .iter()
                            .map(|path| mdshared_app::paths::canonical_or_absolute(path)),
                    );
                    out
                });
                let copied = copies.as_ref().map(|(plan, written)| {
                    match (moving_plan.as_ref(), moved_out.as_ref(), not_moved.as_ref()) {
                        (Some(mp), Some(out), _) => task_ui::moved_text(plan, mp, out),
                        (_, _, Some(none)) => task_ui::moved_text(
                            plan,
                            none,
                            &mdedit_core::moves::copy_in::MoveOut::default(),
                        ),
                        _ => task_ui::copied_text(plan, written),
                    }
                });
                let recorded = made.is_ok();
                let message = match made {
                    Ok(_) => match copied {
                        Some(c) => format!(
                            "Added {what} to the library in {}: {c}. AI runs\u{2026} can undo it.",
                            group.name
                        ),
                        None => format!(
                            "Added {what} to the library in {}. AI runs\u{2026} can undo it.",
                            group.name
                        ),
                    },
                    Err(e) => format!(
                        "Added {what} to the library in {}, but its record could not be written \
                         ({e}), so AI runs\u{2026} cannot undo it.",
                        group.name
                    ),
                };
                Ok(FileTaskWritten {
                    rows,
                    moved,
                    reload,
                    first: targets
                        .into_iter()
                        .next()
                        .map(|(path, _, sections)| (path, sections)),
                    read: crate::library_pane::read_library_for_commit(&library),
                    message,
                    recorded,
                })
            }
            Err(why) => Err(match copies {
                Some((_, written)) => copy_refusal(why, &written),
                None => why.into(),
            }),
        }
    }
}

/// Adds to a selected group. A new group is created only by the separate New group action.
fn task_file_links(group: &Group, base: &Path, links: &[runs::Link]) -> Result<String, String> {
    use super::library_write::Wrote;
    let mut before = String::new();
    let mut changed_home = false;
    match super::library_write::library_attempt_on_disk(
        &group.file,
        base,
        |text| {
            let parsed = mdshared_app::library::parse(text, base);
            let name = parsed.name.as_deref().unwrap_or(&group.name);
            changed_home = file_task_home(base, name, parsed.home.as_deref()) != group.home;
            if changed_home {
                return None;
            }
            before = text.to_owned();
            Some(runs::with_links_added(text, links))
        },
        |old, new| runs::check_links_added(old, new, links, base),
        || Ok(()),
    ) {
        Wrote::Done => Ok(before),
        Wrote::Nothing if changed_home => {
            Err("The destination's home changed. Choose it again.".into())
        }
        Wrote::Nothing => Err("The library file was not changed.".into()),
        Wrote::Refused(why) => Err(why),
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static CHECKPOINT_REFUSAL: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// A short retry for a run lock that a new Unix child may still hold until exec.
pub(super) struct RewriteRetry {
    pub(super) due: Instant,
    until: Instant,
    review: FileReview,
    original: String,
    approved: String,
}

pub(super) struct RewriteClose {
    due: Instant,
    until: Instant,
    path: PathBuf,
    record: runs::Record,
    library: PathBuf,
    sent: Option<Sent>,
}

impl RewriteClose {
    fn save(&mut self) -> io::Result<()> {
        save_rewrite_checkpoint(
            &self.path,
            &mut self.record,
            &self.library,
            runs::State::Done,
            self.sent.clone(),
        )
    }
}

/// Saves the run's state and totals only if the previous checkpoint still matches. The pinned
/// toolkit's close also compares its own snapshot under the lock, but cannot take our expected
/// record as an argument.
fn save_rewrite_checkpoint(
    path: &Path,
    record: &mut runs::Record,
    library: &Path,
    state: runs::State,
    sent: Option<Sent>,
) -> io::Result<()> {
    #[cfg(test)]
    if let Some(why) = CHECKPOINT_REFUSAL.take() {
        return Err(io::Error::other(why));
    }
    let needs_write = record.state != state || record.sent != sent;
    let expected = record.to_json(library);
    let mut next = record.clone();
    next.sent = sent;
    next.state = runs::State::LinksPending; // the longest state in the record format
    if needs_write && !super::notes_write::record_fits(next.to_json(library).len(), &next) {
        return Err(io::Error::other(
            "The updated run record is too large to keep its undo.",
        ));
    }
    next.state = state;
    let unchanged = runs::load(path, library)
        .is_some_and(|saved| saved == *record || saved.to_json(library) == expected);
    if !unchanged {
        return Err(io::Error::other(
            "The run record changed before it could be updated.",
        ));
    }
    if needs_write {
        // Replace with an expected-revision close when the toolkit exposes one.
        next.close(path, library)?;
    }
    *record = next;
    Ok(())
}

pub(super) fn write_rewrite_record(
    path: &Path,
    record: &mut runs::Record,
    library: &Path,
    file: &runs::RewriteFile,
) -> Result<(), String> {
    let bom = if file.bom { &b"\xef\xbb\xbf"[..] } else { &[] };
    let before = crate::library_pane::read_regular_own_path(
        &file.path,
        file.before.len().saturating_add(bom.len()),
    );
    if !before.is_ok_and(|bytes| bytes.strip_prefix(bom) == Some(file.before.as_bytes())) {
        return Err(
            "The file changed since it was read. Nothing was taken from the review.".into(),
        );
    }
    // The toolkit owns the locked journal and its final read and replace.
    runs::rewrite_into(path, record, library, file)
}

fn rewrite_record_busy(why: &str) -> bool {
    // At this toolkit pin rewrite_into exposes the acquisition error as text.
    let busy = io::Error::from(io::ErrorKind::WouldBlock);
    why == format!("The record could not be written, so nothing was: {busy}")
}

fn rewrite_checkpoint_error(e: io::Error) -> String {
    if e.kind() == io::ErrorKind::WouldBlock {
        format!("The record could not be written, so nothing was: {e}")
    } else {
        format!("The record could not be updated: {e}")
    }
}

fn rewrite_fits_with_sent(
    record: &runs::Record,
    library: &Path,
    file: &runs::RewriteFile,
    sent: &Sent,
) -> bool {
    if !runs::rewrite_fits(record, library, file) {
        return false;
    }
    let mut candidate = record.clone();
    let mut sent = sent.clone();
    // Allow the checkpoint the same extra signature room that its final write reserves.
    sent.model
        .push_str(&" ".repeat(super::notes_write::SIGNATURE_ROOM));
    candidate.sent = Some(sent);
    runs::rewrite_fits(&candidate, library, file)
}

#[cfg(test)]
mod record_tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn an_edit_each_source_replaced_by_a_fifo_is_not_the_reviewed_file() {
        use std::io::Write;
        let dir = super::super::files_tests::scratch("rewrite-fifo");
        let path = dir.join("pipe.md");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let mut pipe = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let original = "# Reviewed\n";
        pipe.write_all(original.as_bytes()).unwrap();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(pipe);
        });
        let app = super::super::files_tests::app();
        let refusal = app.task_file_changed(&path, original, false);
        writer.join().unwrap();
        assert_eq!(refusal.as_deref(), Some(core_ai::BLOCKED_CHANGED));
    }

    #[test]
    fn a_rewrite_retries_when_the_record_lock_is_released() {
        super::super::task_tests::busy_detached_apply_from_timer(false);
    }

    #[test]
    fn a_stale_checkpoint_is_refused_on_its_first_attempt() {
        let dir = super::super::files_tests::scratch("rewrite-checkpoint-changed");
        let library = dir.join("library");
        let (path, mut record) =
            runs::start_rewrite(&library, "Tidy it", None, &dir.join("note.md")).unwrap();
        let mut other = record.clone();
        other.sent = Some(Sent {
            requests: 2,
            ..Sent::default()
        });
        other.close(&path, &library).unwrap();
        let changed = std::fs::read(&path).unwrap();

        let result = save_rewrite_checkpoint(&path, &mut record, &library, runs::State::Done, None);
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), changed);
        assert_eq!(record.sent, None);
    }

    #[test]
    fn r14_exit_anyway_does_not_retry_a_rewrite_checkpoint() {
        let dir = super::super::files_tests::scratch("history-exit-no-checkpoint");
        let library = dir.join("library");
        let (path, record) =
            runs::start_rewrite(&library, "Tidy it", None, &dir.join("note.md")).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut app = super::super::files_tests::app();
        let now = Instant::now();
        app.task_rewrite_closes.push(RewriteClose {
            due: now,
            until: now,
            path: path.clone(),
            record,
            library,
            sent: Some(Sent {
                requests: 2,
                ..Sent::default()
            }),
        });

        app.history_exit_bypass = true;
        app.finish_session(true);

        assert_eq!(app.task_rewrite_closes.len(), 1);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn a_checkpoint_retry_refuses_a_change_made_after_lock_contention() {
        let dir = super::super::files_tests::scratch("rewrite-checkpoint-retry");
        let library = dir.join("library");
        let (path, record) =
            runs::start_rewrite(&library, "Tidy it", None, &dir.join("note.md")).unwrap();
        let lock_path = library
            .join(".run-locks")
            .join(path.file_name().unwrap())
            .with_extension("lock");
        let lock = std::fs::File::options()
            .read(true)
            .write(true)
            .open(lock_path)
            .unwrap();
        lock.lock().unwrap();
        let mut app = super::super::files_tests::app();
        app.task_close_rewrite_record(path.clone(), record.clone(), library.clone(), None)
            .unwrap();
        let due = app.task_rewrite_closes[0].due;
        lock.unlock().unwrap();
        let mut other = record.clone();
        other.instruction.push_str(" Changed in another window.");
        other.close(&path, &library).unwrap();

        assert!(app.task_rewrite_closes(due).is_none());
        assert!(
            app.docs
                .toast_line()
                .unwrap()
                .text
                .contains("record changed")
        );
        assert_eq!(
            runs::load(&path, &library).unwrap().instruction,
            other.instruction
        );
    }

    #[test]
    fn rewrite_room_includes_the_sent_totals_that_will_be_saved_afterward() {
        let dir = super::super::files_tests::scratch("rewrite-sent-size");
        let library = dir.join("library");
        let file = runs::RewriteFile {
            path: dir.join("note.md"),
            before: "x".repeat(super::super::notes_write::RECORD_MAX - 4096),
            after: "Done".into(),
            bom: false,
        };
        let (_, record) = runs::start_rewrite(&library, "Tidy it", None, &file.path).unwrap();
        let sent = Sent {
            model: "M".repeat(4096),
            ..Sent::default()
        };
        assert!(runs::rewrite_fits(&record, &library, &file));
        assert!(!rewrite_fits_with_sent(&record, &library, &file, &sent));
    }

    #[cfg(unix)]
    #[test]
    fn gap_edit_each_apply_does_not_wait_for_a_fifo_writer() {
        let dir = super::super::files_tests::scratch("gap-no-apply-writer");
        let path = dir.join("source.md");
        let app = super::super::files_tests::app();
        crate::library_pane::test_read::with_fifo(&path, || {
            assert_eq!(
                app.task_file_changed(&path, "reviewed text", false)
                    .as_deref(),
                Some(core_ai::BLOCKED_CHANGED)
            );
        });
    }

    #[test]
    fn gap_detached_rewrite_failure_keeps_its_record() {
        let dir = super::super::files_tests::scratch("gap-detached-failure");
        let library = dir.join("library");
        let file = runs::RewriteFile {
            path: dir.join("source.md"),
            before: "old".into(),
            after: "new".into(),
            bom: false,
        };
        let fr = FileReview {
            path: file.path.clone(),
            index: 0,
            window: 0,
            bom: false,
            eol: "\n".into(),
            instruction: "Edit".into(),
            sent: Sent::default(),
            back: false,
        };
        let mut app = super::super::files_tests::app();
        assert!(app.task_rewrite_alone(&library, &fr, &file).is_err());
        let records = runs::list(&library);
        assert_eq!(records.len(), 1);
        assert!(records[0].record.originals.is_empty());
    }

    #[test]
    fn gap_equal_sent_still_reserves_the_close_signature() {
        let dir = super::super::files_tests::scratch("gap-equal-sent");
        let library = dir.join("library");
        let sent = Sent {
            model: "test".into(),
            ..Sent::default()
        };
        let mut file = runs::RewriteFile {
            path: dir.join("note.md"),
            before: String::new(),
            after: "done".into(),
            bom: false,
        };
        let (_, record) =
            runs::start_rewrite(&library, "Test", Some(sent.clone()), &file.path).unwrap();
        // Locate the actual format boundary without assuming a particular path or seal length.
        let mut low = 0;
        let mut high = super::super::notes_write::RECORD_MAX;
        while low + 1 < high {
            let n = low + (high - low) / 2;
            file.before = "x".repeat(n);
            if runs::rewrite_fits(&record, &library, &file) {
                low = n;
            } else {
                high = n;
            }
        }
        file.before = "x".repeat(low);
        assert!(runs::rewrite_fits(&record, &library, &file));
        assert!(!rewrite_fits_with_sent(&record, &library, &file, &sent));
    }

    #[test]
    fn a_checkpoint_that_would_outgrow_undo_keeps_the_previous_record() {
        let dir = super::super::files_tests::scratch("rewrite-checkpoint-size");
        let library = dir.join("library");
        let file = dir.join("note.md");
        std::fs::write(&file, "Before").unwrap();
        let (path, mut record) = runs::start_rewrite(&library, "Tidy it", None, &file).unwrap();
        runs::rewrite_into(
            &path,
            &mut record,
            &library,
            &runs::RewriteFile {
                path: file,
                before: "Before".into(),
                after: "After".into(),
                bom: false,
            },
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut app = super::super::files_tests::app();
        app.session_path = Some(dir.join("settings.ini"));
        app.task_record = Some((path.clone(), record));
        app.task_sent.connection = "claude-api".into();
        app.task_sent.model = "M".repeat(super::super::notes_write::RECORD_MAX);
        app.task_rewrite_finish();
        assert!(
            app.docs
                .toast_line()
                .unwrap()
                .text
                .contains("too large to keep its undo")
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(runs::load(&path, &library).unwrap().sent.is_none());
    }
}

pub(super) struct TaskSplit {
    window: u64,
    index: usize,
    path: PathBuf,
    name: String,
    root: PathBuf,
    groups: Vec<crate::plan_ui::Dest>,
    choice: DestChoice,
    dest: crate::plan_ui::Dest,
    library_revision: u64,
    instruction: String,
    connection: serde_json::Value,
    result: Result<TaskSplitSource, String>,
}

struct TaskSplitSource {
    buffer: mdedit_core::Buffer,
    headings: Vec<mdedit_core::split::Heading>,
    encoding: Option<String>,
    len: u64,
    sha256: String,
    found: super::plan::Found,
}

impl TaskSplit {
    fn prepare(mut self, load: mdedit_core::load::LoadOptions) -> Self {
        self.result = (|| {
            let bytes =
                crate::library_pane::read_regular_own_path(&self.path, task_ui::ADD_MAX as usize)
                    .map_err(|e| format!("{} could not be read: {e}", self.path.display()))?;
            let loaded = mdedit_core::load::load_bytes(&bytes, &load);
            if loaded.info.lossy || loaded.info.has_nul {
                return Err(crate::commands::strings::split_lossy(&self.name));
            }
            let encoding = match loaded.info.encoding {
                mdedit_core::encoding::Encoding::Utf8
                | mdedit_core::encoding::Encoding::Utf8Bom => None,
                e => Some(format!("{}, written as UTF-8", e.label())),
            };
            let mut source = TaskSplitSource {
                headings: crate::plan_ui::headings_of(&loaded.buffer),
                buffer: loaded.buffer,
                encoding,
                len: bytes.len() as u64,
                sha256: mdshared_app::update::sha256_hex(&bytes),
                found: Default::default(),
            };
            source.found =
                super::plan::collect_split_names(|reader| drop(self.screen(&source, reader))).1;
            Ok(source)
        })();
        self
    }

    fn screen(
        &self,
        source: &TaskSplitSource,
        reader: crate::plan_ui::Reader,
    ) -> crate::plan_ui::PlanScreen {
        let mut screen = crate::plan_ui::PlanScreen::new(crate::plan_ui::Init {
            doc: mdedit_core::split::document(&source.buffer),
            name: &self.name,
            path: Some(&self.path),
            headings: &source.headings,
            level: None,
            encoding: source.encoding.clone(),
            dest: self.dest.clone(),
            groups: self.groups.clone(),
            root: self.root.clone(),
            reader,
        });
        crate::plan_ui::relink_new_group(&mut screen);
        screen.source.len = source.len;
        screen.source.sha256.clone_from(&source.sha256);
        screen
    }
}

impl App {
    pub(super) fn task_prompts(&self, task: TaskKind) -> Vec<core_ai::SavedPrompt> {
        use core_ai::PromptKind;
        match task.prompt_kind() {
            PromptKind::Notes => &self.docs.ai_notes_prompts,
            PromptKind::File => &self.docs.ai_file_prompts,
            PromptKind::Split => &self.docs.ai_split_prompts,
            PromptKind::Rewrite => &self.docs.ai_prompts,
            PromptKind::Parts => &self.docs.ai_parts_prompts,
            PromptKind::Other => return Vec::new(),
        }
        .clone()
    }

    /// Whether the task window is open and in front. Settings opened from it ("Open AI
    /// settings") hides it until Settings closes: the window keeps its state, but neither draws
    /// nor takes a key or a click meanwhile, so Settings is never drawn under it.
    pub(super) fn task_is_open(&self) -> bool {
        self.task.is_some() && self.ui.settings.is_none()
    }

    /// What the window says about what was just done in it: in the window while it is open,
    /// over the foot of its list, rather than in a toast far from it; a toast when it is not.
    pub(super) fn task_say(&mut self, text: &str) {
        match self.task.as_mut() {
            Some(s) => {
                s.notice = Some(text.to_string());
                s.tick += 1;
            }
            None => self.docs.set_toast(text),
        }
        self.redraw();
    }

    fn task_refresh_prompts(&mut self) {
        let Some((id, kind)) = self.task.as_ref().map(|s| (s.id, s.task)) else {
            return;
        };
        let path = self.ai_prompts_path();
        let expected = path.clone();
        let revision = self.issue_prompt_read();
        self.read_for_workflow(
            ReadLane::TaskPrompts,
            move |_| super::ai_events::read_workflow_prompts(path),
            move |app, prompts| {
                if app.ai_prompts_path() != expected
                    || !app
                        .task
                        .as_ref()
                        .is_some_and(|s| s.id == id && s.task == kind)
                {
                    return;
                }
                app.accept_prompt_read(revision, prompts);
                let prompts = app.task_prompts(kind);
                if let Some(s) = app.task.as_mut() {
                    s.prompts = prompts;
                    s.prompt_sel = s.prompt_sel.filter(|i| *i < s.prompts.len());
                    s.prompt_scroll = 0.0;
                    s.tick += 1;
                }
                app.redraw();
            },
        );
    }

    /// Settings closed while the window was open behind it: the connection, its name, the
    /// limits and the saved prompts are read again, a text file kept without its text read
    /// again if the largest rewrite changed, and the pictures measured if the AI is on now.
    pub(super) fn task_settings_closed(&mut self) {
        let Some(before) = self.task.as_ref().map(|s| s.limits.rewrite_bytes) else {
            // A window parked behind "Show what is sent" drops a request asked ahead that no
            // longer fits now; it reads the rest when it comes back (review of #54, 5).
            self.task_ahead_still();
            return;
        };
        let on = self.ai_conn() != Connection::Off;
        let via = self.ai_via();
        let limits = task_ui::Limits::of(&self.docs.prefs);
        if let Some(s) = self.task.as_mut() {
            s.ai_on = on;
            s.via = via;
            s.blocked = None;
            s.limits = limits;
        }
        self.task_refresh_prompts();
        self.task_history_sync();
        self.task_read_again(before);
        // The AI turned off, or another connection, model or effort: what was asked ahead is
        // cancelled (D-326).
        self.task_ahead_still();
        self.task_finish_open();
        // A run held while Settings was open goes on now, with the connection settled on
        // (review of #54, 2).
        if self
            .task
            .as_mut()
            .is_some_and(|s| std::mem::take(&mut s.settings_held))
        {
            self.task_rewrite_next();
        }
    }

    /// ""AI task…" and a tab's "AI task on this file…": the window, with `add` in it.
    /// A window parked by "Show what is sent" comes back as it was, its task with it: `kind` is
    /// for a new window only (audit 4, B7).
    pub(super) fn task_open(&mut self, kind: TaskKind, add: Vec<PathBuf>) {
        self.task_open_then(kind, add, |_| {});
    }

    fn task_open_then(
        &mut self,
        kind: TaskKind,
        add: Vec<PathBuf>,
        opened: impl FnOnce(&mut Self) + Send + 'static,
    ) {
        if self.task_parked.is_some() && !self.split_runs_inline() && self.args.shot.is_none() {
            self.cancel_workflow_read(ReadLane::TaskOpen);
            self.task_open_loaded(kind, add);
            self.task_refresh_prompts();
            opened(self);
            return;
        }
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.library_load();
            self.ai_load_prompts();
            self.task_open_loaded(kind, add);
            opened(self);
            return;
        }
        let Some(library) = self.library_dir() else {
            self.docs
                .set_toast(crate::commands::strings::LIBRARY_NO_FOLDER);
            return;
        };
        let prompts = self.ai_prompts_path();
        let prompt_revision = self.issue_prompt_read();
        let revision = self.library_read_revision;
        self.read_for_workflow(
            ReadLane::TaskOpen,
            move |stop| {
                let read = crate::library_pane::read_library_now(&library);
                let prompts = super::disk_scan::cancelled(stop)
                    .ok()
                    .map(|()| super::ai_events::read_workflow_prompts(prompts));
                (read, prompts)
            },
            move |app, (read, prompts)| {
                if app.library_read_revision == revision
                    && app.library_dir().as_deref() == Some(&read.library.dir)
                {
                    app.library_hold_read(read);
                    if let Some(prompts) = prompts {
                        app.accept_prompt_read(prompt_revision, prompts);
                    }
                    app.task_open_loaded(kind, add);
                    opened(app);
                }
            },
        );
    }

    fn task_open_loaded(&mut self, kind: TaskKind, add: Vec<PathBuf>) {
        if let Some(mut t) = self.task_parked.take() {
            t.sent_tab = None;
            let before = t.limits.rewrite_bytes;
            t.limits = task_ui::Limits::of(&self.docs.prefs);
            t.recount_limit();
            // Settings may have changed while the window was parked: it says the connection as
            // it is now, and a request asked ahead of another is dropped (review of #54, 5).
            t.ai_on = self.ai_conn() != Connection::Off;
            t.via = self.ai_via();
            t.tick += 1;
            self.task = Some(t);
            self.task_ahead_still();
            self.task_history_sync();
            self.task_read_again(before);
            self.task_add_paths(add);
            self.task_finish_open();
            return;
        }
        let Some(root) = self
            .library_dir()
            .filter(|d| !d.as_os_str().is_empty() && d.is_absolute())
        else {
            self.docs
                .set_toast(crate::commands::strings::LIBRARY_NO_FOLDER);
            return;
        };
        let groups: Vec<Group> = self
            .docs
            .library
            .groups
            .iter()
            .map(|g| Group {
                name: g.name.clone(),
                file: g.file.clone(),
                home: file_task_home(&root, &g.name, g.home.as_deref()),
            })
            .collect();
        let dest = if let Some(first) = (groups.len() == 1).then_some(0) {
            DestChoice::Group(first)
        } else if groups.is_empty() {
            DestChoice::New(String::new())
        } else {
            DestChoice::Decide
        };
        // The saved prompts as the file holds them now: only the AI menu and the palette read
        // it otherwise, and a window opened first from a tab's menu would show the examples
        // over prompts the file has (review of #47, 3). Read again only when it changed.
        let prompts = self.task_prompts(kind);
        let mut s = TaskScreen::new(kind, groups, dest, prompts, self.ai_via());
        self.task_seq += 1;
        s.id = self.task_seq;
        s.ai_on = self.ai_conn() != Connection::Off;
        s.win = self.logical();
        s.scale = self.scale;
        if kind != TaskKind::Parts && matches!(s.dest, DestChoice::New(ref name) if name.is_empty())
        {
            s.new_group = Some(mdshared_ui::textfield::TextField::new());
            s.focus = Focus::NewGroup;
        }
        s.limits = task_ui::Limits::of(&self.docs.prefs);
        s.notes = self.docs.prefs.ai_notes;
        self.task = Some(s);
        self.task_history_sync();
        self.task_add_paths(add);
        self.task_finish_open();
    }

    /// A window brought back after the largest rewrite changed from `before`: a text file it
    /// kept without its text (too long then) is read again, so its row says what it is now
    /// (review of phase O, 8).
    fn task_read_again(&mut self, before: usize) {
        let again: Vec<(usize, PathBuf)> = self
            .task
            .as_ref()
            .filter(|s| s.limits.rewrite_bytes != before)
            .map(|s| {
                s.files
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.kind == FileKind::Text && f.text.is_none() && !f.done)
                    .map(|(i, f)| (i, f.path.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if again.is_empty() {
            return;
        }
        let Some(id) = self.task.as_ref().map(|s| s.id) else {
            return;
        };
        let probe = self.probe();
        self.read_for_workflow(
            ReadLane::TaskFiles,
            move |stop| {
                again
                    .into_iter()
                    .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
                    .map(|(i, path)| (i, probe.file(&path)))
                    .collect::<Vec<_>>()
            },
            move |app, probed| {
                if app.task.as_ref().is_some_and(|s| s.id == id) {
                    app.task_reprobed(probed);
                    app.redraw();
                }
            },
        );
    }

    fn task_reprobed(&mut self, probed: Vec<(usize, FileEntry)>) {
        if let Some(s) = self.task.as_mut() {
            for (i, new) in probed {
                if let Some(f) = s.files.get_mut(i).filter(|file| file.path == new.path) {
                    f.text = new.text;
                    f.why = new.why;
                    f.size = new.size;
                    f.eol = new.eol;
                    f.bom = new.bom;
                    f.sample = new.sample;
                    f.digest = new.digest;
                    f.heading = new.heading;
                }
            }
        }
    }

    fn task_finish_open(&mut self) {
        self.hide_tip();
        self.close_for_ai_panel();
        // The limits as the settings say now (D-203), for a window opened or brought back.
        let limits = task_ui::Limits::of(&self.docs.prefs);
        let files_go = self.docs.prefs.ai_files;
        let library = self.docs.library.dir.clone();
        if let Some(s) = self.task.as_mut() {
            s.limits = limits;
            s.files_go = files_go;
            s.parts.take = self.docs.prefs.ai_parts_take;
            s.library = library;
            s.recount_limit();
            s.tick += 1;
        }
        self.notes_prepare(false);
        self.sent_whole_once();
        self.caret_reset();
        self.redraw();
    }

    /// Adds paths to the open window, each read once. A single file is probed here, so a file
    /// dropped during a folder read says nothing of it; a folder, or several dropped together, is
    /// gathered and read on a thread of its own, with the library import's rules and bounds
    /// (D-247, D-248). What a walk finds is counted before anything is read (D-250): more than
    /// [`task_ui::ASK_FILES`] new files are asked about first, and not one of them is read until
    /// "Add them".
    pub(super) fn task_add_paths(&mut self, paths: Vec<PathBuf>) {
        if let Some(task) = self.task.as_mut().filter(|task| task.filing) {
            task.refused_drop = true;
            self.docs.fail_toast(FILE_DROP_DURING_WRITE);
            self.task_say(FILE_DROP_DURING_WRITE);
            return;
        }
        let Some(window) = self.task.as_ref().map(|s| s.id) else {
            return;
        };
        if !paths.is_empty() {
            // The header's "from the Notes pane" is no longer the whole of it, and the prompt
            // history closes, as a menu does when the window changes under it.
            if let Some(s) = self.task.as_mut() {
                s.from = None;
                s.close_history();
            }
        }
        if paths.is_empty() {
            return;
        }
        if !self.split_runs_inline() && self.args.shot.is_none() {
            self.task_batch.extend(paths);
            self.task_flush_drops();
            return;
        }
        let (dirs, files): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| p.is_dir());
        if !files.is_empty() {
            let held: Vec<PathBuf> = self
                .task_held
                .iter()
                .chain(self.task_answer.iter())
                .flat_map(|h| h.paths.clone())
                .collect();
            // What a single file's add may take is the room the window has left as well (D-251).
            let taken = self.task.as_ref().map_or(0, |s| {
                task_ui::FILES_MAX.saturating_sub(s.files.len() + held.len())
            });
            // The files this add would bring: the ones the window does not hold already, each
            // once. A file added again is not a file left out (D-252).
            let mut seen: HashSet<String> = self
                .task
                .as_ref()
                .map(|s| s.files.iter().map(|f| path_key(&f.path)).collect())
                .unwrap_or_default();
            let mut new: Vec<PathBuf> = Vec::new();
            for path in &files {
                if seen.insert(path_key(path)) {
                    new.push(path.clone());
                }
            }
            let keep = new.len().min(taken);
            let probe = self.probe();
            let entries: Vec<FileEntry> = new[..keep].iter().map(|p| probe.file(p)).collect();
            // A file that was waiting on the question is in now, so it is no longer held: it is
            // counted once (D-251).
            self.task_untake(files.iter());
            let ask_shown = self.task.as_ref().is_some_and(|s| s.ask.is_some());
            if self.task_held.is_some() {
                // At `ASK_FILES` or fewer the rest comes in at once, as a set that small does
                // (D-253); more, and the question's count follows what it still holds, and only
                // when it is on screen: a smaller set is not a question (D-252).
                let small = self
                    .task_held
                    .as_ref()
                    .is_some_and(|h| h.paths.len() <= task_ui::ASK_FILES);
                if small {
                    let held = self.task_held.take().unwrap_or_default();
                    if let Some(s) = self.task.as_mut() {
                        s.ask = None;
                        s.tick += 1;
                    }
                    self.task_probe_start(held);
                } else if ask_shown {
                    self.task_ask_show();
                }
            } else if self.task_answer.is_none() && ask_shown {
                // The files it asked about are all in by name: there is nothing to ask (D-252).
                if let Some(s) = self.task.as_mut() {
                    s.ask = None;
                    s.tick += 1;
                }
            }
            let note = (new.len() > keep).then(|| {
                format!(
                    "Stopped at {} files; the rest was left out.",
                    import::group_digits(task_ui::FILES_MAX)
                )
            });
            let add = TaskAdd {
                window,
                probed: true,
                files: entries,
                notes: note.into_iter().collect(),
                ..TaskAdd::default()
            };
            // Read here, it leaves the bar's "Reading…" line of a folder being read alone
            // (D-250).
            self.task_add_apply(add, false);
        }
        if !dirs.is_empty() {
            // Gathered, not started here: one DroppedFile comes per path, and the loop's pass
            // flushes them together, so a drop of several folders is one read (D-250).
            self.task_batch.extend(dirs);
        }
    }

    /// Starts the read a drop asks for, once the drop's paths are all in: winit sends one
    /// `DroppedFile` per path, and the loop calls this when the pass's drops are done, so two
    /// folders dropped together make one read and one question (D-250). The window's other ways
    /// of adding call it at once, as they always did.
    pub(super) fn task_flush_drops(&mut self) {
        if self.task_batch.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.task_batch);
        self.task_queue.extend(batch);
        self.task_read_next();
    }

    /// Starts the next folder read of the queue on a thread of its own, one at a time: a drop
    /// that arrives while one runs waits for it, so neither set is lost, and the question that
    /// follows covers both (D-250). Its results are the window's only if the window is still the
    /// one it was started for.
    pub(super) fn task_read_next(&mut self) {
        if self.task_job.is_some() {
            return;
        }
        let Some(s) = self.task.as_ref() else {
            self.task_queue.clear();
            self.task_after_decline.clear();
            return;
        };
        if self.task_queue.is_empty() && self.task_after_decline.is_empty() {
            return;
        }
        let window = s.id;
        let waiting: Vec<PathBuf> = self
            .task_held
            .iter()
            .chain(self.task_answer.iter())
            .flat_map(|h| h.paths.clone())
            .collect();
        let known: HashSet<String> = s.files.iter().map(|f| path_key(&f.path)).collect();
        // What the window and a question still hold take their room (D-250).
        let room = task_ui::FILES_MAX.saturating_sub(s.files.len() + waiting.len());
        let held_paths = waiting.iter().map(|path| path_key(path)).collect();
        // A question waiting for its answer is not read past: the walk only counts (D-250), and
        // an answer already given waits for this read to end before the probes start (D-251).
        let probe_now = self.task_held.is_none() && self.task_answer.is_none();
        self.task_fold = self.task_held.is_some();
        let fold = self.task_fold;
        let reading = self
            .task_queue
            .first()
            .map(|p| folder_name(p))
            .unwrap_or_else(|| "the folder".to_string());
        let probe = self.probe();
        let library = self
            .library_dir()
            .filter(|d| !d.as_os_str().is_empty() && d.is_absolute());
        let wake = self.docs.waker();
        let mut paths = std::mem::take(&mut self.task_queue);
        let after_decline = std::mem::take(&mut self.task_after_decline);
        let job = mdshared_app::job::Job::start(
            move || wake(Wake::Task),
            move |cancel, _progress| {
                paths.extend(
                    after_decline
                        .into_iter()
                        .take_while(|_| !cancel.cancelled())
                        .filter(|p| p.is_file()),
                );
                task_read(
                    paths,
                    window,
                    probe,
                    library,
                    known,
                    room,
                    held_paths,
                    probe_now,
                    fold,
                    &|| cancel.cancelled(),
                )
            },
        );
        match job {
            Ok(job) => {
                self.task_job = Some(job);
                if let Some(s) = self.task.as_mut() {
                    s.reading = Some(reading);
                    s.tick += 1;
                }
                self.redraw();
            }
            Err(why) => self.task_say(&format!("Could not read the files: {why}")),
        }
    }

    /// The read on its thread has finished: its files join the window, or its paths wait on the
    /// question (D-248, D-250). A read that was stopped adds nothing; a read started for another
    /// window is dropped, so what a window that is gone found never reaches the next one.
    pub(super) fn task_add_take(&mut self) {
        let Some(job) = self.task_job.as_ref() else {
            return;
        };
        let Some(add) = job.take() else {
            return;
        };
        let cancelled = job.cancelled();
        self.task_job = None;
        self.task_probing = false;
        let current = self.task.as_ref().map(|s| s.id);
        if cancelled || current != Some(add.window) {
            if let Some(s) = self.task.as_mut() {
                s.reading = None;
                s.tick += 1;
            }
            self.redraw();
            return;
        }
        self.task_add_result(add);
    }

    /// A read's result: its files go in, or its paths are held for the question; then the next
    /// queued read starts, or the set is answered (D-250). A read that started while the question
    /// stood and finishes after it was declined adds nothing (D-251).
    fn task_add_result(&mut self, mut add: TaskAdd) {
        if !add.explicit.is_empty() {
            self.task_untake(add.explicit.iter().map(|file| &file.path));
            self.task_add_apply(
                TaskAdd {
                    window: add.window,
                    files: std::mem::take(&mut add.explicit),
                    ..TaskAdd::default()
                },
                false,
            );
        }
        // Any result ends the question it was folded into, whatever it is: a stale mark must
        // never silence a later drop (D-252).
        let declined = std::mem::take(&mut self.task_declined);
        // Every folder that brought nothing speaks for itself — except in a read folded into a
        // question, whose files the question already accounts for (D-252).
        let empty: Vec<String> = if add.fold {
            Vec::new()
        } else {
            add.empty
                .iter()
                .map(|name| format!("Nothing new in {name}."))
                .collect()
        };
        if add.probed {
            self.task_fold = false;
            let mut add = add;
            add.notes.extend(empty);
            self.task_add_apply(add, true);
            self.task_read_more();
            return;
        }
        if add.fold && declined {
            // The question it was folded into was left out: so is it.
            self.task_fold = false;
            if self.task_job.is_none() {
                self.task_read_more();
            }
            return;
        }
        let some_held = !add.walked.is_empty() || self.task_held.is_some();
        if some_held {
            let held = self.task_held.get_or_insert_with(TaskHeld::default);
            let mut known: HashSet<String> = held.paths.iter().map(|p| path_key(p)).collect();
            for path in add.walked {
                if known.insert(path_key(&path)) {
                    held.paths.push(path);
                }
            }
            held.folders += add.folders;
            if held.folder.is_none() {
                held.folder = add.folder;
            }
            held.notes.extend(add.notes);
        } else {
            let mut notes = add.notes.clone();
            notes.extend(empty.clone());
            self.task_say_notes(&notes);
        }
        // A set that waits on the question says what its folders found right away, not when the
        // question is answered (D-252).
        if some_held
            && !empty.is_empty()
            && let Some(s) = self.task.as_mut()
        {
            s.notice = Some(empty.join(" "));
            s.tick += 1;
        }
        if !self.task_queue.is_empty() || !self.task_after_decline.is_empty() {
            self.task_read_next();
            return;
        }
        self.task_decision();
    }

    /// Starts whatever the queue holds, or probes an answer already given, once no read runs
    /// (D-251).
    fn task_read_more(&mut self) {
        if self.task_job.is_some() {
            return;
        }
        if !self.task_queue.is_empty() || !self.task_after_decline.is_empty() {
            self.task_read_next();
            return;
        }
        self.task_decision();
    }

    /// Says what a read left out, or takes an earlier "Stopped…" away, and clears the bar's line
    /// when no read runs any more (D-250).
    fn task_say_notes(&mut self, notes: &[String]) {
        let running = self.task_job.is_some();
        if let Some(s) = self.task.as_mut() {
            if notes.is_empty() {
                s.clear_stopped_note();
            } else {
                s.notice = Some(notes.join(" "));
            }
            if !running {
                s.reading = None;
            }
            s.tick += 1;
        }
        self.redraw();
    }

    /// What a walked set comes to: nothing, the question, or the probes (D-250). The probes wait
    /// for a read that is still running, so no read is ever overwritten (D-251).
    fn task_decision(&mut self) {
        if self.task_job.is_some() {
            return;
        }
        if let Some(answer) = self.task_answer.take() {
            self.task_probe_start(answer);
            return;
        }
        let held_len = self.task_held.as_ref().map_or(0, |h| h.paths.len());
        if held_len == 0 {
            if let Some(s) = self.task.as_mut() {
                s.reading = None;
                s.tick += 1;
            }
            self.redraw();
            return;
        }
        if held_len > task_ui::ASK_FILES {
            self.task_ask_show();
            return;
        }
        let held = self.task_held.take().unwrap_or_default();
        self.task_probe_start(held);
    }

    /// Holds a folder add of more than [`task_ui::ASK_FILES`] files and asks about it where the
    /// window says things: nothing has been read of it, and nothing goes in until "Add them"
    /// (D-250). A read that runs on is a later drop, folded into the same question.
    fn task_ask_show(&mut self) {
        let Some(held) = self.task_held.as_ref() else {
            return;
        };
        let what = if held.folders > 1 {
            format!("{} folders", held.folders)
        } else {
            held.folder
                .clone()
                .unwrap_or_else(|| "the folder".to_string())
        };
        let count = held.paths.len();
        if let Some(s) = self.task.as_mut() {
            s.ask = Some(format!(
                "Add {} files from {what}?",
                import::group_digits(count)
            ));
            // A read that goes on keeps its line beside the question (D-251).
            if self.task_job.is_none() {
                s.reading = None;
            }
            s.tick += 1;
        }
        self.redraw();
    }

    /// "Add them", or Enter, on the question: the held paths are read now, on their own thread,
    /// and added, every one ticked (D-250). A read still running is not overwritten: the answer
    /// waits for it to end (D-251).
    pub(super) fn task_ask_add(&mut self) {
        let held = if self.task.as_ref().is_some_and(|s| s.ask.is_none()) {
            self.task_peers_add().or_else(|| self.task_held.take())
        } else {
            self.task_held.take()
        };
        let Some(held) = held else {
            if let Some(s) = self.task.as_mut() {
                s.ask = None;
                s.tick += 1;
            }
            self.redraw();
            return;
        };
        if let Some(s) = self.task.as_mut() {
            s.ask = None;
            s.tick += 1;
        }
        if self.task_job.is_some() {
            self.task_answer_put(held);
            self.redraw();
            return;
        }
        self.task_probe_start(held);
    }

    /// Puts an answered set where it waits for the read that runs, merged with any set already
    /// waiting: a later answer adds to it and never replaces it (D-254).
    fn task_answer_put(&mut self, held: TaskHeld) {
        match self.task_answer.as_mut() {
            None => self.task_answer = Some(held),
            Some(answer) => {
                let mut known: HashSet<String> = answer.paths.iter().map(|p| path_key(p)).collect();
                for path in held.paths {
                    if known.insert(path_key(&path)) {
                        answer.paths.push(path);
                    }
                }
                answer.folders += held.folders;
                if answer.folder.is_none() {
                    answer.folder = held.folder;
                }
                answer.notes.extend(held.notes);
            }
        }
    }

    /// "Leave them out", or Esc, on the question: nothing is added, and not one of the held files
    /// was read (D-250). A read that was folded into the question goes with it, and the bar's line
    /// stays while that read runs (D-251).
    fn task_ask_leave(&mut self) {
        if let Some(s) = self.task.as_mut()
            && s.ask.is_none()
            && s.parts.peers.take().is_some()
        {
            s.tick += 1;
            self.redraw();
            return;
        }
        self.task_held = None;
        // A set already answered is not the question being left out: it stays, and goes in when
        // the read that runs ends (D-254).
        // Paths a read had folded into the question, or queued for it, are left out with it.
        self.task_declined = self.task_fold && self.task_job.is_some();
        if self.split_runs_inline() {
            self.task_queue.clear();
        } else {
            self.task_after_decline.append(&mut self.task_queue);
        }
        if let Some(s) = self.task.as_mut() {
            s.ask = None;
            if self.task_job.is_none() {
                s.reading = None;
            }
            s.tick += 1;
        }
        if !self.task_after_decline.is_empty() {
            self.task_read_next();
        }
        self.redraw();
    }

    /// The probes of a set the question said yes to, on a thread of their own with the bar's
    /// "Reading…" line (D-250). Called only when no read runs (D-251).
    fn task_probe_start(&mut self, held: TaskHeld) {
        if self.task_job.is_some() {
            // A read still runs: its result is not thrown away for this, and neither is an answer
            // already waiting (D-251, D-254).
            self.task_answer_put(held);
            return;
        }
        // The question these files came from is settled now (D-252).
        self.task_fold = false;
        self.task_declined = false;
        let Some(s) = self.task.as_ref() else {
            return;
        };
        let window = s.id;
        let count = held.paths.len();
        let reading = format!("{} files", import::group_digits(count));
        let notes = held.notes.clone();
        let probe = self.probe();
        let wake = self.docs.waker();
        let job = mdshared_app::job::Job::start(
            move || wake(Wake::Task),
            move |cancel, _progress| {
                task_probe_paths(held.paths, window, notes, probe, &|| cancel.cancelled())
            },
        );
        match job {
            Ok(job) => {
                self.task_job = Some(job);
                self.task_probing = true;
                if let Some(s) = self.task.as_mut() {
                    s.reading = Some(reading);
                    s.ask = None;
                    s.tick += 1;
                }
                self.redraw();
            }
            Err(why) => self.task_say(&format!("Could not read the files: {why}")),
        }
    }

    /// Esc while a folder is being read stops it: nothing of it is added, and the paths waiting
    /// on the question, or answered into a probe, go with it (D-248, D-251). True when one was
    /// being read.
    pub(super) fn task_add_stop(&mut self) -> bool {
        let Some(job) = self.task_job.take() else {
            return false;
        };
        job.cancel();
        self.task_queue.clear();
        let waiting = self.task_held.take().map_or(0, |h| h.paths.len())
            + self.task_answer.take().map_or(0, |h| h.paths.len());
        self.task_declined = false;
        self.task_fold = false;
        // A probe job of the question's files is stopped too, and the button comes back (D-253).
        self.task_probing = false;
        if let Some(s) = self.task.as_mut() {
            let name = s.reading.take();
            s.ask = None;
            let said = match (name, waiting) {
                (Some(name), 0) => format!("Stopped: {name} was not added."),
                (Some(name), n) => format!(
                    "Stopped: {name} was not added, and the {} files waiting for the question were left out.",
                    import::group_digits(n)
                ),
                (None, 0) => "Stopped.".to_string(),
                (None, n) => format!(
                    "Stopped, and the {} files waiting for the question were left out.",
                    import::group_digits(n)
                ),
            };
            s.notice = Some(said);
            s.tick += 1;
        }
        self.redraw();
        true
    }

    /// Adds what was read to the window, each new path once, within the room the window has left
    /// (D-251), and says what a walk left out. A later add that stops nowhere takes an earlier
    /// "Stopped…" away (D-248). Only a result of a folder read clears the bar's "Reading…" line
    /// (D-250).
    fn task_add_apply(&mut self, add: TaskAdd, clear_reading: bool) {
        let Some(s) = self.task.as_mut() else {
            return;
        };
        if s.id != add.window {
            return;
        }
        let mut known: HashSet<String> = s.files.iter().map(|f| path_key(&f.path)).collect();
        let mut notes = add.notes;
        for file in add.files {
            if known.contains(&path_key(&file.path)) {
                continue;
            }
            if s.files.len() >= task_ui::FILES_MAX {
                // The window has no room left: what is over is left out, and said (D-251).
                notes.push(format!(
                    "Stopped at {} files; the rest was left out.",
                    import::group_digits(task_ui::FILES_MAX)
                ));
                break;
            }
            known.insert(path_key(&file.path));
            s.files.push(file);
        }
        s.recount_limit();
        if notes.is_empty() {
            s.clear_stopped_note();
        } else {
            s.notice = Some(notes.join(" "));
        }
        if clear_reading {
            s.reading = None;
        }
        s.tick += 1;
        if self
            .task
            .as_ref()
            .is_some_and(|s| s.task == TaskKind::Parts)
        {
            self.task_parts_origin();
        }
        self.notes_prepare(false);
        self.sent_whole_once();
        self.redraw();
    }

    /// Takes the paths just added out of what waits on the question, so a file dropped once more
    /// as itself is not counted twice (D-251).
    fn task_untake<'a>(&mut self, paths: impl Iterator<Item = &'a PathBuf>) {
        let keys: HashSet<String> = paths.map(|p| path_key(p)).collect();
        for held in [&mut self.task_held, &mut self.task_answer]
            .into_iter()
            .flatten()
        {
            held.paths.retain(|p| !keys.contains(&path_key(p)));
        }
        if self.task_held.as_ref().is_some_and(|h| h.paths.is_empty()) {
            self.task_held = None;
        }
        if self
            .task_answer
            .as_ref()
            .is_some_and(|h| h.paths.is_empty())
        {
            self.task_answer = None;
        }
    }

    /// Ends the window's folder read and its question: the read is stopped, the paths waiting for
    /// it and the files waiting on the question go, and the bar's line clears. Every path that
    /// ends or replaces the window calls it, so nothing a window found reaches the next (D-250).
    fn task_add_forget(&mut self) {
        if let Some(job) = self.task_job.take() {
            job.cancel();
        }
        self.task_queue.clear();
        self.task_after_decline.clear();
        self.task_batch.clear();
        self.task_held = None;
        self.task_answer = None;
        self.task_fold = false;
        self.task_declined = false;
        self.task_probing = false;
        if let Some(s) = self.task.as_mut() {
            s.reading = None;
            s.ask = None;
        }
    }
    /// What a file is to a task: text, a picture or another kind, and the reason it is left out
    /// when it is. A picture's bytes are never read; nor a PDF's or a Word file's.
    pub(super) fn task_probe(&self, path: &Path) -> FileEntry {
        self.probe().file(path)
    }

    /// The window's state a probe reads, copied: a folder's probes run on a thread that reads none
    /// of the window (D-248).
    pub(super) fn probe(&self) -> Probe {
        Probe {
            limits: task_ui::Limits::of(&self.docs.prefs),
            load: self.docs.load_options(),
            listed: self
                .docs
                .library
                .entries()
                .map(|(_, e)| e.path.clone())
                .collect(),
        }
    }

    /// "AI task on this note / these N notes…" (pictures plan 4.2): the window on the notes
    /// under pane row `i`, folded or not, on Edit each, saying where they came from.
    pub(super) fn task_from_library(&mut self, i: usize) {
        let Some(row) = self.ui.library.rows.get(i).cloned() else {
            return;
        };
        let notes = crate::library_pane::notes_under(&self.docs.library, &row);
        if notes.is_empty() {
            self.docs
                .set_toast("There is no note under it with a file to work on.");
            self.redraw();
            return;
        }
        // A window parked by "Show what is sent" comes back as it was, its task, files and
        // plan with it (audit 4, B7): the notes are not put into it.
        if self.task_parked.is_some() {
            self.task_open(TaskKind::Rewrite, Vec::new());
            self.docs.set_toast(
                "The AI task window you left is back as it was. Close it to start one on these \
                 notes.",
            );
            self.redraw();
            return;
        }
        let from = self.ui.library.came_from(i, notes.len());
        let origin = (notes.len() == 1).then(|| (notes[0].clone(), self.ui.library.group_file(i)));
        self.task_open_then(TaskKind::Rewrite, notes, move |app| {
            if app.task.as_ref().is_none_or(|s| s.busy()) {
                return;
            }
            app.task_act(Hit::Kind(TaskKind::Rewrite));
            if let Some(s) = app.task.as_mut() {
                s.from = Some(from);
                s.parts.origin = origin;
                s.tick += 1;
            }
            app.redraw();
        });
    }

    /// "AI task on this file…": the window with the tab's file, on File them, or on Rewrite
    /// them when the library lists the file already (pictures plan 4.1: a note of the library is
    /// filed; what is left is to work on it). A parked window comes back on its own task.
    pub(super) fn task_open_on_file(&mut self, path: PathBuf) {
        let listed = self
            .docs
            .library
            .entries()
            .any(|(_, e)| crate::library_pane::same_note(&e.path, &path));
        let parked = self.task_parked.is_some();
        let kind = if listed {
            TaskKind::Rewrite
        } else {
            TaskKind::File
        };
        self.task_open_then(kind, vec![path.clone()], move |app| {
            if listed && !parked && app.task.as_ref().is_some_and(|s| !s.busy()) {
                app.task_act(Hit::Kind(TaskKind::Rewrite));
            }
            if !parked && let Some(s) = app.task.as_mut() {
                s.parts.origin = Some((path, None));
            }
        });
    }

    /// The link of a report to File its parts: the window opens on that task with `path` as its
    /// source, as a note's own menu does (`task_parts_origin`), with the AI task's usual checks
    /// still to come at Run. Nothing is read or sent until the owner presses the button.
    pub(super) fn task_open_parts_from(&mut self, path: PathBuf) {
        // A window parked by "Show what is sent" comes back as it was, as the Notes pane's route
        // brings it back (audit 4, B7): the note is not put into it, nor its task changed.
        if self.task_parked.is_some() {
            self.task_open(TaskKind::Parts, Vec::new());
            self.docs.set_toast(
                "The AI task window you left is back as it was. Close it to start File its parts \
                 from this note.",
            );
            self.redraw();
            return;
        }
        let Some(library) = self.library_dir() else {
            return;
        };
        let path = path.to_owned();
        let revision = self.library_read_revision;
        self.read_for_workflow(
            ReadLane::TaskOpen,
            move |_stop| check_parts_source(&path, &library).map(|read| (path, read)),
            move |app, result| {
                match result {
                    Ok((path, read)) if revision == app.library_read_revision => {
                        app.library_hold_read(read);
                        app.task_open_loaded(TaskKind::Parts, Vec::new());
                        app.task_refresh_prompts();
                        if let Some(s) = app.task.as_mut() {
                            s.parts.origin = Some((path.clone(), None));
                        }
                        app.task_add_paths(vec![path]);
                        app.task_parts_origin();
                    }
                    Ok(_) => app
                        .docs
                        .fail_toast("The library changed. Open File its parts again."),
                    Err(why) => app.docs.fail_toast(&why),
                }
                app.redraw();
            },
        );
    }

    /// A one-note window keeps its original task until File its parts is chosen.
    fn task_parts_origin(&mut self) {
        let Some(s) = self.task.as_mut() else { return };
        let Some((source, group)) = s.parts.origin.clone() else {
            return;
        };
        let same = |p: &Path| mdshared_app::paths::same_path(&source, p);
        let Some(i) = s.files.iter().position(|f| same(&f.path)) else {
            return;
        };
        s.parts.origin = None;
        s.parts.group = group.clone().map(|g| (source.clone(), g));
        s.parts.select_source(i);
        s.recount_limit();
        if s.parts.source() != Some(i) {
            return;
        }
        let Some(group) = self.docs.library.groups.iter().find(|g| {
            group
                .as_ref()
                .is_none_or(|p| mdshared_app::paths::same_path(p, &g.file))
                && g.entries.iter().any(|e| same(&e.path))
        }) else {
            return;
        };
        let mut seen: HashSet<_> = s.files.iter().map(|f| path_key(&f.path)).collect();
        let paths = group
            .entries
            .iter()
            .filter(|e| !e.missing && !same(&e.path) && seen.insert(path_key(&e.path)))
            .map(|e| e.path.clone())
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            s.parts.peers = Some(PeerOffer {
                group: group.name.clone(),
                paths,
            });
        }
    }

    fn task_peers_add(&mut self) -> Option<TaskHeld> {
        let s = self.task.as_mut()?;
        let offer = s.parts.peers.take()?;
        let known: HashSet<_> = s.files.iter().map(|f| path_key(&f.path)).collect();
        let paths = offer
            .paths
            .into_iter()
            .filter(|p| !known.contains(&path_key(p)))
            .collect();
        Some(TaskHeld {
            paths,
            ..TaskHeld::default()
        })
    }

    /// The row of the Notes pane the keyboard is on, when the pane has the keyboard: "AI
    /// task…" then works on it (pictures plan 4.2).
    pub(super) fn library_row_has_notes(&self, i: usize) -> bool {
        self.ui.library.rows.get(i).is_some_and(|row| {
            !crate::library_pane::notes_under(&self.docs.library, row).is_empty()
        })
    }

    pub(super) fn library_keyboard_row(&self) -> Option<usize> {
        let pane = &self.ui.library;
        if !(self.ui.panes.files && pane.on && pane.focused) {
            return None;
        }
        pane.cur.filter(|&i| {
            pane.rows
                .get(i)
                .is_some_and(|r| r.kind != crate::library_pane::Kind::Editing)
        })
    }

    /// "Add…": the menu of what can be added (D-207): each open tab's file by name, the
    /// document in front first and said so, those already in the window left out; then
    /// "Files…". The document in front is never added by itself.
    pub(super) fn task_add_menu(&mut self) {
        self.hide_tip();
        let active = self.docs.active();
        let mut tabs: Vec<(bool, PathBuf, String)> = self
            .docs
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.path.clone().map(|p| (Some(i) == active, p, d.name())))
            .collect();
        tabs.sort_by_key(|(front, _, _)| !*front);
        let Some(s) = self.task.as_mut() else { return };
        // As many tabs as the card has room for under the button, the one in front first, and
        // "Files…" always last and on screen (review of phase E, 5).
        let lines = task_ui::add_menu_lines(s.win.0, s.win.1);
        let mut items: Vec<task_ui::AddItem> = tabs
            .into_iter()
            .filter(|(_, p, _)| {
                !s.files
                    .iter()
                    .any(|f| crate::library_pane::same_note(&f.path, p))
            })
            .map(|(front, path, name)| task_ui::AddItem::Tab { path, name, front })
            .take(lines.saturating_sub(1))
            .collect();
        items.push(task_ui::AddItem::Files);
        s.add_items = items;
        s.add_open = !s.add_open;
        s.dest_open = false;
        s.tick += 1;
        self.redraw();
    }

    /// "Files…": the file dialog, then the same path as a drop.
    pub(super) fn task_pick_files(&mut self) {
        let Some(task) = self.task.as_ref().filter(|_| !self.dialog_busy) else {
            return;
        };
        let id = task.id;
        let pictures = task.task == TaskKind::Notes;
        let start = self.docs.active_doc().and_then(|d| d.path.clone());
        let start = start.as_deref().and_then(Path::parent);
        // Windows runs a nested message loop while the picker is open. winit dispatches input
        // buffered in that loop after this call returns, so leave the picker in charge until
        // its posted answer arrives, including on cancel.
        self.dialog_busy = true;
        let wake = self.docs.waker();
        #[cfg(windows)]
        wake(Wake::TaskFiles(
            id,
            platform::pick_task_files(start, pictures, self.window.as_deref()),
        ));
        #[cfg(not(windows))]
        platform::pick_task_files_async(start, pictures, move |files| {
            wake(Wake::TaskFiles(id, files));
        });
    }

    /// The window's keys. It takes every key while it is open, as the plan screen does.
    pub(super) fn task_key(&mut self, name: Option<KeyName>, typed: Option<&str>) {
        if self.task.as_ref().is_some_and(|s| s.filing) {
            return;
        }
        let Some(name) = name else { return };
        // An overlay can close on Enter. Its repeats must not act on what took its place.
        if self.dialog_busy || self.key_repeat && name == KeyName::Enter {
            return;
        }
        if self.sent_card_open() {
            return self.sent_card_key(name);
        }
        if self.task_edit_menu_open() {
            self.task_field_key(&name, typed);
            return;
        }
        let mods = self.mods;
        // The open prompt history has the keys first (D-312); a key it does not take closes it
        // and goes on.
        if self.task.as_ref().is_some_and(|s| s.history_open) && self.task_history_key(&name, mods)
        {
            return;
        }
        if self.task.as_ref().is_some_and(|s| s.parts.picker.is_open()) {
            self.task_parts_picker(|picker, field| picker.key(field, &name, mods));
            if name != KeyName::Tab {
                return;
            }
        }
        // The title being typed on File them's plan has Enter, Escape and Tab first (phase 5):
        // Enter keeps it, Escape leaves the title as it was, Tab keeps it and goes on.
        if self.task.as_ref().is_some_and(|s| s.title_edit.is_some()) {
            match name {
                KeyName::Enter => {
                    if let Some(s) = self.task.as_mut() {
                        s.commit_title_edit();
                    }
                    self.task_check_copy_names(false);
                    self.caret_reset();
                    self.redraw();
                    return;
                }
                KeyName::Escape => {
                    if let Some(s) = self.task.as_mut() {
                        s.cancel_title_edit();
                    }
                    self.caret_reset();
                    self.redraw();
                    return;
                }
                KeyName::Tab => {
                    if let Some(s) = self.task.as_mut() {
                        s.commit_title_edit();
                    }
                    self.task_check_copy_names(false);
                }
                _ => {}
            }
        }
        // F2 types the title of a placed row of File them's plan anew: the row under the
        // pointer, else the one last pressed, else the first whose name is refused.
        if name == KeyName::F(2) && !self.mods.ctrl && !self.mods.alt {
            if let Some(s) = self.task.as_mut()
                && let Some(i) = s.title_target(self.ui.mouse)
                && s.start_title_edit(i)
            {
                self.cancel_workflow_read(ReadLane::CopyNames);
                self.caret_reset();
                self.redraw();
            }
            return;
        }
        // Escape stops a request first, then closes a list, then the window.
        if name == KeyName::Escape {
            if self.task_stop_request() {
                return;
            }
            if self
                .task
                .as_ref()
                .is_some_and(|s| s.dest_open || s.add_open || s.options_open)
            {
                if let Some(s) = self.task.as_mut() {
                    s.dest_open = false;
                    s.add_open = false;
                    s.options_open = false;
                    s.tick += 1;
                }
                self.redraw();
                return;
            }
            // In a field with words in it (the instruction, the section, the new group's name,
            // whose hint says "Esc leaves it"), Esc leaves the field first. An empty field is no
            // work to lose, and Esc closes as it always did.
            let leave = self
                .task
                .as_ref()
                .is_some_and(|s| s.focused_text().is_some_and(|t| !t.is_empty()));
            if leave {
                if let Some(s) = self.task.as_mut() {
                    s.focus = Focus::None;
                    s.take_back_notice();
                    s.tick += 1;
                }
                self.redraw();
                return;
            }
            // With no menu, dropdown or field in the way, Esc declines the offer (D-250).
            if self.task.as_ref().is_some_and(TaskScreen::has_offer) {
                self.task_ask_leave();
                return;
            }
            // Otherwise a folder being read is stopped, and nothing of it is added (D-248).
            if self.task_add_stop() {
                return;
            }
            // A window holding files or words says once, in the window, what closing drops; the
            // next Esc closes it. A kept plan says its own (D-228), in `task_close_asked`.
            if let Some(s) = self.task.as_mut() {
                let plan_kept = s.task != TaskKind::File && s.has_plan();
                if !plan_kept && s.holds_setup() && !s.esc_warned {
                    s.esc_warned = true;
                    s.notice = Some(s.esc_warning());
                    s.tick += 1;
                    self.redraw();
                    return;
                }
            }
            self.task_close_asked();
            return;
        }
        // Any other key takes back what the window said, and Esc's and Cancel's warnings with
        // it.
        if let Some(s) = self.task.as_mut() {
            s.take_back_notice();
        }
        if let Some(s) = self.task.as_mut()
            && (s.add_open || s.options_open && name == KeyName::Enter)
        {
            s.add_open = false;
            s.tick += 1;
            if name == KeyName::Enter {
                s.options_open = false;
                self.redraw();
                return;
            }
        }
        if self.task.as_ref().is_some_and(|s| s.busy()) {
            return;
        }
        // Ctrl+V with a picture on the clipboard adds it (pictures plan 4.1); text goes to the
        // field as before.
        if name == KeyName::Char('v') && mods.ctrl && !mods.alt && self.notes_paste() {
            return;
        }
        if self.task.as_ref().is_some_and(|s| s.dest_open) {
            self.task_dest_key(&name, mods);
            return;
        }
        if name == KeyName::PageDown || name == KeyName::PageUp {
            if let Some(s) = self.task.as_mut() {
                let dy = if name == KeyName::PageDown {
                    160.0
                } else {
                    -160.0
                };
                s.list.scroll_by(dy);
                s.tick += 1;
            }
            self.redraw();
            return;
        }
        if name == KeyName::Tab {
            if let Some(s) = self.task.as_mut() {
                s.focus = if s.task == TaskKind::Parts {
                    s.parts.key_focus = true;
                    match (s.focus, mods.shift) {
                        (Focus::Instruction, false) | (Focus::SourceMode, true) => Focus::TakeFrom,
                        (Focus::TakeFrom, false) | (Focus::Instruction, true) => Focus::SourceMode,
                        _ => Focus::Instruction,
                    }
                } else {
                    match s.focus {
                        Focus::Instruction if s.new_group.is_some() => Focus::NewGroup,
                        Focus::Instruction if s.task == TaskKind::File => Focus::Section,
                        Focus::Section | Focus::NewGroup => Focus::Instruction,
                        _ => Focus::Instruction,
                    }
                };
                s.tick += 1;
            }
            self.redraw();
            return;
        }
        let focus = self.task.as_ref().map(|s| s.focus);
        if focus == Some(Focus::TakeFrom) {
            self.task_parts_picker(|picker, field| {
                let key = if name == KeyName::Down && !mods.alt && !mods.ctrl && !mods.shift {
                    KeyName::Space
                } else {
                    name
                };
                picker.key(field, &key, mods)
            });
            return;
        }
        if focus == Some(Focus::SourceMode)
            && !mods.ctrl
            && !mods.alt
            && matches!(name, KeyName::Left | KeyName::Right)
        {
            self.task_act(Hit::PartsTake(name == KeyName::Left));
            return;
        }
        // Alt+Down in the box opens the prompt history, as it opens a drop-down list.
        if name == KeyName::Down
            && mods.alt
            && !mods.ctrl
            && focus == Some(Focus::Instruction)
            && self.task.as_ref().is_some_and(|s| s.history_on)
        {
            self.task_history_open();
            return;
        }
        if name == KeyName::Enter {
            if focus == Some(Focus::NewGroup) {
                // The field has the key first, as it always had (D-250).
                self.task_new_group_commit();
            } else if self.task.as_ref().is_some_and(TaskScreen::has_offer) {
                // The instruction doesn't take Enter; both offers answer it here (D-250).
                self.task_ask_add();
            } else if focus == Some(Focus::None) {
                // Out of the fields Enter runs nothing: it puts the keyboard back in the
                // instruction, where the next Enter runs the task as it always did.
                if let Some(s) = self.task.as_mut() {
                    s.focus = Focus::Instruction;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            } else {
                self.task_run();
            }
            return;
        }
        // Esc left the fields: a printable character puts the keyboard back in the
        // instruction (review of the task fixes, 16).
        let printable = typed.is_some_and(|t| !t.is_empty() && !t.chars().any(char::is_control));
        if let Some(s) = self.task.as_mut()
            && s.focus == Focus::None
            && printable
            && !mods.ctrl
            && !mods.alt
        {
            s.focus = Focus::Instruction;
        }
        self.task_field_key(&name, typed);
        self.caret_reset();
        self.redraw();
    }

    fn task_dest_key(&mut self, name: &KeyName, mods: crate::keys::Mods) {
        let _ = mods;
        let Some(s) = self.task.as_mut() else { return };
        let items = s.groups.len() + 2;
        let cur = s.dest_hot.unwrap_or(0);
        match name {
            KeyName::Up => s.dest_hot = Some(cur.saturating_sub(1)),
            KeyName::Down => s.dest_hot = Some((cur + 1).min(items.saturating_sub(1))),
            KeyName::Enter | KeyName::Space => {
                let k = s.dest_hot.unwrap_or(0);
                s.dest_open = false;
                self.task_choose_dest(k);
            }
            KeyName::Escape => s.dest_open = false,
            _ => {}
        }
        if let Some(s) = self.task.as_mut() {
            s.tick += 1;
        }
        self.redraw();
    }

    fn task_check_copy_names(&mut self, writing: bool) {
        let Some(screen) = self.task.as_ref() else {
            return;
        };
        let id = screen.id;
        let dest = screen.group().cloned();
        let mode = screen.files_go;
        let input = screen.copy_name_inputs();
        if input.is_empty() {
            self.cancel_workflow_read(ReadLane::CopyNames);
            if let Some(screen) = self.task.as_mut() {
                screen.install_copy_names(Vec::new());
            }
            if writing {
                self.task_file_write_checked();
            }
            return;
        }
        let expected = input.clone();
        self.read_for_workflow(
            ReadLane::CopyNames,
            move |stop| input.read(stop),
            move |app, names| {
                let Some(screen) = app.task.as_mut().filter(|screen| {
                    screen.id == id
                        && screen.title_edit.is_none()
                        && screen.group() == dest.as_ref()
                        && screen.files_go == mode
                        && screen.copy_name_inputs() == expected
                }) else {
                    return;
                };
                let before = writing.then(|| approved_copy_names(screen));
                screen.install_copy_names(names);
                if let Some(before) = before {
                    let changed = approved_copy_names(screen) != before;
                    if changed {
                        app.task_say(task_ui::NAMES_CHANGED);
                    } else {
                        app.task_file_write_checked();
                    }
                }
                app.redraw();
            },
        );
    }

    fn task_choose_dest(&mut self, k: usize) {
        let Some(s) = self.task.as_mut() else { return };
        if k < s.groups.len() {
            s.dest = DestChoice::Group(k);
            s.new_group = None;
            s.focus = Focus::Instruction;
        } else if k == s.groups.len() {
            s.dest = DestChoice::New(String::new());
            s.new_group = Some(mdshared_ui::textfield::TextField::new());
            s.focus = Focus::NewGroup;
        } else {
            s.dest = DestChoice::Decide;
            s.new_group = None;
            s.focus = Focus::Instruction;
        }
        // Another group is another folder: the copies' names are looked at there (phase 5).
        s.tick += 1;
        self.task_check_copy_names(false);
        self.caret_reset();
        self.redraw();
    }

    /// Enter on the new group's name: the group is made in the library folder, and chosen.
    pub(super) fn task_new_group_commit(&mut self) {
        let Some(name) = self
            .task
            .as_ref()
            .and_then(|s| s.new_group.as_ref())
            .map(|f| f.text().trim().to_string())
            .filter(|n| !n.is_empty())
        else {
            return;
        };
        let Some(root) = self.library_dir() else {
            return;
        };
        let Some(stem) = super::library_write::file_stem_for(&name) else {
            self.task_say(&crate::commands::strings::library_not_a_name(&name));
            return;
        };
        let Some(text) = mdshared_app::library::new_group_with_home(&name, Some(Path::new(&stem)))
        else {
            return;
        };
        if self.disk_busy() {
            return;
        }
        let Some(id) = self.task.as_ref().map(|s| s.id) else {
            return;
        };
        let origin = super::disk_scan::WindowOrigin::of(self, ReadLane::CopyNames);
        let approved_name = name.clone();
        let file = root.join(format!("{stem}.md"));
        let group = Group {
            name: name.clone(),
            file: file.clone(),
            home: root.join(mdshared_app::library::folder_name(&name)),
        };
        let revision = self.library_read_revision;
        let work = move || {
            let result = super::plan_write::make_split_library(&root)
                .and_then(|()| {
                    let count = super::plan_write::library_files(&root)?;
                    if count >= mdshared_app::library::MAX_FILES {
                        return Err(std::io::Error::other(
                            "the library already has the maximum number of groups",
                        ));
                    }
                    mdshared_app::files::create_new(&file, text.as_bytes())
                })
                .map(|()| crate::library_pane::read_library_for_commit(&root));
            super::plan_write::SplitWork::ListingEdited(Box::new(
                move |app, present| match result {
                    Ok(read) => {
                        let current = origin.current(app, ReadLane::CopyNames);
                        app.library_after_disk_change(read.filter(|_| present), revision);
                        app.workflow_refresh_tabs();
                        let Some(s) = app.task.as_mut().filter(|s| {
                            present
                                && current
                                && s.id == id
                                && s.new_group
                                    .as_ref()
                                    .is_some_and(|field| field.text().trim() == approved_name)
                        }) else {
                            return;
                        };
                        let i = s
                            .groups
                            .iter()
                            .position(|g| g.file == group.file)
                            .unwrap_or_else(|| {
                                s.groups.push(group);
                                s.groups.len() - 1
                            });
                        s.dest = DestChoice::Group(i);
                        s.new_group = None;
                        s.focus = Focus::Instruction;
                        s.tick += 1;
                        app.task_check_copy_names(false);
                        app.redraw();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        app.task_say(&crate::commands::strings::library_exists(&format!(
                            "{stem}.md"
                        )));
                    }
                    Err(e) => {
                        app.task_say(&crate::commands::strings::library_failed(&e.to_string()))
                    }
                },
            ))
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            if let super::plan_write::SplitWork::ListingEdited(apply) = work() {
                apply(self, true);
            }
        } else {
            self.start_split_work(work);
        }
    }

    pub(super) fn task_pointer(&mut self, x: f32, y: f32) {
        if self.sent_card_open() {
            return self.sent_card_pointer(x, y);
        }
        if self.task_bar_drag(x, y) {
            return;
        }
        if self.task_field_pointer((x, y)) {
            return;
        }
        if self.task.as_ref().is_some_and(|s| s.parts.picker.is_open()) {
            self.task_parts_picker(|picker, _| {
                if picker.pointer(x, y) {
                    DropOutcome::Redraw
                } else {
                    DropOutcome::None
                }
            });
            return;
        }
        let entry = self.task.as_ref().and_then(|s| s.hit_box_at(x, y));
        let history_open = self.task.as_ref().is_some_and(|s| s.history_open);
        // While the prompt history is open nothing under it lights up. A line under the pointer
        // lights up as `hover`; the line the keys are on stays where it is (D-312).
        let hit = entry
            .map(|(h, _)| h)
            .filter(|h| !matches!(h, Hit::Card | Hit::Body))
            .filter(|h| !history_open || h.is_history());
        let tip = match entry {
            Some((Hit::Kind(kind), r))
                if self
                    .task
                    .as_ref()
                    .is_some_and(|s| !s.add_open && !s.dest_open && !s.options_open) =>
            {
                Some((kind, r))
            }
            _ => None,
        };
        self.task_point_tip(tip, (x, y), Instant::now);
        let text = matches!(
            hit,
            Some(Hit::Field | Hit::Section | Hit::NewGroupField | Hit::TitleField)
        ) && self.task.as_ref().is_some_and(|s| !s.busy());
        self.set_cursor(if text {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        });
        if let Some(s) = self.task.as_mut()
            && s.hover != hit
        {
            s.hover = hit;
            s.tick += 1;
            self.redraw();
        }
    }

    /// The shared hover timer owns rest, warm neighbours and press suppression. A move on
    /// the same shown segment needs no timer change, new text, allocation or redraw.
    pub(super) fn task_point_tip(
        &mut self,
        segment: Option<(TaskKind, Rect)>,
        at: (f32, f32),
        now: impl FnOnce() -> Instant,
    ) {
        use crate::ui::Hit as TipHit;
        let key = segment.map(|(kind, _)| TipHit::TaskSegment(kind));
        if key.is_none()
            && self.ui.tip_point.is_none()
            && !self
                .task
                .as_ref()
                .is_some_and(|s| matches!(s.hover, Some(Hit::Kind(_))))
        {
            return;
        }
        if self.ui.tip_point == Some((key, at))
            || (key.is_some()
                && self.ui.tip_point.is_some_and(|(last, _)| last == key)
                && self.ui.tip.waiting().is_none()
                && self.ui.tip.shown().is_none())
            || segment.is_some_and(|(_, anchor)| {
                self.ui
                    .tip
                    .shown()
                    .is_some_and(|o| Some(o.key) == key && o.anchor == anchor)
            })
        {
            return;
        }
        // Keep no coordinate for a point off the switch. Crossing the edge still reaches
        // the toolkit once, to clear a pressed segment's suppression.
        self.ui.tip_point = key.map(|_| (key, at));
        let over = segment
            .zip(key)
            .map(|((kind, anchor), key)| mdshared_ui::tooltip::Over {
                key,
                text: task_ui::tip(kind, self.task.as_ref().is_some_and(|s| s.ai_on)),
                anchor,
            });
        if self.ui.tip.hover_at(now(), over, at) {
            self.redraw();
        }
    }

    fn task_tip_press(&mut self, hit: Option<Hit>) {
        use crate::ui::Hit as TipHit;
        let key = match hit {
            Some(Hit::Kind(kind)) => Some(TipHit::TaskSegment(kind)),
            _ => None,
        };
        let was_shown = self.ui.tip.shown().is_some();
        self.ui.tip.press(key);
        // Keep a target for the departure even if no move follows this press until the
        // pointer leaves the segment.
        self.ui.tip_point = key.map(|_| (key, self.ui.mouse));
        if was_shown {
            self.redraw();
        }
    }

    pub(super) fn task_press(&mut self) {
        if self.sent_card_open() {
            return self.sent_card_press();
        }
        let (x, y) = self.ui.mouse;
        let hit = self.task.as_ref().and_then(|s| s.hit_at(x, y));
        self.task_tip_press(hit);
        if self.task_history_press(hit) {
            return;
        }
        if let Some(s) = self.task.as_mut() {
            let dismiss = (s.add_open
                && !matches!(hit, Some(Hit::AddFiles | Hit::AddItem(_) | Hit::Popover)))
                || (s.options_open
                    && !matches!(
                        hit,
                        Some(Hit::Options | Hit::HowMany(_) | Hit::Tick(_) | Hit::Popover)
                    ))
                || (s.dest_open
                    && !matches!(hit, Some(Hit::Dest | Hit::DestItem(_) | Hit::Popover)));
            if dismiss {
                s.add_open = false;
                s.options_open = false;
                s.dest_open = false;
                s.pressed = None;
                s.tick += 1;
                self.redraw();
                return;
            }
        }
        if let Some(s) = self.task.as_mut()
            && s.parts.key_focus
        {
            s.parts.key_focus = false;
            s.tick += 1;
            if matches!(s.focus, Focus::TakeFrom | Focus::SourceMode) {
                s.focus = Focus::Instruction;
                self.caret_reset();
            }
        }
        // A press anywhere but in the title being typed (or its edit menu) leaves the title as it
        // was, as a press beside a rename on the parts card does (phase 5).
        if hit != Some(Hit::TitleField)
            && let Some(s) = self.task.as_mut()
            && !s.field_inputs[3].menu_open()
            && s.cancel_title_edit()
        {
            self.redraw();
        }
        if self.task_field_press(false) {
            return;
        }
        if self.task_parts_picker(|picker, field| picker.press(field, x, y)) {
            return;
        }
        let mut bar_took = false;
        if let Some(s) = self.task.as_mut() {
            s.pressed = hit.filter(|h| !matches!(h, Hit::Card | Hit::Body | Hit::Thumb));
            // The list's scroll bar: a press on the thumb takes it, one on the track pages
            // towards it and holds it.
            if matches!(hit, Some(Hit::Track | Hit::Thumb)) {
                let (bars, mut vp) = (task_list_bars(s), task_list_vp(s));
                // A page keeps a tenth of the view, as the main window's other scrollers.
                s.list.bar = s.list.bar.overlap(f64::from(s.list.view) * 0.1);
                let out = s.list.bar.press(&mut vp, bars, x, y, Instant::now());
                if out.scrolled {
                    s.list.scroll = vp.at().1 as f32;
                }
                if out.taken() {
                    s.pressed = None;
                    bar_took = true;
                }
            }
            s.tick += 1;
        }
        if bar_took {
            self.redraw();
        }
        self.redraw();
    }

    /// A move with the list's bar held: the thumb follows the pointer, or a held track's repeat
    /// learns where it is. False when no bar is held.
    fn task_bar_drag(&mut self, x: f32, y: f32) -> bool {
        let Some(s) = self.task.as_mut() else {
            return false;
        };
        if s.list.bar.held().is_none() {
            return false;
        }
        let (bars, mut vp) = (task_list_bars(s), task_list_vp(s));
        let out = s.list.bar.pointer_move(&mut vp, bars, x, y);
        if out.scrolled {
            s.list.scroll = vp.at().1 as f32;
            s.tick += 1;
            self.redraw();
        }
        true
    }

    /// The repeat of a held track on the list's bar, or the sent card's, when it is due; the
    /// deadline to wake for next.
    pub(super) fn task_bar_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.sent_card_open() {
            return self.sent_card_bar_tick(now);
        }
        let mut paged = false;
        let next = {
            let s = self.task.as_mut()?;
            let due = s.list.bar.deadline()?;
            if now < due {
                return Some(due);
            }
            let (bars, mut vp) = (task_list_bars(s), task_list_vp(s));
            let out = s.list.bar.tick(&mut vp, bars, now);
            if out.scrolled {
                s.list.scroll = vp.at().1 as f32;
                paged = true;
            }
            s.list.bar.deadline()
        };
        if paged && let Some(s) = self.task.as_mut() {
            s.tick += 1;
        }
        if paged {
            self.redraw();
        }
        next
    }

    pub(super) fn task_release(&mut self) {
        if self.sent_card_open() {
            return self.sent_card_release();
        }
        if self.task_field_release() {
            return;
        }
        let (x, y) = self.ui.mouse;
        if self.task_parts_picker(|picker, field| picker.release(field, x, y)) {
            return;
        }
        let Some(s) = self.task.as_mut() else { return };
        // The release is forwarded even when the bar did not take the press, so its hover works.
        let _ = s.list.bar.release(task_list_bars(s), x, y);
        let Some(pressed) = s.pressed.take() else {
            return;
        };
        s.tick += 1;
        self.redraw();
        let Some(s) = self.task.as_ref() else { return };
        if s.hit_at(x, y) != Some(pressed) {
            return;
        }
        self.task_act(pressed);
    }

    pub(super) fn task_act(&mut self, hit: Hit) {
        if self.task.as_ref().is_some_and(|s| s.filing) {
            return;
        }
        // While a request is out the window takes no key that changes what it asked about, and
        // no click either: the task, the files, the prompt and the group stay as they were sent
        // (audit 4, B5). Stop, Cancel and the scrollbars still work.
        // A click takes back what the window said, and Esc's warning with it; a click on
        // anything but Cancel takes back Cancel's warning too, so the next Cancel warns again.
        if let Some(s) = self.task.as_mut() {
            let close_warned = s.close_warned && hit == Hit::Cancel;
            let switch_warned = s.switch_warned.filter(|&k| hit == Hit::Kind(k));
            s.take_back_notice();
            s.close_warned = close_warned;
            s.switch_warned = switch_warned;
        }
        let asking = self.task.as_ref().is_some_and(|s| s.busy());
        if asking
            && matches!(
                hit,
                Hit::Kind(_)
                    | Hit::Options
                    | Hit::HowMany(_)
                    | Hit::Tick(_)
                    | Hit::File(_)
                    | Hit::Prompt(_)
                    | Hit::Example(_)
                    | Hit::Dest
                    | Hit::DestItem(_)
                    | Hit::AddFiles
                    | Hit::AddItem(_)
                    | Hit::Section
                    | Hit::Field
                    | Hit::NewGroupField
                    | Hit::TitleField
                    | Hit::Title(_)
                    | Hit::FilesGo(_)
                    | Hit::PartsSource
                    | Hit::PartsTake(_)
                    | Hit::HistoryButton
                    | Hit::HistoryRow(_)
                    | Hit::HistorySave
                    | Hit::HistoryClear
            )
        {
            return;
        }
        // A click anywhere but the Add menu closes it; anywhere but the Options popover, that.
        if !matches!(hit, Hit::AddItem(_) | Hit::AddFiles)
            && let Some(s) = self.task.as_mut()
        {
            s.add_open = false;
        }
        if !matches!(
            hit,
            Hit::Options | Hit::HowMany(_) | Hit::Tick(_) | Hit::Popover
        ) && let Some(s) = self.task.as_mut()
            && s.options_open
        {
            s.options_open = false;
            s.tick += 1;
        }
        match hit {
            Hit::AddFiles => self.task_add_menu(),
            Hit::AddItem(k) => {
                let item = self.task.as_mut().and_then(|s| {
                    s.add_open = false;
                    s.tick += 1;
                    s.add_items.get(k).cloned()
                });
                match item {
                    Some(task_ui::AddItem::Tab { path, .. }) => self.task_add_paths(vec![path]),
                    Some(task_ui::AddItem::Files) => self.task_pick_files(),
                    None => {}
                }
                self.redraw();
            }
            Hit::Kind(k) => {
                let prompts = self.task_prompts(k);
                if let Some(s) = self.task.as_mut() {
                    if k == s.task {
                        return;
                    }
                    if s.has_plan() && s.switch_warned != Some(k) {
                        s.switch_warned = Some(k);
                        self.task_say("A plan is kept. Switch again to drop it.");
                        return;
                    }
                    s.switch_warned = None;
                    s.set_task(k);
                    s.prompts = prompts;
                    s.prompt_sel = None;
                    s.prompt_scroll = 0.0;
                    s.focus = Focus::Instruction;
                }
                self.task_refresh_prompts();
                self.cancel_workflow_read(ReadLane::Parts);
                self.parts_drop_review();
                // Edit each's request asked ahead is for the task left (D-326).
                self.task_drop_ahead();
                if k == TaskKind::Parts {
                    self.task_parts_origin();
                }
                self.notes_prepare(false);
                self.sent_whole_once();
                self.caret_reset();
                self.redraw();
            }
            Hit::File(i) => {
                if let Some(s) = self.task.as_mut() {
                    if s.planned {
                        s.title_row = Some(i);
                    }
                    s.toggle(i);
                    // A plan made of other files is no longer the plan.
                    if let Some(run) = s.notes_run.as_mut() {
                        run.arranged = None;
                    }
                }
                self.task_check_copy_names(false);
                self.redraw();
            }
            Hit::Options => {
                self.hide_tip();
                if let Some(s) = self.task.as_mut() {
                    s.options_open = !s.options_open;
                    s.tick += 1;
                }
                self.redraw();
            }
            Hit::HowMany(h) => self.notes_option(None, Some(h)),
            Hit::Tick(t) => self.notes_option(Some(t), None),
            Hit::TryAgain => self.notes_again(false),
            Hit::GoOn => self.notes_again(true),
            Hit::Example(k) => {
                // Fills the box as a saved prompt does and runs nothing; nothing is saved.
                if let Some(s) = self.task.as_mut() {
                    let text = task_ui::examples::of(s.task).get(k).copied();
                    if let Some(text) = text.filter(|_| s.prompts.is_empty()) {
                        if s.task == TaskKind::Parts && s.instruction.text() != text.trim() {
                            s.blocked = None;
                        }
                        s.instruction.set_text(text.trim());
                        s.prompt_sel = None;
                        s.focus = Focus::Instruction;
                        s.tick += 1;
                    }
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::Prompt(k) => {
                let prompt = self.task.as_ref().and_then(|s| s.prompts.get(k)).cloned();
                if let (Some(s), Some(p)) = (self.task.as_mut(), prompt) {
                    if s.task == TaskKind::Parts && s.instruction.text() != p.instruction.trim() {
                        s.blocked = None;
                    }
                    s.instruction.set_text(p.instruction.trim());
                    s.prompt_sel = Some(k);
                    s.focus = Focus::Instruction;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::FilesGo(go) => {
                // THE FILES (D-209): the window's, and remembered once changed.
                if let Some(s) = self.task.as_mut() {
                    s.files_go = go;
                    // Copied or moved, a copy is named from its title; linked, none is made.
                    s.tick += 1;
                }
                if self.docs.prefs.ai_files != go {
                    let mut p = self.docs.prefs.clone();
                    p.ai_files = go;
                    self.set_prefs(p);
                }
                self.task_check_copy_names(false);
                self.redraw();
            }
            Hit::Dest => {
                self.hide_tip();
                if let Some(s) = self.task.as_mut() {
                    s.dest_open = !s.dest_open;
                    s.dest_hot = None;
                    s.tick += 1;
                }
                self.redraw();
            }
            Hit::PartsSource => {
                self.task_parts_picker(|picker, field| {
                    if picker.close() {
                        DropOutcome::Closed
                    } else if picker.open_menu(field).is_some() {
                        DropOutcome::Opened
                    } else {
                        DropOutcome::Unused
                    }
                });
            }
            Hit::PartsTake(take) => {
                let mut mouse = false;
                if let Some(s) = self.task.as_mut() {
                    mouse = !s.parts.key_focus;
                    if mouse {
                        s.focus = Focus::Instruction;
                    }
                    s.parts.take = take;
                    s.tick += 1;
                }
                if self.docs.prefs.ai_parts_take != take {
                    let mut p = self.docs.prefs.clone();
                    p.ai_parts_take = take;
                    self.set_prefs(p);
                }
                if mouse {
                    self.caret_reset();
                }
                self.redraw();
            }
            Hit::DestItem(k) => {
                if let Some(s) = self.task.as_mut() {
                    s.dest_open = false;
                }
                self.task_choose_dest(k);
            }
            Hit::Section => {
                if let Some(s) = self.task.as_mut() {
                    s.focus = Focus::Section;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::Field => {
                if let Some(s) = self.task.as_mut() {
                    s.focus = Focus::Instruction;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::NewGroupField => {
                if let Some(s) = self.task.as_mut() {
                    s.focus = Focus::NewGroup;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::Title(i) => {
                if let Some(s) = self.task.as_mut()
                    && s.start_title_edit(i)
                {
                    self.cancel_workflow_read(ReadLane::CopyNames);
                    self.caret_reset();
                }
                self.redraw();
            }
            Hit::TitleField => {
                if let Some(s) = self.task.as_mut()
                    && s.title_edit.is_some()
                {
                    s.focus = Focus::Title;
                    s.tick += 1;
                }
                self.caret_reset();
                self.redraw();
            }
            Hit::ShowSent => self.task_show_sent(),
            Hit::Primary => self.task_primary(),
            Hit::Cancel => {
                if !self.task_stop_request() {
                    self.task_close_asked();
                }
            }
            Hit::AskAdd => self.task_ask_add(),
            Hit::AskLeave => self.task_ask_leave(),
            Hit::OpenSettings => self.ai_open_settings(),
            Hit::HistoryButton => {
                if self.task.as_ref().is_some_and(|s| s.history_open) {
                    self.task_history_close();
                } else {
                    self.task_history_open();
                }
            }
            Hit::HistoryRow(k) => self.task_history_pick(k),
            Hit::HistorySave => self.task_history_save(),
            Hit::HistoryClear => self.task_history_clear(),
            Hit::Card | Hit::Body | Hit::Track | Hit::Thumb | Hit::Popover | Hit::HistoryList => {}
        }
    }

    /// `dy` in logical px, positive towards the end.
    pub(super) fn task_wheel(&mut self, dy: f32) {
        if self.sent_card_open() {
            return self.sent_card_wheel(dy);
        }
        // The open prompt history scrolls its lines when the window is too short for all of
        // them; nothing under it scrolls.
        if self.task.as_ref().is_some_and(|s| s.history_open) {
            self.task_history_wheel(dy);
            return;
        }
        if self.task_field_wheel(dy) {
            return;
        }
        let (x, y) = self.ui.mouse;
        if self.task.as_ref().is_some_and(|s| s.parts.picker.is_open()) {
            self.task_parts_picker(|picker, _| {
                if picker.wheel(x, y, dy) {
                    DropOutcome::Redraw
                } else {
                    DropOutcome::None
                }
            });
            return;
        }
        let Some(s) = self.task.as_mut() else { return };
        let g = task_ui::geo_with_rows(
            task_ui::card(s.win.0, s.win.1),
            s.files_row,
            s.parts.stacked,
        );
        if g.prompts.contains(x, y) {
            s.prompt_scroll = (s.prompt_scroll + dy).max(0.0);
            s.drop_list_hover();
        } else {
            s.list.scroll_by(dy);
        }
        s.tick += 1;
        self.redraw();
    }

    /// What an input method composes goes to the field the keyboard is in.
    pub(super) fn task_preedit(&mut self, pre: Option<mdshared_ui::textfield::Preedit>) -> bool {
        if self.sent_card_open() || self.task_edit_menu_open() {
            return false;
        }
        self.task_field_preedit(pre)
    }

    pub(super) fn task_right_press(&mut self) {
        if self.sent_card_open() {
            return;
        }
        let (x, y) = self.ui.mouse;
        self.task_tip_press(self.task.as_ref().and_then(|s| s.hit_at(x, y)));
        if self.task_field_press(true) {
            return;
        }
        if let Some(s) = self.task.as_mut() {
            s.dest_open = false;
            s.parts.picker.close();
            s.close_history();
            s.tick += 1;
        }
        self.redraw();
    }

    // ---- the three tasks ------------------------------------------------------------------------

    pub(super) fn task_run(&mut self) {
        let on = self.ai_conn() != Connection::Off;
        let Some(s) = self.task.as_mut() else { return };
        if s.busy() {
            return;
        }
        // A question waiting on its answer is not run past (D-250), nor files waiting to be
        // probed or being probed (D-252).
        if s.has_offer() || self.task_answer.is_some() || self.task_probing {
            return;
        }
        s.ai_on = on;
        s.cancel_fields();
        s.blocked = None;
        // A new run opens its first note again, however many runs this window made before.
        s.split_opened = false;
        let task = s.task;
        let count = s.count();
        let empty = s.instruction.text().trim().is_empty();
        let instruction = s.instruction.text().to_string();
        let id = s.id;
        let label = s.primary_label();
        s.close_history();
        if task == TaskKind::Parts {
            if on {
                if s.parts_ready_for_setup() && self.parts_reopen_review() {
                    return;
                }
                self.task_parts_start();
            } else {
                self.ai_open_settings();
            }
            return;
        }
        // A kept review is shown again: while the window is open, AI › Show the last result
        // cannot be reached (audit 4, B10). The run goes on once it is answered.
        if let Some(kept) = self.ai.kept.as_ref() {
            if kept.file.as_ref().is_none_or(|fr| fr.window != id) {
                self.docs.set_toast(&format!(
                    "A review was kept from before: Apply, Copy result or Discard it, then \
                     press “{label}” again."
                ));
            }
            self.ai_show_kept();
            return;
        }
        if count == 0 {
            return;
        }
        // The editor's own rewrite refuses an empty box; so does this (audit 4, B14).
        if task == TaskKind::Rewrite && on && empty {
            if let Some(s) = self.task.as_mut() {
                s.blocked = Some(task_ui::REWRITE_NEEDS_INSTRUCTION.to_string());
                s.tick += 1;
            }
            self.redraw();
            return;
        }
        match task {
            TaskKind::Notes => self.notes_start(),
            TaskKind::File if on => self.task_file_start(),
            TaskKind::File => self.task_file_plan_now(),
            TaskKind::Split => self.task_split_start(),
            TaskKind::Rewrite if !on => self.ai_open_settings(),
            TaskKind::Rewrite => {
                // The run covers the files in the window now; one added later waits for the
                // next press (review of #54, 1).
                if let Some(s) = self.task.as_mut() {
                    s.run_len = Some(s.files.len());
                    // Each press may spend one request ahead for nothing (review of #54, 16).
                    s.ahead_spent = false;
                    s.settings_held = false;
                }
                self.task_rewrite_next();
            }
            TaskKind::Parts => {}
        }
        self.task_history_after_run(task, &instruction);
    }

    /// A run that sent a request keeps its instruction in the prompt history (D-312); one that
    /// was refused, or sent nothing, does not.
    fn task_history_after_run(&mut self, task: TaskKind, instruction: &str) {
        if self.task.as_ref().is_some_and(TaskScreen::busy) {
            self.task_history_record(task, instruction);
        }
    }

    /// The toolkit owns the dropdown's pointer, held press, menu scrolling and key routes.
    fn task_parts_picker(
        &mut self,
        event: impl FnOnce(&mut Dropdown<Option<usize>>, Rect) -> DropOutcome,
    ) -> bool {
        let Some(s) = self
            .task
            .as_mut()
            .filter(|s| s.task == TaskKind::Parts && !s.busy())
        else {
            return false;
        };
        let Some((_, field)) = s.hits.iter().find(|(h, _)| *h == Hit::PartsSource) else {
            return false;
        };
        let outcome = event(&mut s.parts.picker, *field);
        match outcome {
            DropOutcome::Unused => return false,
            DropOutcome::None => return true,
            DropOutcome::Changed(_) => {
                s.recount_limit();
                s.blocked = None;
                s.list.scroll = 0.0;
                s.parts.peers = None;
            }
            DropOutcome::Opened => {
                self.ui.hide_tip();
            }
            DropOutcome::Redraw | DropOutcome::Closed => {}
        }
        // A mouse press clears key_focus. An open picker takes keys itself; once closed only
        // a picker reached by Tab should keep them.
        let mouse = !s.parts.key_focus
            && matches!(
                outcome,
                DropOutcome::Opened | DropOutcome::Changed(_) | DropOutcome::Closed
            );
        if mouse {
            s.focus = Focus::Instruction;
        }
        s.tick += 1;
        if mouse {
            self.caret_reset();
        }
        self.redraw();
        true
    }

    fn parts_connection(&self) -> (serde_json::Value, String, String) {
        let prefs = &self.docs.prefs;
        let conn = prefs.ai_connection;
        (
            crate::ai::conn_json(conn, prefs),
            prefs.ai_model(conn).into(),
            prefs.ai_effort(conn).into(),
        )
    }

    fn parts_submission_current(&self, expected: &PartsSubmission) -> bool {
        self.task.as_ref().is_some_and(|s| {
            s.id == expected.window
                && s.task == TaskKind::Parts
                && expected.selection.still_selected(s)
        }) && self.parts_connection() == expected.connection
    }

    fn task_parts_start(&mut self) {
        let Some(s) = self.task.as_ref() else { return };
        let input = match PartsRead::capture(s) {
            Ok(input) => input,
            Err(why) => return self.task_parts_error(why),
        };
        let submitted = PartsSubmission {
            window: s.id,
            selection: input.clone(),
            connection: self.parts_connection(),
        };
        let expected = submitted.clone();
        self.read_for_workflow(
            ReadLane::Parts,
            move |stop| {
                let input = input.read_cancellable(stop)?;
                let request = input.request(&input.instruction)?;
                Ok(Pending {
                    input,
                    request,
                    retried: false,
                    sent: Sent::default(),
                    submission: Some(submitted),
                })
            },
            move |app, prep| {
                if !app.parts_submission_current(&expected)
                    || app.task.as_ref().is_some_and(|s| s.asking.is_some())
                {
                    return;
                }
                match prep {
                    Ok(pending) => {
                        let text = pending.request.prompt.clone();
                        let instruction = pending.input.instruction.clone();
                        app.task_parts_send(Box::new(pending), text);
                        app.task_history_after_run(TaskKind::Parts, &instruction);
                    }
                    Err(why) => app.task_parts_error(why),
                }
            },
        );
    }

    fn task_parts_send(&mut self, mut pending: Box<Pending>, prompt: String) {
        if pending
            .submission
            .as_ref()
            .is_some_and(|expected| !self.parts_submission_current(expected))
        {
            return;
        }
        let prefs = &self.docs.prefs;
        let conn = prefs.ai_connection;
        let req = json!({
            "op": "run",
            "conn": crate::ai::conn_json(conn, prefs),
            "model": prefs.ai_model(conn),
            "effort": prefs.ai_effort(conn),
            "system": parts::SYSTEM_NEW,
            "prompt": prompt,
        });
        let into = match pending.input.notes.len() {
            0 => "new notes".to_string(),
            n => note_count(n),
        };
        let what = format!(
            "Asking {} · {} into {into}…",
            self.ai_via(),
            pending.input.source.name,
        );
        match self.ai.ask(&self.docs.waker(), Ask::Task, req) {
            Ok(id) => {
                self.task_sent.bytes += prompt.len() as u64;
                self.task_sent.requests += 1;
                pending.sent.connection = conn.key().into();
                pending.sent.model = prefs.ai_model(conn).into();
                pending.sent.bytes += prompt.len() as u64;
                pending.sent.requests += 1;
                if let Some(s) = self.task.as_mut() {
                    s.parts.pending = Some(pending);
                    s.asking = Some(Asking {
                        task: TaskKind::Parts,
                        request: id,
                        what,
                        chars: 0,
                        index: 0,
                        prompt,
                        batch: Vec::new(),
                    });
                    if let Some(card) = s.sent.as_mut().filter(|c| c.in_flight)
                        && let Some(asking) = &s.asking
                        && let Some(tab) = card.tabs.first_mut()
                    {
                        tab.prompt.clone_from(&asking.prompt);
                        card.show(0);
                    }
                    s.blocked = None;
                    s.tick += 1;
                }
                self.redraw();
            }
            Err(why) => self.task_parts_error(why),
        }
    }

    fn task_parts_answer(&mut self, text: &str) {
        let Some((window, request, pending)) = self
            .task
            .as_mut()
            .and_then(|s| Some((s.id, s.asking.as_ref()?.request, s.parts.pending.take()?)))
        else {
            return;
        };
        if pending
            .submission
            .as_ref()
            .is_some_and(|expected| !self.parts_submission_current(expected))
        {
            if let Some(s) = self.task.as_mut() {
                s.asking = None;
            }
            self.redraw();
            return;
        }
        let text = text.to_owned();
        self.read_for_workflow(
            ReadLane::PartsReply,
            move |stop| {
                let answer = pending.input.parse_cancellable(&text, stop);
                (pending, answer)
            },
            move |app, (pending, answer)| {
                let Some(s) = app.task.as_mut().filter(|s| {
                    s.id == window
                        && s.task == TaskKind::Parts
                        && s.asking.as_ref().is_some_and(|a| a.request == request)
                }) else {
                    return;
                };
                s.asking = None;
                s.tick += 1;
                if pending
                    .submission
                    .as_ref()
                    .is_none_or(|expected| app.parts_submission_current(expected))
                {
                    app.task_parts_parsed(pending, answer);
                }
                app.redraw();
            },
        );
    }

    fn task_parts_parsed(
        &mut self,
        pending: Box<Pending>,
        answer: Result<parts::Plan, parts::Fault>,
    ) {
        match answer {
            Ok(plan) => self.parts_plan_ready(plan, pending.input, Some(pending.sent)),
            Err(fault) => {
                if !pending.retried
                    && let Ok(prompt) = parts::retry_prompt(&pending.request.prompt, fault)
                {
                    let mut pending = pending;
                    pending.retried = true;
                    self.task_parts_send(pending, prompt);
                } else {
                    self.task_parts_error(format!(
                        "The answer could not be read: {}.",
                        fault.text()
                    ));
                }
            }
        }
    }

    fn task_parts_error(&mut self, why: String) {
        if let Some(s) = self.task.as_mut() {
            s.blocked = Some(why);
            s.tick += 1;
        }
        self.redraw();
    }

    pub(super) fn parts_plan_ready(
        &mut self,
        plan: parts::Plan,
        input: PartsInput,
        sent: Option<Sent>,
    ) {
        let Some(s) = self.task.as_mut() else { return };
        s.parts.ready = Some(Box::new(Ready::new(&plan, &input)));
        s.notice = None;
        s.tick += 1;
        // The row the window was opened from names where the new notes are listed, while the
        // source is still the note it was opened on.
        let group = s
            .parts
            .group
            .as_ref()
            .filter(|(source, _)| mdshared_app::paths::same_path(source, &input.source.path))
            .map(|(_, group)| group.clone());
        self.parts_open_review(plan, input);
        if let Some(card) = self.parts_review.as_mut() {
            card.sent = sent;
            card.group = group;
        }
    }

    /// "File them" with the AI off: every file under the section, composed now.
    fn task_file_plan_now(&mut self) {
        let Some(s) = self.task.as_mut() else { return };
        s.reset_filing_plan();
        let section = task_ui::typed_section(s.section.text());
        for &i in &s.taking_part() {
            let f = &mut s.files[i];
            f.title = Some(task_ui::default_title(f));
            // The file's own heading or name: its copy keeps its own name (phase 5).
            f.title_names = false;
            f.sections = section.clone();
        }
        s.planned = true;
        s.plan_instruction = s.instruction.text().trim().to_string();
        s.tick += 1;
        self.task_check_copy_names(false);
        self.redraw();
    }

    /// "Make the plan for N files": "File them"'s batches, one request at a time, in order.
    fn task_file_start(&mut self) {
        let Some(s) = self.task.as_mut() else { return };
        let ids = s.taking_part();
        if ids.is_empty() {
            return;
        }
        s.batch_queue = ids
            .chunks(s.limits.batch.max(1))
            .map(<[usize]>::to_vec)
            .collect();
        s.answers.clear();
        s.reset_filing_plan();
        // The batches are asked this; the box cannot change while they are out.
        s.plan_instruction = s.instruction.text().trim().to_string();
        s.tick += 1;
        self.task_send_batch();
    }

    fn task_send_batch(&mut self) {
        let Some(s) = self.task.as_ref() else { return };
        let Some(batch) = s.batch_queue.first().cloned() else {
            if let Some(s) = self.task.as_mut() {
                s.asking = None;
            }
            self.task_merge_answers();
            return;
        };
        let instruction = s.instruction.text().trim().to_string();
        let prompt = task_ui::filing_prompt(&instruction, &batch, &s.files);
        let p = &self.docs.prefs;
        let c = p.ai_connection;
        let req = json!({
            "op": "run",
            "conn": crate::ai::conn_json(c, p),
            "model": p.ai_model(c),
            "effort": p.ai_effort(c),
            "system": task_ui::FILING_SYSTEM,
            "prompt": prompt,
        });
        let wake = self.docs.waker();
        let what = format!(
            "Asking {} \u{00B7} {} file{}\u{2026}",
            self.ai_via(),
            batch.len(),
            if batch.len() == 1 { "" } else { "s" }
        );
        match self.ai.ask(&wake, Ask::Task, req) {
            Ok(id) => {
                self.task_sent.bytes += prompt.len() as u64;
                self.task_sent.requests += 1;
                if let Some(s) = self.task.as_mut() {
                    s.asking = Some(Asking {
                        task: s.task,
                        request: id,
                        what,
                        chars: 0,
                        index: 0,
                        prompt,
                        batch,
                    });
                    s.blocked = None;
                    s.tick += 1;
                }
            }
            Err(why) => {
                if let Some(s) = self.task.as_mut() {
                    s.blocked = Some(why);
                    s.tick += 1;
                }
            }
        }
        self.redraw();
    }

    /// The answers are in: each file takes its title and section, and the window shows the plan.
    fn task_merge_answers(&mut self) {
        let Some(s) = self.task.as_mut() else { return };
        s.reset_filing_plan();
        let answers = std::mem::take(&mut s.answers);
        for (ids, filing) in answers {
            for placed in filing.placed {
                let Some(&at) = ids.get(placed.id) else {
                    continue;
                };
                let Some(f) = s.files.get_mut(at) else {
                    continue;
                };
                // The model's own words: on Copy and Move its copy is named from them (phase 5).
                f.title_names = placed.title.is_some();
                f.title = placed.title;
                f.sections = placed.sections;
                f.with = placed.with.and_then(|w| ids.get(w).copied());
            }
        }
        // A picture or another file placed with a text one takes that file's section.
        for i in 0..s.files.len() {
            let Some(with) = s.files[i].with else {
                continue;
            };
            let sections = s
                .files
                .get(with)
                .map(|t| t.sections.clone())
                .unwrap_or_default();
            if s.files[i].sections.is_empty() {
                s.files[i].sections = sections;
            }
        }
        s.leave_out_unplaced();
        s.planned = true;
        s.asking = None;
        s.tick += 1;
        self.task_check_copy_names(false);
        self.redraw();
    }

    /// The model's answer to one "File them" request.
    fn task_file_answer(&mut self, text: &str) {
        let Some(s) = self.task.as_mut() else { return };
        let Some(asking) = s.asking.take() else {
            return;
        };
        match task_ui::read_filing(text, &asking.batch, &s.files) {
            Ok(filing) => {
                s.answers.push((asking.batch.clone(), filing));
                if !s.batch_queue.is_empty() {
                    s.batch_queue.remove(0);
                }
                s.tick += 1;
                if s.batch_queue.is_empty() {
                    self.task_merge_answers();
                } else {
                    self.task_send_batch();
                }
            }
            Err(why) => {
                s.blocked = Some(format!("The answer could not be read: {why}."));
                s.tick += 1;
                self.redraw();
            }
        }
    }

    /// "Add N to the library": links into the chosen group, each written and read back.
    pub(super) fn task_file_write(&mut self) {
        if self.task.as_ref().is_some_and(|s| s.title_edit.is_none()) {
            self.task_check_copy_names(true);
        }
    }

    fn task_file_write_checked(&mut self) {
        if self.task_job.is_some()
            || !self.task_queue.is_empty()
            || self.task_held.is_some()
            || self.task_answer.is_some()
        {
            self.task_say("Finish adding the selected files before writing this plan.");
            return;
        }
        if self.disk_busy() {
            return;
        }
        let Some(s) = self.task.as_ref().filter(|s| s.title_edit.is_none()) else {
            return;
        };
        let DestChoice::Group(group_i) = s.dest else {
            self.task_say(task_ui::CHOOSE_GROUP);
            return;
        };
        let Some(group) = s.groups.get(group_i).cloned() else {
            return;
        };
        let base = group
            .file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let rows: Vec<usize> = s.to_write().into_iter().filter(|_| s.planned).collect();
        // Each copy's name from its title, where the plan gives one (phase 5).
        let names: Vec<Option<String>> = rows
            .iter()
            .map(|&i| match s.copy_name(i) {
                task_ui::CopyName::Named(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        let targets: Vec<(PathBuf, String, Vec<String>)> = rows
            .iter()
            .copied()
            .filter_map(|i| {
                let f = &s.files[i];
                if !s.planned {
                    return None;
                }
                let title = f.title.clone().unwrap_or_else(|| task_ui::default_title(f));
                let sections = if f.with.is_some() {
                    f.with
                        .and_then(|w| s.files.get(w))
                        .map(|t| t.sections.clone())
                        .unwrap_or_default()
                } else {
                    f.sections.clone()
                };
                Some((f.path.clone(), title, sections))
            })
            .collect();
        if targets.is_empty() {
            self.task_say("Nothing is placed to add to the library.");
            return;
        }
        let library = self.docs.library.dir.clone();
        if library.as_os_str().is_empty() || !library.is_absolute() {
            self.docs
                .set_toast(crate::commands::strings::LIBRARY_NO_FOLDER);
            return;
        }
        // The instruction the plan was made with, not what the box says now (review of #47, 6).
        let instruction = s.plan_instruction.clone();
        let commit = FileTaskCommit {
            group,
            base,
            rows,
            names,
            targets,
            library,
            instruction,
            mode: s.files_go,
            file_names: s.files.iter().map(|file| file.name.clone()).collect(),
            unsaved: self.undo_unsaved_paths(),
        };
        let revision = self.library_read_revision;
        let owner = s.id;
        let group_file = commit.group.file.clone();
        let tabs: HashSet<_> = self.docs.tabs.iter().map(|tab| tab.id).collect();
        let deliver = move |app: &mut Self, present: bool, result| {
            app.file_task_written(owner, &group_file, revision, present, &tabs, result);
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            let result = commit.run(&mut *self.recycle);
            deliver(self, true, result);
        } else if self.start_split_work(move || {
            let result = commit.run(&mut crate::recycle::SystemBin);
            super::plan_write::SplitWork::ListingEdited(Box::new(move |app, present| {
                deliver(app, present, result);
            }))
        }) {
            if let Some(task) = self.task.as_mut() {
                task.filing = true;
            }
            self.task_say("Adding the files…");
        }
    }

    fn file_task_written(
        &mut self,
        owner: u64,
        group_file: &Path,
        revision: u64,
        present: bool,
        tabs: &HashSet<mdedit_highlight::DocId>,
        result: Result<FileTaskWritten, FileTaskRefusal>,
    ) {
        let mut task = self.task.as_mut().filter(|task| task.id == owner);
        let present = present && task.is_some();
        let dropped = task
            .as_mut()
            .is_some_and(|task| std::mem::take(&mut task.refused_drop));
        if let Some(task) = task {
            task.filing = false;
            if dropped || task.notice.as_deref() == Some("Adding the files…") {
                task.notice = None;
            }
            task.tick += 1;
        }
        match result {
            Ok(mut written) => {
                if dropped {
                    written.message.push(' ');
                    written.message.push_str(FILE_DROP_DURING_WRITE);
                }
                if let Some(task) = self.task.as_mut().filter(|task| task.id == owner) {
                    for i in written.rows {
                        if let Some(file) = task.files.get_mut(i) {
                            file.done = true;
                            file.ticked = false;
                        }
                    }
                }
                for (from, to) in &written.moved {
                    let mut loading = false;
                    for tab in self.docs.tabs.iter().filter(|tab| {
                        tabs.contains(&tab.id)
                            && tab
                                .path
                                .as_deref()
                                .is_some_and(|p| mdshared_app::paths::same_path(p, from))
                    }) {
                        loading |= tab.is_loading();
                        self.ui.results.tab_moved(tab.id, from, to);
                    }
                    if loading {
                        written.reload.push(to.clone());
                    }
                    self.docs
                        .follow_resolved_move_in(from, to, |doc| tabs.contains(&doc));
                }
                if !written.moved.is_empty() {
                    self.ui.results.refresh_folder(self.docs.waker());
                }
                self.parts_refresh_tabs(&written.reload);
                self.library_after_disk_change(written.read.filter(|_| present), revision);
                self.workflow_refresh_tabs();
                if present {
                    self.task_close();
                    if let Some((path, sections)) = written.first {
                        self.library_show_link(group_file, &sections, &path);
                    }
                }
                if written.recorded {
                    self.docs.set_toast(&written.message);
                } else {
                    self.docs.fail_toast(&written.message);
                }
            }
            Err(mut refused) => {
                if dropped {
                    refused.message.push(' ');
                    refused.message.push_str(FILE_DROP_DURING_WRITE);
                }
                if !refused.retained.is_empty() {
                    refused.message.push_str(&format!(
                        " Files remain at {}.",
                        refused
                            .retained
                            .iter()
                            .map(|path| path.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    self.library_after_disk_change(None, revision);
                    self.workflow_refresh_tabs();
                }
                if present {
                    if let Some(task) = self.task.as_mut() {
                        for (i, name) in refused.names {
                            if let Some(slot) = task.copy_names.get_mut(i) {
                                *slot = name;
                            }
                        }
                    }
                    self.task_say(&refused.message);
                } else {
                    self.docs.fail_toast(&refused.message);
                }
            }
        }
        self.redraw();
    }

    /// The Notes pane on the first line a run of File them added (pictures plan 4.4): shown,
    /// unfolded to it, the cursor on it. The files are the owner's and were not changed, so
    /// nothing opens in a tab.
    fn library_show_link(&mut self, group: &Path, section: &[String], path: &Path) {
        use crate::library_pane::{Kind, key_of};
        self.ui.panes.files = true;
        self.ui.set_pane_face(crate::ui::PaneFace::Notes);
        self.ui.library.unfold_to(group, section);
        self.library_build();
        let rows = &self.ui.library.rows;
        let group_key = key_of(group, &[]);
        let Some(start) = rows
            .iter()
            .position(|r| r.kind == Kind::Group && r.key == group_key)
        else {
            return;
        };
        let at = rows[start + 1..]
            .iter()
            .take_while(|r| r.kind != Kind::Group)
            .position(|r| {
                matches!(&r.kind, Kind::Note { path: p, .. }
                    if mdshared_app::paths::same_path(p, path))
            });
        if let Some(at) = at {
            self.ui.library.set_cur(start + 1 + at);
        }
    }

    /// "Cut into notes": each file's plan card, in turn. The window waits behind the plan; its
    /// Writing closes the file's place and brings the window back.
    pub(super) fn task_split_start(&mut self) {
        let Some(s) = self.task.as_ref() else { return };
        let Some(index) = s.taking_part().into_iter().next() else {
            return;
        };
        let path = s.files[index].path.clone();
        let Some(root) = self.library_dir() else {
            return;
        };
        let name = s.files[index].name.clone();
        let stem = Path::new(&name)
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.clone());
        let groups: Vec<crate::plan_ui::Dest> = s
            .groups
            .iter()
            .map(|g| crate::plan_ui::Dest {
                name: g.name.clone(),
                file: g.file.clone(),
                home: g.home.clone(),
                is_new: false,
            })
            .collect();
        let dest = match s.dest {
            DestChoice::Group(i) => groups.get(i).cloned(),
            _ => groups
                .iter()
                .find(|g| g.name.eq_ignore_ascii_case(&stem))
                .cloned(),
        };
        let dest = dest.unwrap_or_else(|| crate::plan_ui::Dest::new(&root, &stem, true));
        let task = TaskSplit {
            window: s.id,
            index,
            path,
            name,
            root,
            groups,
            choice: s.dest.clone(),
            dest,
            library_revision: self.library_read_revision,
            instruction: s.instruction.text().to_owned(),
            connection: crate::ai::conn_json(self.ai_conn(), &self.docs.prefs),
            result: Err(String::new()),
        };
        let load = self.docs.load_options();
        if self.split_runs_inline() {
            self.task_split_prepared(task.prepare(load));
        } else {
            self.start_split_preview(move || {
                super::plan::SplitPreview::Task(Box::new(task.prepare(load)))
            });
        }
    }

    pub(super) fn task_split_prepared(&mut self, mut task: TaskSplit) {
        let Some(s) = self.task.as_ref().filter(|s| {
            s.id == task.window
                && s.task == TaskKind::Split
                && s.dest == task.choice
                && s.taking_part().into_iter().next() == Some(task.index)
                && s.files.get(task.index).is_some_and(|f| f.path == task.path)
        }) else {
            return;
        };
        if task.library_revision != self.library_read_revision
            || self.library_dir().as_ref() != Some(&task.root)
        {
            self.task_say("The library changed while preparing Split. Try Cut into notes again.");
            return;
        }
        let mut source = match std::mem::replace(&mut task.result, Err(String::new())) {
            Ok(source) => source,
            Err(why) => {
                self.task_say(&why);
                return;
            }
        };
        let names = std::rc::Rc::new(std::cell::RefCell::new(std::mem::take(&mut source.found)));
        let reader = if self.split_runs_inline() {
            crate::plan_ui::split_reader()
        } else {
            super::plan::split_cached_reader(&names)
        };
        let mut screen = task.screen(&source, reader);
        screen.ai_offer = self.ai_conn() != Connection::Off;
        screen.recycle = Some(crate::plan_ui::RecycleBox {
            wanted: false,
            refused: Some(crate::plan_ui::RECYCLE_ONE_DOCUMENT.to_string()),
        });
        let send = s.instruction.text() == task.instruction
            && crate::ai::conn_json(self.ai_conn(), &self.docs.prefs) == task.connection;
        let instruction = task.instruction.trim().to_owned();
        // The window is parked behind the plan: a folder being read and a question waiting are
        // stopped with it, so neither hangs on a window that is not in front (D-250).
        self.task_add_forget();
        self.task_parked = self.task.take();
        self.task_plan = Some(task.index);
        self.plan_open_cached(screen, Some(names));
        if send && !instruction.is_empty() && self.ai_conn() != Connection::Off {
            let before = self.ai.split.as_ref().map(|r| r.id);
            self.split_start(Spec {
                title: "Split".into(),
                instruction: instruction.clone(),
            });
            // The window is parked, so `task_run` cannot see that the request went out: the
            // instruction is kept here once it has (D-312).
            if self.ai.split.as_ref().is_some_and(|r| Some(r.id) != before) {
                self.task_history_record(TaskKind::Split, &instruction);
            }
        }
        self.redraw();
    }

    /// A plan opened from the task window closed: the window comes back and the file's place
    /// says whether the plan was written.
    pub(super) fn task_plan_done(&mut self, written: bool) {
        self.task_plan_complete(written, true);
    }

    pub(super) fn task_plan_complete(&mut self, written: bool, continue_run: bool) {
        let Some(index) = self.task_plan.take() else {
            return;
        };
        // A split still out was asked for this file's plan, which is written or closed now: it
        // stops here, so its answer never reaches the next file's (audit 4, B11).
        if self.ai.split.is_some() {
            self.ai.cancel_split();
            self.docs.ai_status = None;
        }
        let Some(mut t) = self.task_parked.take() else {
            return;
        };
        // A plan written is the file's done; one closed unwritten (Cancel, Esc) is the way
        // back to the window with the file as it was, still ticked (the hand-driven run,
        // finding 4).
        if let Some(f) = t.files.get_mut(index)
            && written
        {
            f.done = true;
            f.ticked = false;
        }
        t.tick += 1;
        if !continue_run {
            self.task_parked = Some(t);
            return;
        }
        let more = written && t.task == TaskKind::Split && !t.taking_part().is_empty();
        self.task = Some(t);
        // Settings may have changed while the window was parked behind the plan.
        self.task_history_sync();
        if more {
            // Cut into notes is one plan per file: the next opens when this one is written.
            self.task_split_start();
        }
        self.redraw();
    }

    /// "Edit each": the next file's request. The run takes the files the window held when its
    /// button was pressed; when those are done and files added since wait, the window stays and
    /// says so, and the next press sends them (review of #54, 1).
    fn task_rewrite_next(&mut self) {
        let Some(s) = self.task.as_ref() else { return };
        let part: Vec<usize> = s
            .taking_part()
            .into_iter()
            .filter(|&i| !s.files[i].done && s.files[i].text.is_some())
            .collect();
        let next = part.iter().copied().find(|&i| s.in_run(i));
        let Some(index) = next else {
            if let Some(&first) = part.first() {
                let notice = added_wait(part.len(), &s.files[first].name, &s.primary_label());
                self.task_drop_ahead();
                if let Some(s) = self.task.as_mut() {
                    s.run_len = None;
                    s.notice = Some(notice);
                    s.tick += 1;
                }
                self.redraw();
                return;
            }
            self.task_rewrite_finish();
            return;
        };
        if self.task_settings_hold() {
            return;
        }
        if self.task_ai_gone() {
            return;
        }
        if self.task_ahead_take(index) {
            return;
        }
        self.task_rewrite_begin(index);
    }

    /// The AI was turned off since the run began (in Settings, over a review): the run sends
    /// nothing more, and the window says the AI is off, its button with it; `true` then
    /// (review of #54, 13). Turned on again, the button goes on from the next file.
    fn task_ai_gone(&mut self) -> bool {
        if self.ai_conn() != Connection::Off {
            return false;
        }
        self.task_drop_ahead();
        if let Some(s) = self.task.as_mut() {
            s.ai_on = false;
            s.tick += 1;
        }
        self.redraw();
        true
    }

    /// Settings is open: Edit each sends nothing now, as it asks nothing ahead, so no request
    /// goes to a connection only passed through on the way to another. The run goes on when
    /// Settings closes; `true` then (review of #54, 2).
    fn task_settings_hold(&mut self) -> bool {
        if self.ui.settings.is_none() {
            return false;
        }
        if let Some(s) = self.task.as_mut() {
            s.settings_held = true;
        }
        true
    }

    fn task_rewrite_begin(&mut self, index: usize) {
        // From the run's next file, or a rate limit on a request promoted to its turn: with
        // Settings open, the file is asked for when it closes (review of #54, 2).
        if self.task_settings_hold() {
            return;
        }
        if self.task_ai_gone() {
            return;
        }
        // The file is read again: the request is made from what is on disk now, not from what
        // was read when it was added, so a file edited since can still be rewritten (audit 4,
        // B12).
        let Some(path) = self
            .task
            .as_ref()
            .and_then(|s| s.files.get(index))
            .map(|f| f.path.clone())
        else {
            return;
        };
        let fresh = self.task_probe(&path);
        let Some(s) = self.task.as_mut() else { return };
        let Some(f) = s.files.get_mut(index) else {
            return;
        };
        take_fresh(f, &fresh);
        if let Some(why) = f.reason_for(TaskKind::Rewrite) {
            s.blocked = Some(format!("{}: {why}. Nothing was sent.", f.name));
            f.ticked = false;
            s.recount_limit();
            s.tick += 1;
            self.redraw();
            return;
        }
        let f = f.clone();
        let sent = self.task_rewrite_send(index, &f);
        if let Some(s) = self.task.as_mut() {
            match sent {
                Ok(asking) => {
                    s.asking = Some(asking);
                    s.blocked = None;
                }
                Err(why) => s.blocked = Some(why),
            }
            s.tick += 1;
        }
        self.task_ask_ahead();
        self.redraw();
    }

    /// Sends the rewrite of the file at `index`, its text as `f` holds it, with the window's
    /// instruction: the request as the window shows it, or why it could not be sent.
    fn task_rewrite_send(&mut self, index: usize, f: &FileEntry) -> Result<Asking, String> {
        let text = f.text.as_deref().unwrap_or_default();
        let instruction = self
            .task
            .as_ref()
            .map(|s| s.instruction.text().trim().to_string())
            .unwrap_or_default();
        let prompt = core_ai::prompt(&instruction, text);
        let p = &self.docs.prefs;
        let c = p.ai_connection;
        let req = json!({
            "op": "run",
            "conn": crate::ai::conn_json(c, p),
            "model": p.ai_model(c),
            "effort": p.ai_effort(c),
            "system": core_ai::SYSTEM,
            "prompt": prompt,
        });
        let wake = self.docs.waker();
        let what = format!("Asking {} \u{00B7} {}\u{2026}", self.ai_via(), f.name);
        let id = self.ai.ask(&wake, Ask::Task, req)?;
        self.task_sent.bytes += prompt.len() as u64;
        self.task_sent.requests += 1;
        // The record names the connection the requests went to, as they went (review of #54,
        // 15).
        let p = &self.docs.prefs;
        self.task_sent.connection = c.key().to_string();
        self.task_sent.model = p.ai_model(c).to_string();
        Ok(Asking {
            task: TaskKind::Rewrite,
            request: id,
            what,
            chars: 0,
            index,
            prompt,
            batch: vec![index],
        })
    }

    /// What a rewrite is asked with besides its file: the connection, the model, the effort
    /// and the instruction. A request asked ahead with something else is not used (D-326).
    fn task_rewrite_with(&self) -> String {
        self.task_rewrite_with_of(self.task.as_ref())
    }

    /// [`Self::task_rewrite_with`] for the window `s`, open or parked.
    fn task_rewrite_with_of(&self, s: Option<&TaskScreen>) -> String {
        let p = &self.docs.prefs;
        let c = p.ai_connection;
        let instruction = s
            .map(|s| s.instruction.text().trim().to_string())
            .unwrap_or_default();
        json!([
            crate::ai::conn_json(c, p),
            p.ai_model(c),
            p.ai_effort(c),
            instruction
        ])
        .to_string()
    }

    /// The file Edit each has in front: the one asked for, or the one whose review is open or
    /// kept by Escape, when it is this window's.
    fn task_front(&self) -> Option<usize> {
        let s = self.task.as_ref()?;
        if let Some(a) = s.asking.as_ref() {
            return (a.task == TaskKind::Rewrite).then_some(a.index);
        }
        let review = match self.ai.panel.as_ref() {
            Some(Panel::Review(rv)) => Some(rv),
            _ => self.ai.kept.as_ref(),
        };
        let fr = review?.file.as_ref()?;
        (fr.window == s.id && s.files.get(fr.index).is_some_and(|f| f.path == fr.path))
            .then_some(fr.index)
    }

    /// Edit each asks for the next file while the one in front is asked for or reviewed
    /// (D-326): one request ahead, never more, and always for the file whose turn is next, so
    /// the requests go out in the window's order. One asked ahead for another file, or with
    /// another instruction or connection, is cancelled, and nothing more is asked ahead until
    /// the button is pressed again (review of #54, 16). Only files the run was started with are
    /// asked for (review of #54, 1). The next file is read now and its row is left as it is
    /// until its turn; a file that cannot be sent is not asked for here, and its turn says why,
    /// as before.
    fn task_ask_ahead(&mut self) {
        // Settings applies each change as it is made: nothing is asked ahead while it is open,
        // so no request goes to a connection passed through on the way to another. Closed, it
        // drops a request ahead that no longer fits, and that file is asked for at its turn
        // (`task_ahead_still`; review of #54, 2).
        if self.ui.settings.is_some() {
            return;
        }
        let on = self.ai_conn() != Connection::Off;
        let front = self.task_front();
        let with = self.task_rewrite_with();
        let Some(s) = self.task.as_ref() else { return };
        let next = front
            .filter(|_| on && s.task == TaskKind::Rewrite && !s.ahead_off && !s.ahead_spent)
            .and_then(|front| {
                s.taking_part().into_iter().find(|&i| {
                    i != front && s.in_run(i) && !s.files[i].done && s.files[i].text.is_some()
                })
            });
        if s.ahead
            .as_ref()
            .is_some_and(|a| Some(a.asking.index) == next && a.with == with)
        {
            return;
        }
        // One asked for another file, or with another instruction or connection, is dropped,
        // and nothing more is asked ahead until the button is pressed again: its file is asked
        // for at its turn (review of #54, 16).
        if self.task_drop_ahead().is_some() {
            self.task_ahead_spent();
            return;
        }
        let Some(next) = next else { return };
        let Some(mut fresh) = self.task.as_ref().and_then(|s| s.files.get(next)).cloned() else {
            return;
        };
        let probed = self.task_probe(&fresh.path);
        take_fresh(&mut fresh, &probed);
        if fresh.text.is_none() || fresh.reason_for(TaskKind::Rewrite).is_some() {
            return;
        }
        // A request that cannot be sent now is not said now: the file's turn asks again.
        if let Ok(asking) = self.task_rewrite_send(next, &fresh)
            && let Some(s) = self.task.as_mut()
        {
            s.ahead = Some(task_ui::Ahead {
                asking,
                fresh,
                with,
                answer: None,
                retry_at: None,
            });
        }
    }

    /// The file at `index` has its turn, and was asked for ahead (D-326): that request becomes
    /// the window's. The file's row takes what was read for it, so its review is checked
    /// against the bytes that were sent. An answer that came opens now, an error that came is
    /// said now, and one still out is waited for as any request. Asked with another instruction
    /// or connection, the request is cancelled; rate-limited, it is not shown and this window
    /// asks one file at a time from then on. `false` when the file is to be asked for.
    fn task_ahead_take(&mut self, index: usize) -> bool {
        let with = self.task_rewrite_with();
        let Some(s) = self.task.as_mut() else {
            return false;
        };
        let Some(ahead) = s.ahead.take_if(|a| a.asking.index == index) else {
            return false;
        };
        let rate = matches!(&ahead.answer, Some(Err((kind, _))) if kind == "rate");
        if rate {
            s.ahead_off = true;
        }
        // A rate limit whose wait has not passed is said at its turn, as an error ahead is: the
        // file is not asked again into the same limit (review of #54, 9).
        let waits = rate && ahead.retry_at.is_some_and(|t| t > Instant::now());
        if (rate && !waits) || ahead.with != with || s.task != TaskKind::Rewrite {
            if !rate {
                // Spent for nothing: nothing more ahead until the next press (review of #54, 16).
                s.ahead_spent = true;
            }
            if ahead.answer.is_none() {
                self.ai.cancel_task(ahead.asking.request);
            }
            return false;
        }
        let Some(f) = s.files.get_mut(index) else {
            return false;
        };
        take_fresh(f, &ahead.fresh);
        s.promoted = ahead.answer.is_none().then_some(ahead.asking.request);
        s.asking = Some(ahead.asking);
        s.blocked = None;
        s.tick += 1;
        match ahead.answer {
            None => {
                self.task_ask_ahead();
                self.redraw();
            }
            Some(Ok(text)) => self.task_rewrite_answer(&text),
            Some(Err((kind, message))) => self.task_failed(&kind, &message),
        }
        true
    }

    /// Request `id`, the window's own, came back rate-limited. When it was asked ahead and
    /// became the window's at its turn, the file is asked for again now and the window asks one
    /// file at a time from then on, as for a rate limit that came before its turn; `true` then
    /// (review of #54, 8). Any other is said as an error is.
    ///
    /// With a wait from the provider (`retry_after`, in seconds) the file is not asked again into
    /// the same limit: `false`, and the limit is said (review of #54, 9).
    pub(super) fn task_rate_again(&mut self, id: u64, retry_after: Option<u64>) -> bool {
        let Some(s) = self.task.as_mut() else {
            return false;
        };
        if s.promoted != Some(id) {
            return false;
        }
        let Some(index) = s
            .asking
            .as_ref()
            .filter(|q| q.request == id && q.task == TaskKind::Rewrite)
            .map(|q| q.index)
        else {
            return false;
        };
        s.promoted = None;
        s.ahead_off = true;
        s.tick += 1;
        self.task_drop_ahead();
        if retry_after.is_some_and(|n| n > 0) {
            return false;
        }
        if let Some(s) = self.task.as_mut() {
            s.asking = None;
        }
        self.task_rewrite_begin(index);
        true
    }

    /// The request asked ahead, if there is one, is cancelled through the engine and forgotten:
    /// its answer, if it still comes, is never read, shown or written (D-326). The name of its
    /// file, for what the window says.
    fn task_drop_ahead(&mut self) -> Option<String> {
        let ahead = self
            .task
            .as_mut()
            .and_then(|s| s.ahead.take())
            .or_else(|| self.task_parked.as_mut().and_then(|s| s.ahead.take()))?;
        if ahead.answer.is_none() {
            self.ai.cancel_task(ahead.asking.request);
        }
        Some(ahead.fresh.name)
    }

    /// The request asked ahead is cancelled when the AI is off now, or the
    /// connection, the model or the effort changed (D-326). The file's turn asks anew.
    pub(super) fn task_ahead_still(&mut self) {
        let off = self.ai_conn() == Connection::Off;
        let with = self.task_rewrite_with_of(self.task.as_ref().or(self.task_parked.as_ref()));
        if self
            .task
            .as_ref()
            .or(self.task_parked.as_ref())
            .and_then(|s| s.ahead.as_ref())
            .is_some_and(|a| off || a.with != with)
        {
            self.task_drop_ahead();
            self.task_ahead_spent();
        }
    }

    /// A request asked ahead can already have moved to the front of the run while still out.
    pub(super) fn task_cancel_promoted(&mut self, off: bool) {
        for s in [self.task.as_mut(), self.task_parked.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Some(id) = s.promoted.take()
                && s.asking.as_ref().is_some_and(|a| a.request == id)
            {
                self.ai.cancel_task(id);
                s.asking = None;
                s.ahead_spent = true;
                s.settings_held = !off;
                s.tick += 1;
            }
        }
    }

    /// A request asked ahead was dropped for nothing: nothing more is asked ahead, in the window
    /// open or parked, until its button is pressed again (review of #54, 16).
    fn task_ahead_spent(&mut self) {
        for s in [self.task.as_mut(), self.task_parked.as_mut()]
            .into_iter()
            .flatten()
        {
            s.ahead_spent = true;
        }
    }

    /// The request asked ahead that is waited for as `id`, in the window open or parked.
    pub(super) fn task_ahead_of(&mut self, id: u64) -> Option<&mut task_ui::Ahead> {
        [self.task.as_mut(), self.task_parked.as_mut()]
            .into_iter()
            .flatten()
            .filter_map(|s| s.ahead.as_mut())
            .find(|a| a.asking.request == id && a.answer.is_none())
    }

    /// The engine answered request `id`: when it was asked ahead, the answer, or the error's
    /// kind and message, is held for the file's turn, and `true` (D-326). Nothing is shown.
    pub(super) fn task_ahead_answered(
        &mut self,
        id: u64,
        answer: Result<String, (String, String)>,
        retry_after: Option<u64>,
    ) -> bool {
        // A cancel the window did not make leaves nothing to show: the file's turn asks anew.
        if matches!(&answer, Err((kind, _)) if kind == "cancelled") {
            let ours = |s: &mut TaskScreen| {
                s.ahead
                    .take_if(|a| a.asking.request == id && a.answer.is_none())
                    .is_some()
            };
            let a = self.task.as_mut().is_some_and(ours);
            return a || self.task_parked.as_mut().is_some_and(ours);
        }
        let Some(a) = self.task_ahead_of(id) else {
            return false;
        };
        a.retry_at = retry_after
            .filter(|&n| n > 0)
            .map(|n| Instant::now() + Duration::from_secs(n.min(24 * 60 * 60)));
        a.answer = Some(answer);
        true
    }

    /// Request `id` has a delta: counted on a request asked ahead, so its turn shows how far it
    /// got. `true` when it was one.
    pub(super) fn task_ahead_delta(&mut self, id: u64, chars: usize) -> bool {
        let Some(a) = self.task_ahead_of(id) else {
            return false;
        };
        a.asking.chars = chars;
        true
    }

    /// The engine ended: a request asked ahead and still out says so at its turn.
    pub(super) fn task_ahead_ended(&mut self, why: &str) {
        for s in [self.task.as_mut(), self.task_parked.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Some(a) = s.ahead.as_mut().filter(|a| a.answer.is_none()) {
                a.answer = Some(Err(("ended".to_string(), why.to_string())));
            }
        }
    }

    /// A rewrite's answer: 5.5's review over the file, its Apply writing in place.
    fn task_rewrite_answer(&mut self, text: &str) {
        let Some(s) = self.task.as_mut() else { return };
        let Some(asking) = s.asking.take() else {
            return;
        };
        let index = asking.index;
        let Some(f) = s.files.get(index) else { return };
        let Some(original) = f.text.clone() else {
            return;
        };
        let name = f.name.clone();
        let path = f.path.clone();
        let eol = f.eol.clone();
        let bom = f.bom;
        let window = s.id;
        let instruction = s.instruction.text().trim().to_string();
        let fitted = core_ai::fit_end(&original, text);
        let result = core_ai::with_eol(&fitted, &eol);
        if result.trim().is_empty() {
            s.blocked = Some(format!(
                "{name}: the AI sent back no text. Nothing was changed."
            ));
            s.tick += 1;
            self.redraw();
            return;
        }
        if result == original {
            // The answer is of the text that was sent. A file changed on disk since (its request
            // went ahead, or it was edited while it was asked for) is not passed over as done:
            // the run stops at it, and the next press asks for it as it is now (review of #54,
            // 3).
            if self.task_file_changed(&path, &original, bom).is_some() {
                if let Some(s) = self.task.as_mut() {
                    s.notice = Some(changed_since_sent(&name, &s.primary_label()));
                    s.tick += 1;
                }
                self.redraw();
                return;
            }
            self.docs
                .set_toast(&format!("{name}: the AI changed nothing."));
            self.task_after_answer_skipped(index);
            return;
        }
        let hunks = mdedit_core::hunks::Hunks::new(&original, &result);
        let blocked = self.task_file_changed(&path, &original, bom);
        let preview = self.docs.prefs.ai_review_preview;
        let via = self.ai_via();
        let sent = self.task_sent_now();
        self.close_for_ai_panel();
        self.ai.panel = Some(Panel::Review(Review {
            doc: DocId::default(),
            start: 0,
            end: original.len(),
            original: original.clone(),
            result,
            subtitle: format!("{name} \u{00B7} whole file \u{00B7} {via}"),
            spec: Spec {
                title: format!("Edit {name}"),
                instruction: instruction.clone(),
            },
            hunks,
            list: Default::default(),
            blocked,
            preview,
            panes: None,
            sent: 0,
            due: None,
            base_dir: path.parent().map(Path::to_path_buf),
            file: Some(FileReview {
                path,
                window,
                index,
                bom,
                eol,
                instruction,
                sent,
                back: true,
            }),
        }));
        if preview {
            self.ai_open_panes();
        }
        self.ai.tick += 1;
        // While this one is reviewed, the next file's request is out (D-326).
        self.task_ask_ahead();
        self.redraw();
    }

    /// Why the file the review is about cannot be written now: it changed, or it is gone. A
    /// file that cannot be read, or is no longer UTF-8 text, is not the text the review is of:
    /// it is refused as changed, never taken for unchanged (review of #54, 4).
    fn task_file_changed(&self, path: &Path, original: &str, bom: bool) -> Option<String> {
        let changed = || Some(core_ai::BLOCKED_CHANGED.to_string());
        // A file that still holds the original is no longer than it (and its mark): one that
        // grew is changed, and is not read to find that out. A folder there now is not opened.
        let most = original.len().saturating_add(3);
        let Ok(bytes) = crate::library_pane::read_regular_bounded(path, most) else {
            return changed();
        };
        let (has, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
            Some(rest) => (true, rest),
            None => (false, &bytes[..]),
        };
        let Ok(text) = std::str::from_utf8(body) else {
            return changed();
        };
        if has != bom || text != original {
            return Some(core_ai::BLOCKED_CHANGED.to_string());
        }
        None
    }

    /// The review's Apply on a file: the ticked changes are written in place, and the file's
    /// original goes into the run's record first (D-074, D-076).
    pub(super) fn task_review_apply(&mut self) {
        self.task_rewrite_retry = None;
        self.task_review_apply_until(Instant::now() + Duration::from_millis(100));
    }

    pub(super) fn task_rewrite_retry(&mut self, now: Instant) -> Option<Instant> {
        if self.ui.settings.is_some() || self.disk_busy() {
            return None;
        }
        let retry = self.task_rewrite_retry.as_ref()?;
        if now >= retry.due {
            let retry = self.task_rewrite_retry.take()?;
            if self.ai_panel_open()
                && self.ai.review().is_some_and(|r| {
                    r.file.as_ref() == Some(&retry.review)
                        && r.original == retry.original
                        && r.hunks.compose() == retry.approved
                })
            {
                self.task_review_apply_until(retry.until);
            }
        }
        self.task_rewrite_retry.as_ref().map(|r| r.due)
    }

    pub(super) fn task_rewrite_resume_after_settings(&mut self) {
        if let Some(retry) = &mut self.task_rewrite_retry {
            let now = Instant::now();
            retry.until = now + retry.until.saturating_duration_since(retry.due);
            retry.due = now;
        }
    }

    fn task_review_apply_until(&mut self, until: Instant) {
        let Some(Panel::Review(rv)) = self.ai.panel.as_ref() else {
            return;
        };
        let Some(fr) = rv.file.clone() else { return };
        if rv.blocked.is_some() || rv.hunks.ticked() == 0 {
            return;
        }
        let text = rv.hunks.compose();
        let original = rv.original.clone();
        if let Some(why) = self.task_file_changed(&fr.path, &original, fr.bom) {
            if let Some(rv) = self.ai.review() {
                rv.blocked = Some(why);
            }
            self.ai.tick += 1;
            self.redraw();
            return;
        }
        let Some(library) = self.library_dir() else {
            return;
        };
        if std::fs::metadata(&fr.path).is_ok_and(|m| m.permissions().readonly()) {
            if let Some(rv) = self.ai.review() {
                rv.blocked = Some("The file is read-only.".into());
            }
            self.ai.tick += 1;
            self.redraw();
            return;
        }
        let file = runs::RewriteFile {
            path: fr.path.clone(),
            before: original,
            after: text,
            bom: fr.bom,
        };
        let own = self.task_window_of(&fr).is_some();
        let written = if own {
            self.task_rewrite_into(&library, &fr, &file)
        } else {
            self.task_rewrite_alone(&library, &fr, &file)
        };
        match written {
            Ok(closed) => {
                let name = fr
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // A tab that holds the file shows the new text at once, and a preview following
                // it with it (pictures plan 4.4); one with unsaved changes is told instead.
                self.docs.check_changed();
                if closed.is_ok() {
                    self.docs.set_toast(&format!(
                        "{name} rewritten. Its original is in AI runs, where Undo brings it back."
                    ));
                }
                if let Some(s) = self.task_window_of(&fr)
                    && let Some(f) = s.files.get_mut(fr.index)
                {
                    f.done = true;
                    f.ticked = false;
                    s.tick += 1;
                }
                self.ai.panel = None;
                self.ai.tick += 1;
                self.task_review_goes_on(&fr);
                if let Err(e) = closed {
                    self.docs.fail_toast(&format!(
                        "{name} rewritten, but the run record could not be updated: {e}"
                    ));
                    self.redraw();
                }
            }
            Err(why) if rewrite_record_busy(&why) => {
                let now = Instant::now();
                if now < until {
                    self.task_rewrite_retry = Some(RewriteRetry {
                        due: (now + Duration::from_millis(2)).min(until),
                        until,
                        review: fr,
                        original: file.before,
                        approved: file.after,
                    });
                } else {
                    self.docs
                        .fail_toast("The run record is busy. Apply again to retry.");
                    self.redraw();
                }
            }
            Err(why) => {
                if let Some(rv) = self.ai.review() {
                    rv.blocked = Some(why);
                }
                self.ai.tick += 1;
                self.redraw();
            }
        }
    }

    /// The window a file review came from, open or parked behind the request's tab, when its
    /// file is still at the review's place; `None` for a review kept from a window since closed
    /// (audit 4, B4).
    fn task_window_of(&mut self, fr: &FileReview) -> Option<&mut TaskScreen> {
        let own = |s: &TaskScreen| {
            s.id == fr.window && s.files.get(fr.index).is_some_and(|f| f.path == fr.path)
        };
        if self.task.as_ref().is_some_and(own) {
            return self.task.as_mut();
        }
        if self.task_parked.as_ref().is_some_and(own) {
            return self.task_parked.as_mut();
        }
        None
    }

    /// The review's window is the one open now: only then does the run go on to its next file.
    fn task_owns(&self, fr: &FileReview) -> bool {
        self.task.as_ref().is_some_and(|s| {
            s.id == fr.window && s.files.get(fr.index).is_some_and(|f| f.path == fr.path)
        })
    }

    /// The run goes on with its next file when the review was the open window's and that
    /// window is still on Edit each; a review kept from a window since closed, or another one,
    /// or kept from before the window switched to another task, touches no window and sends
    /// nothing (review of #54, 6).
    fn task_review_goes_on(&mut self, fr: &FileReview) {
        let rewrite = self
            .task
            .as_ref()
            .is_some_and(|s| s.task == TaskKind::Rewrite);
        if rewrite && self.task_owns(fr) {
            self.task_rewrite_next();
        } else {
            self.redraw();
        }
    }

    /// The window's record takes the file's original. A record holds what can be read back
    /// (`runs::RECORD_MAX`): when the original would not fit, that record is closed as done and
    /// the file begins the next one (audit 4, B2). The `Ok` holds how the last close went.
    fn task_rewrite_into(
        &mut self,
        library: &Path,
        fr: &FileReview,
        file: &runs::RewriteFile,
    ) -> Result<std::io::Result<()>, String> {
        let sent = self.task_sent_now();
        let full = self.task_record.as_ref().is_some_and(|(_, record)| {
            !record.originals.is_empty() && !rewrite_fits_with_sent(record, library, file, &sent)
        });
        if full && let Some((path, record)) = self.task_record.as_mut() {
            let sent = record.sent.clone();
            save_rewrite_checkpoint(path, record, library, runs::State::Done, sent)
                .map_err(rewrite_checkpoint_error)?;
            self.task_rewritten += record.originals.len();
            self.task_record = None;
        }
        if self.task_record.is_none() {
            match runs::start_rewrite(library, &fr.instruction, Some(sent.clone()), &fr.path) {
                Ok(record) => self.task_record = Some(record),
                Err(e) => return Err(format!("The run's record could not be made: {e}")),
            }
        }
        let Some((record_path, record)) = self.task_record.as_mut() else {
            return Err("The run's record could not be made.".to_string());
        };
        if record.originals.is_empty() && !rewrite_fits_with_sent(record, library, file, &sent) {
            return Err(runs::RECORD_FULL.to_string());
        }
        // The guarded write compares this record to the last checkpoint on disk.
        // Save the newer request totals only after the file's rewrite succeeds.
        write_rewrite_record(record_path, record, library, file)?;
        let state = record.state;
        Ok(save_rewrite_checkpoint(
            record_path,
            record,
            library,
            state,
            Some(sent),
        ))
    }

    /// A review kept from a window since closed: its file is a run of its own, done at once, so
    /// no other window's record takes it (audit 4, B4).
    fn task_rewrite_alone(
        &mut self,
        library: &Path,
        fr: &FileReview,
        file: &runs::RewriteFile,
    ) -> Result<std::io::Result<()>, String> {
        let (path, mut record) = match self.task_detached_record.take() {
            Some((review, path, record)) if review == *fr && path.starts_with(library) => {
                (path, record)
            }
            _ => runs::start_rewrite(library, &fr.instruction, Some(fr.sent.clone()), &fr.path)
                .map_err(|e| format!("The run's record could not be made: {e}"))?,
        };
        if !rewrite_fits_with_sent(&record, library, file, &fr.sent) {
            return Err(runs::RECORD_FULL.into());
        }
        if let Err(why) = write_rewrite_record(&path, &mut record, library, file) {
            if rewrite_record_busy(&why) {
                self.task_detached_record = Some((fr.clone(), path, record));
            }
            return Err(why);
        }
        Ok(self.task_close_rewrite_record(
            path,
            record,
            library.to_path_buf(),
            Some(fr.sent.clone()),
        ))
    }

    /// Discard on a rewrite's review: this file stays as it was, and the run goes on.
    pub(super) fn task_review_discard(&mut self) {
        let Some(Panel::Review(rv)) = self.ai.panel.as_ref() else {
            return;
        };
        let Some(fr) = rv.file.clone() else { return };
        let name = fr
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.docs.set_toast(&format!("{name} was left as it was."));
        self.ai.panel = None;
        self.ai.tick += 1;
        self.task_review_left(&fr);
    }

    /// A file review shown again ("AI: Show the last result") has Back only while the window it
    /// came from is still open or parked (review of the task fixes, 1).
    pub(super) fn task_review_back_sync(&mut self) {
        let window = |s: &TaskScreen, fr: &FileReview| {
            s.id == fr.window && s.files.get(fr.index).is_some_and(|f| f.path == fr.path)
        };
        let Some(Panel::Review(rv)) = self.ai.panel.as_ref() else {
            return;
        };
        let Some(fr) = rv.file.as_ref() else { return };
        let back = self.task.as_ref().is_some_and(|s| window(s, fr))
            || self.task_parked.as_ref().is_some_and(|s| window(s, fr));
        if let Some(Panel::Review(rv)) = self.ai.panel.as_mut()
            && let Some(fr) = rv.file.as_mut()
        {
            fr.back = back;
        }
    }

    /// Back on a rewrite's review: the review goes, nothing is written, and the window is shown
    /// as it was, the file still ticked; the run waits for its button (the hand-driven run,
    /// finding 4). With the window since closed there is nothing to go back to: the review
    /// stays, and says so.
    pub(super) fn task_review_back(&mut self) {
        self.task_review_back_sync();
        let Some(Panel::Review(rv)) = self.ai.panel.as_ref() else {
            return;
        };
        let Some(fr) = rv.file.clone() else { return };
        if !fr.back {
            self.docs.set_toast(
                "The task window this file was in is closed, so there is nothing to go back to. \
                 Apply, Copy result or Discard this result.",
            );
            self.redraw();
            return;
        }
        let name = fr
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.ai.panel = None;
        self.ai.tick += 1;
        if let Some(s) = self.task_window_of(&fr) {
            s.notice = Some(format!(
                "{name} was not rewritten. “{}” asks for it again; the files rewritten before it \
                 stay so.",
                s.primary_label()
            ));
            s.tick += 1;
        }
        self.redraw();
    }

    /// Discard or Copy result on a file's review: the file is left as it was and unticked, so
    /// the run does not ask for it again, and the run goes on with the next (DESIGN 83; audit
    /// 4, B3).
    pub(super) fn task_review_left(&mut self, fr: &FileReview) {
        if let Some(s) = self.task_window_of(fr)
            && let Some(f) = s.files.get_mut(fr.index)
        {
            f.ticked = false;
            s.recount_limit();
            s.tick += 1;
        }
        self.task_review_goes_on(fr);
    }

    /// Run again on a rewrite's review: the same instruction, the same file. With the window
    /// that asked closed there is nothing to ask from, and the review stays (audit 4, B10).
    pub(super) fn task_review_again(&mut self) {
        let Some(Panel::Review(rv)) = self.ai.panel.as_mut() else {
            return;
        };
        let Some(fr) = rv.file.clone() else { return };
        if !self.task_owns(&fr) {
            self.docs.fail_toast(
                "The task window this file was in is closed, so it cannot be asked again. \
                 Apply, Copy result or Discard this result.",
            );
            self.redraw();
            return;
        }
        self.ai.panel = None;
        self.ai.tick += 1;
        self.task_rewrite_begin(fr.index);
    }

    /// The file's answer changed nothing or was not applied: the run goes on with the next one.
    fn task_after_answer_skipped(&mut self, index: usize) {
        if let Some(s) = self.task.as_mut()
            && let Some(f) = s.files.get_mut(index)
        {
            f.done = true;
            f.ticked = false;
        }
        self.task_rewrite_next();
    }

    /// The run is over: its record says done, and the window says what happened.
    pub(super) fn task_rewrite_finish(&mut self) {
        self.task_drop_ahead();
        let written = self.task_rewritten
            + self
                .task_record
                .as_ref()
                .map(|(_, r)| r.originals.len())
                .unwrap_or(0);
        let closed = self.task_finish_record();
        self.task_rewritten = 0;
        self.task_sent = Sent::default();
        self.task_remember_kind();
        // A read or a question goes with the window, so nothing it found reaches the next
        // (D-250).
        self.task_add_forget();
        self.task = None;
        self.task_parked = None;
        self.task_plan = None;
        if let Err(e) = closed {
            self.docs
                .fail_toast(&format!("The record could not be updated: {e}"));
        } else if written > 0 {
            self.docs.set_toast(&format!(
                "{} rewritten. Undo is in AI runs.",
                if written == 1 {
                    "1 file".to_string()
                } else {
                    format!("{written} files")
                }
            ));
        }
        self.redraw();
    }

    /// Closes the active rewrite record on completion or Cancel. The pathname of an empty record may now belong to another writer.
    fn task_finish_record(&mut self) -> io::Result<()> {
        let Some((path, record)) = self.task_record.take() else {
            return Ok(());
        };
        if record.originals.is_empty() {
            return Ok(());
        }
        let Some(library) = self.library_dir() else {
            return Ok(());
        };
        // Count every request, including one asked ahead after the last file was written.
        self.task_close_rewrite_record(path, record, library, Some(self.task_sent_now()))
    }

    fn task_close_rewrite_record(
        &mut self,
        path: PathBuf,
        record: runs::Record,
        library: PathBuf,
        sent: Option<Sent>,
    ) -> io::Result<()> {
        let now = Instant::now();
        let mut close = RewriteClose {
            due: now + Duration::from_millis(2),
            until: now + Duration::from_millis(100),
            path,
            record,
            library,
            sent,
        };
        match close.save() {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                self.task_rewrite_closes.push(close);
                Ok(())
            }
            result => result,
        }
    }

    pub(super) fn task_rewrite_closes(&mut self, now: Instant) -> Option<Instant> {
        if let Some(error) = self.retry_rewrite_closes(now) {
            self.docs
                .fail_toast(&format!("The run record could not be updated: {error}"));
            self.redraw();
        }
        self.task_rewrite_closes.iter().map(|close| close.due).min()
    }

    fn retry_rewrite_closes(&mut self, now: Instant) -> Option<io::Error> {
        let mut failure = None;
        self.task_rewrite_closes.retain_mut(|close| {
            if now < close.due {
                return true;
            }
            match close.save() {
                Ok(()) => false,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock && now < close.until => {
                    close.due = (now + Duration::from_millis(2)).min(close.until);
                    true
                }
                Err(error) => {
                    failure = Some(error);
                    false
                }
            }
        });
        failure
    }

    /// Leaving the editor stops its deadlines. Finish any queued checkpoint within the same
    /// retry window it already had, including one last attempt for an expired deadline.
    pub(super) fn task_rewrite_closing(&mut self) -> Option<io::Error> {
        let mut failure = None;
        while let Some(due) = self.task_rewrite_closes.iter().map(|close| close.due).min() {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            if let Some(error) = self.retry_rewrite_closes(Instant::now()) {
                failure = Some(error);
            }
        }
        failure
    }

    /// What the window has sent: its bytes and requests, and the connection and model the last
    /// of Edit each's requests went to (the ones chosen now before any did; review of #54, 15).
    fn task_sent_now(&self) -> Sent {
        let p = &self.docs.prefs;
        let c = p.ai_connection;
        let (connection, model) = if self.task_sent.connection.is_empty() {
            (c.key().to_string(), p.ai_model(c).to_string())
        } else {
            (
                self.task_sent.connection.clone(),
                self.task_sent.model.clone(),
            )
        };
        Sent {
            connection,
            model,
            bytes: self.task_sent.bytes,
            requests: self.task_sent.requests,
        }
    }

    /// The engine's answer to the task window.
    pub(super) fn task_done(&mut self, text: &str) {
        let Some(s) = self.task.as_ref() else { return };
        let Some(asking) = s.asking.as_ref() else {
            return;
        };
        // The task that asked, not the one the window shows now (audit 4, B5).
        match asking.task {
            TaskKind::File => self.task_file_answer(text),
            TaskKind::Rewrite => self.task_rewrite_answer(text),
            TaskKind::Parts => self.task_parts_answer(text),
            // Cut into notes asks through each file's plan card, and Write them up through its own
            // run, never through the window's one request.
            TaskKind::Split | TaskKind::Notes => {
                if let Some(s) = self.task.as_mut() {
                    s.asking = None;
                    s.tick += 1;
                }
            }
        }
    }

    /// A task window's request failed, or the engine ended.
    pub(super) fn task_failed(&mut self, kind: &str, message: &str) {
        if kind == "cancelled" {
            return;
        }
        let Some(s) = self.task.as_mut() else { return };
        // The request is no longer out: an error leaves its place, and the window says why.
        if let Some(asking) = s.asking.take() {
            s.parts.pending = None;
            s.blocked = Some(match kind {
                "auth" | "not_found" | "bad_request" => {
                    format!("{message} Check Settings \u{203A} AI.")
                }
                _ => message.to_string(),
            });
            let _ = asking;
        }
        s.tick += 1;
        self.redraw();
    }

    /// The request in flight from the task window is stopped.
    pub(super) fn task_cancel_request(&mut self) {
        self.cancel_workflow_read(ReadLane::PartsReply);
        if let Some(s) = self.task.as_mut()
            && let Some(asking) = s.asking.take()
        {
            self.ai.cancel_task(asking.request);
            // The request asked ahead stops with it, its answer never read (D-326).
            let ahead = self.task_drop_ahead();
            if let Some(s) = self.task.as_mut() {
                s.parts.pending = None;
                s.blocked = None;
                s.tick += 1;
            }
            match ahead {
                Some(name) => self.task_say(&stopped_ahead(&name)),
                None => self.task_say("Stopped."),
            }
            self.redraw();
        }
    }

    fn task_stop_request(&mut self) -> bool {
        if self.task.as_ref().is_some_and(|s| s.asking.is_some()) {
            self.task_cancel_request();
            true
        } else {
            self.notes_stop()
        }
    }

    /// An in-flight Parts request stays in the task window while its exact text is shown over it.
    /// Write them up uses the picture card; other idle tasks use a read-only tab.
    pub(super) fn task_show_sent(&mut self) {
        if self
            .task
            .as_ref()
            .is_some_and(|s| s.asking.as_ref().is_some_and(|a| a.task == TaskKind::Parts))
        {
            self.sent_card_show();
            return;
        }
        if self.task.as_ref().is_some_and(|s| s.busy()) {
            self.task_say("The request is out. Its answer comes first.");
            return;
        }
        if self
            .task
            .as_ref()
            .is_some_and(|s| s.task == TaskKind::Notes)
        {
            self.sent_card_show();
            return;
        }
        self.task_sent_tab();
    }

    /// Tabs closed, by Close, Close others or Close all: when the one "Show what is sent" opened
    /// is gone, its window comes back.
    pub(super) fn task_sent_tab_closed(&mut self) {
        let ours = self.task.is_none()
            && self.task_plan.is_none()
            && self
                .task_parked
                .as_ref()
                .and_then(|t| t.sent_tab)
                .is_some_and(|id| self.docs.index_of_id(id).is_none());
        if ours {
            let kind = self.task_parked.as_ref().map_or(TaskKind::File, |t| t.task);
            self.task_open(kind, Vec::new());
        }
    }

    /// The literal request text in a read-only tab. The window is parked behind it, and "AI
    /// task…" brings it back.
    pub(super) fn task_sent_tab(&mut self) {
        if self.task.as_ref().is_some_and(|s| {
            s.task == TaskKind::Parts && s.asking.is_some() && s.parts.pending.is_none()
        }) {
            self.sent_card_show();
            return;
        }

        if let Some(s) = self
            .task
            .as_ref()
            .filter(|s| s.task == TaskKind::Parts && s.ai_on && s.asking.is_none())
        {
            let input = match PartsRead::capture(s) {
                Ok(input) => input,
                Err(why) => {
                    self.task_show_request_text(parts_request_preview(Err(why)));
                    return;
                }
            };
            let submitted = PartsSubmission {
                window: s.id,
                selection: input.clone(),
                connection: self.parts_connection(),
            };
            self.read_for_workflow(
                ReadLane::Parts,
                move |stop| parts_request_preview(input.read_cancellable(stop)),
                move |app, text| {
                    if app.parts_submission_current(&submitted)
                        && app.task.as_ref().is_some_and(|s| s.asking.is_none())
                    {
                        app.task_show_request_text(text);
                    }
                },
            );
            return;
        }
        let Some(text) = self.task_request_text() else {
            return;
        };
        self.task_show_request_text(text);
    }

    fn task_show_request_text(&mut self, text: String) {
        // The window is parked behind the tab: a folder being read and a question waiting are
        // stopped with it (D-250).
        self.task_add_forget();
        self.task_parked = self.task.take();
        let title = "What is sent";
        let i = self
            .docs
            .open_copy(title.to_string(), text.as_bytes(), None);
        self.docs.activate(i);
        let id = self.docs.tabs.get(i).map(|d| d.id);
        if let Some(t) = self.task_parked.as_mut() {
            t.sent_tab = id;
        }
        self.docs
            .set_toast("The request text is in this tab. Close the tab to go back to the window.");
        self.relayout_areas();
        self.redraw();
    }

    /// The exact text of every request the window would send, or why none is.
    pub(super) fn task_request_text(&self) -> Option<String> {
        let s = self.task.as_ref()?;
        if let Some(asking) = s.asking.as_ref().filter(|a| a.task == TaskKind::Parts) {
            return Some(format!(
                "SYSTEM:\n{}\n\nPROMPT:\n{}",
                parts::SYSTEM_NEW,
                asking.prompt
            ));
        }
        if !s.ai_on {
            return Some(
                "The AI connection is off. Nothing is sent.\n\nFile them and Cut into notes work \
                 without a request; Edit each and File its parts need one.\n"
                    .to_string(),
            );
        }
        let instruction = s.instruction.text().trim().to_string();
        if s.task == TaskKind::Parts {
            return Some(
                match PartsInput::read(s).and_then(|input| input.request(&instruction)) {
                    Ok(request) => {
                        format!(
                            "SYSTEM:\n{}\n\nPROMPT:\n{}",
                            parts::SYSTEM_NEW,
                            request.prompt
                        )
                    }
                    Err(why) => why,
                },
            );
        }
        let ids = s.taking_part();
        let mut out = String::new();
        // Said as it is: before any request, what would go; after one, what goes for the files
        // ticked now (the hand-driven run, finding 6).
        let made = self.task_sent.requests;
        out.push_str(&if made == 0 {
            "What the AI task window would send. Nothing has been sent yet.\n".to_string()
        } else {
            format!(
                "What the AI task window sends for the files ticked now. It has made {} \
                 already.\n",
                crate::import_ui::count(made as usize, "request", "requests")
            )
        });
        out.push_str(
            "The window is behind this tab: close the tab, or AI task\u{2026}, to go back to \
             it.\n\n",
        );
        match s.task {
            TaskKind::Notes => out.push_str(&crate::notes_task::request_text(
                s,
                &instruction,
                &self.notes_headings(),
            )),
            TaskKind::File => {
                let batches: Vec<&[usize]> = ids.chunks(s.limits.batch.max(1)).collect();
                for (k, batch) in batches.iter().enumerate() {
                    out.push_str(&format!(
                        "=== REQUEST {} of {} ===\nSYSTEM:\n{}\n\nPROMPT:\n",
                        k + 1,
                        batches.len(),
                        task_ui::FILING_SYSTEM
                    ));
                    out.push_str(&task_ui::filing_prompt(&instruction, batch, &s.files));
                    out.push('\n');
                }
            }
            TaskKind::Rewrite => {
                // A file asked for ahead, with what is chosen now, is shown as its request went:
                // the file read when it was asked, not when it was added (review of #54, 14).
                let with = self.task_rewrite_with();
                let ahead = s.ahead.as_ref().filter(|a| a.with == with);
                for (k, &i) in ids.iter().enumerate() {
                    let f = &s.files[i];
                    out.push_str(&format!(
                        "=== REQUEST {} of {}: {} ===\nSYSTEM:\n{}\n\nPROMPT:\n",
                        k + 1,
                        ids.len(),
                        f.name,
                        core_ai::SYSTEM
                    ));
                    match ahead.filter(|a| a.asking.index == i) {
                        Some(a) => out.push_str(&a.asking.prompt),
                        None => out.push_str(&core_ai::prompt(
                            &instruction,
                            f.text.as_deref().unwrap_or(""),
                        )),
                    }
                    out.push('\n');
                }
            }
            TaskKind::Split => {
                if instruction.is_empty() {
                    return Some(
                        "No request: each file's plan is cut at its headings. Type an instruction \
                         to ask the AI to cut it."
                            .to_string(),
                    );
                }
                let mut requests = 0;
                for &i in &ids {
                    let f = &s.files[i];
                    let Ok(bytes) = crate::library_pane::read_regular_bounded(
                        &f.path,
                        task_ui::ADD_MAX as usize,
                    ) else {
                        continue;
                    };
                    let loaded = mdedit_core::load::load_bytes(&bytes, &self.docs.load_options());
                    let buffer = loaded.buffer;
                    let headings = crate::plan_ui::headings_of(&buffer);
                    let doc = mdedit_core::split::document(&buffer);
                    let Ok(outline) = mdedit_core::split::answer::outline(
                        &*doc,
                        &headings,
                        mdedit_core::split::answer::OUTLINE_MAX,
                    ) else {
                        continue;
                    };
                    requests += 1;
                    out.push_str(&format!(
                        "=== REQUEST {requests}: {} ===\nSYSTEM:\n{}\n\nPROMPT:\n",
                        f.name,
                        mdedit_core::split::answer::SYSTEM
                    ));
                    out.push_str(&mdedit_core::split::answer::prompt(
                        &instruction,
                        &f.name,
                        &outline,
                    ));
                    out.push('\n');
                }
                if requests == 0 {
                    return Some("No file can be sent: each plan is cut at its headings.".into());
                }
            }
            TaskKind::Parts => {}
        }
        Some(out)
    }

    /// Escape, Cancel, or the end of a task: the window goes, a request with it. A rewrite's
    /// record stays, closed as done, so what was written can be undone.
    /// "AI task…" opens next on the task this window closes on (finding 10), however it closes:
    /// Cancel, Esc, or a rewrite run that ends.
    fn task_remember_kind(&mut self) {
        if let Some(kind) = self.task.as_ref().map(|s| s.task.pref())
            && self.docs.prefs.ai_task != kind
        {
            let mut p = self.docs.prefs.clone();
            p.ai_task = kind;
            self.set_prefs(p);
        }
    }

    pub(super) fn task_close(&mut self) {
        for lane in [
            ReadLane::Parts,
            ReadLane::PartsReply,
            ReadLane::CopyNames,
            ReadLane::TaskFiles,
            ReadLane::TaskOpen,
            ReadLane::TaskPrompts,
        ] {
            self.cancel_workflow_read(lane);
        }
        self.hide_tip();
        self.task_remember_kind();
        self.notes_close();
        self.parts_drop_review();
        // A folder being read and a question waiting go with the window, so nothing it found
        // reaches the next one (D-250).
        self.task_add_forget();
        let asking = self.task.as_mut().and_then(|s| s.asking.take());
        if let Some(asking) = asking {
            self.ai.cancel_task(asking.request);
        }
        self.task_drop_ahead();
        if let Err(e) = self.task_finish_record() {
            self.docs
                .fail_toast(&format!("The record could not be updated: {e}"));
        }
        self.task_sent = Sent::default();
        self.task_rewritten = 0;
        // A read or a question goes with the window (D-250).
        self.task_add_forget();
        self.task = None;
        self.task_parked = None;
        self.task_plan = None;
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    /// The primary button's work on the plan face: the links.
    pub(super) fn task_primary(&mut self) {
        if self.task_stop_request() {
            return;
        }
        // A question waiting on its answer is not run past: the plan would leave the held files
        // out silently (D-250). Nor does it run while answered files wait or are being probed
        // (D-252).
        if self.task.as_ref().is_some_and(TaskScreen::has_offer)
            || self.task_answer.is_some()
            || self.task_probing
        {
            return;
        }
        let Some(s) = self.task.as_ref() else { return };
        if s.planned {
            self.task_file_write();
        } else {
            self.task_run();
        }
    }

    /// `--task-demo files|files-same|files-other|files-other-off|files-off|files-plan|sent`: the window for a
    /// shot, made from the fixtures under `fixtures/task-demo/` (`task-demo-same` for
    /// `files-same`, which holds a copy of `pasta.md`), with no engine and nothing sent.
    pub(super) fn task_demo(&mut self, name: &str) -> bool {
        if name.starts_with("notes") {
            return self.notes_demo(name);
        }
        if matches!(
            name,
            "parts"
                | "parts-pick"
                | "parts-asking"
                | "parts-filing"
                | "parts-sent-retry"
                | "parts-off"
                | "parts-too-big"
                | "parts-unblocked"
                | "parts-unreadable"
                | "parts-none"
                | "parts-ready"
                | "parts-keep"
                | "parts-stale"
                | "parts-one"
                | "parts-keys"
                | "parts-stopped"
                | "parts-switch"
                | "parts-field-menu"
                | "parts-history-open"
                | "parts-history-full"
                | "parts-history-unreadable"
                | "parts-history-too-large"
                | "parts-examples"
                | "parts-examples-filled"
                | "parts-new"
        ) {
            return self.task_demo_parts(name);
        }
        if name == "files-same" {
            // Files of the same bytes (phase 5, item 4): `pasta2.md` is a byte-identical copy
            // of `pasta.md`, and its row says so.
            return self.task_demo_files(name, Path::new("fixtures/task-demo-same"));
        }
        self.task_demo_files(name, Path::new("fixtures/task-demo"))
    }

    fn task_demo_parts(&mut self, name: &str) -> bool {
        let dir = Path::new("fixtures/task-parts");
        let paths = [
            "uncategorized.md",
            "pasta.md",
            "bread.md",
            "soups.md",
            "menu-2025.md",
        ]
        .map(|file| dir.join(file));
        let mut files: Vec<_> = paths.iter().map(|p| self.task_probe(p)).collect();
        files.push(self.task_probe(Path::new("fixtures/task-demo/lasagne.jpg")));
        if files.first().is_none_or(|f| f.text.is_none()) {
            return false;
        }
        files[4].ticked = false;
        let mut s = TaskScreen::new(
            TaskKind::Parts,
            Vec::new(),
            DestChoice::Decide,
            // No saved prompt: the task shows its examples (`task_examples.rs`).
            if name.starts_with("parts-examples") {
                Vec::new()
            } else {
                vec![core_ai::SavedPrompt {
                    name: "By dish".into(),
                    instruction:
                        "Each recipe to the note of its dish; shopping lists stay where they are."
                            .into(),
                    kind: core_ai::PromptKind::Parts,
                }]
            },
            "Claude Code · Sonnet".into(),
        );
        self.task_seq += 1;
        s.id = self.task_seq;
        s.win = self.logical();
        s.scale = self.scale;
        s.files = files;
        s.from = Some("The notes of Recipes, from the Notes pane.".into());
        s.ai_on = name != "parts-off";
        s.instruction
            .set_text(if name.starts_with("parts-examples") {
                ""
            } else {
                "Each recipe to the note of its dish."
            });
        s.recount_limit();
        if name != "parts-pick" {
            s.parts.select_source(0);
            s.recount_limit();
        }
        let mut review = None;
        match name {
            // Nothing ticked to file into: every part goes to a new note (3.5).
            "parts-new" => {
                for f in s.files.iter_mut().skip(1) {
                    f.ticked = false;
                }
                s.recount_limit();
            }
            "parts-one" => {
                s.files.truncate(1);
                s.recount_limit();
                s.parts.peers = Some(PeerOffer {
                    group: "Recipes".into(),
                    paths: paths.into_iter().skip(1).collect(),
                });
            }
            "parts-keys" => {
                s.focus = Focus::TakeFrom;
                s.parts.key_focus = true;
            }
            "parts-too-big" | "parts-unblocked" => s.blocked = Some(
                "Too much for one request: uncategorized.md and the headings of 64 notes are 212 KB of 200 KB. Untick some notes, or split the source first.".into()),
            "parts-unreadable" => s.blocked = Some("The answer could not be read: it had no \"parts\" array.".into()),
            "parts-asking" | "parts-sent-retry" => {
                if let Ok(input) = PartsInput::read(&s)
                    && let Ok(request) = input.request(s.instruction.text())
                {
                    let retried = name == "parts-sent-retry";
                    let prompt = if retried {
                        input.parse("{}").err().and_then(|fault| {
                            parts::retry_prompt(&request.prompt, fault).ok()
                        }).unwrap_or_else(|| request.prompt.clone())
                    } else {
                        request.prompt.clone()
                    };
                    s.asking = Some(Asking {
                        task: TaskKind::Parts,
                        request: 0,
                        what: "Asking Claude Code · Sonnet · uncategorized.md into 3 notes…".into(),
                        chars: 1240,
                        index: 0,
                        prompt,
                        batch: Vec::new(),
                    });
                    s.parts.pending = Some(Box::new(Pending { input, request, retried, sent: Sent::default(), submission: None }));
                }
            }
            "parts-none" | "parts-ready" | "parts-keep" | "parts-stale" => {
                let reply = if name == "parts-none" {
                    r#"{"parts":[]}"#
                } else {
                    r#"{"parts":[{"from":3,"to":3,"note":0,"under":3,"confidence":0.9},{"from":5,"to":5,"note":1,"heading":"Quick bread","confidence":0.8}]}"#
                };
                if let Ok(input) = PartsInput::read(&s)
                    && let Ok(plan) = input.parse(reply)
                {
                    review = Some((plan, input));
                }
            }
            "parts-history-open" | "parts-history-full" => {
                // The owner's approved picture (D-312): 2026-12-01 at noon, UTC, so the dates
                // are the same on every run.
                let now = 1_796_126_400;
                let day = 86_400;
                s.history = [
                    ("Bullets that match no existing file go into a new file named after them", now - 600),
                    ("Move each bullet to the note it is about", now - 7200),
                    ("Only move what is clearly about one note", now - day),
                    ("File the to-do items under the project they belong to", now - 3 * day),
                ]
                .map(|(text, at)| mdedit_core::prompt_history::Entry { text: text.into(), at })
                .to_vec();
                // A full list of ten, for the window too short to show it all.
                if name == "parts-history-full" {
                    for k in 4..10 {
                        s.history.push(mdedit_core::prompt_history::Entry {
                            text: format!("An older instruction, number {}", k + 1),
                            at: now - (k as i64) * day,
                        });
                    }
                }
                s.instruction.set_text(&s.history[0].text.clone());
                s.history_open = true;
                s.history_sel = Some(0);
                s.history_now = (now, 0);
            }
            "parts-history-unreadable" | "parts-history-too-large" => {
                let why = if name == "parts-history-too-large" {
                    format!("the file holds more than {} bytes", mdedit_core::prompt_history::MAX_BYTES)
                } else {
                    "access denied".into()
                };
                s.history_open = true;
                s.notice = Some(super::task_history::history_unreadable(why));
            }
            "parts-stopped" => s.notice = Some("Stopped.".into()),
            "parts-filing" => {
                s.filing = true;
                s.notice = Some("Filing the parts…".into());
            }
            "parts-switch" => s.notice = Some("A plan is kept. Switch again to drop it.".into()),
            _ => {}
        }
        self.task = Some(s);
        self.task_history_sync();
        self.close_for_ai_panel();
        if let Some((plan, input)) = review {
            self.parts_plan_ready(plan, input, None);
            self.parts_back();
            if let Some(s) = self.task.as_mut() {
                s.notice = None;
            }
        }
        match name {
            "parts-examples-filled" => self.task_act(Hit::Example(0)),
            "parts-keep" => self.task_act(Hit::PartsTake(false)),
            "parts-stale" | "parts-unblocked" => self.task_act(Hit::File(3)),
            "parts-sent-retry" => {
                self.task_show_sent();
                self.compose();
                self.sent_card_key(KeyName::End);
            }
            _ => {}
        }
        if name == "parts-pick" {
            self.compose();
            self.task_act(Hit::PartsSource);
        } else if name == "parts-field-menu" {
            self.compose();
            if let Some(a) = self
                .task
                .as_ref()
                .and_then(|s| s.field_area(Focus::Instruction))
            {
                self.ui.mouse = (a.frame().x + 48.0, a.frame().cy());
                self.task_right_press();
            }
        }
        true
    }

    pub(super) fn task_demo_files(&mut self, name: &str, dir: &Path) -> bool {
        if !dir.is_dir() {
            return false;
        }
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|r| r.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        if names.is_empty() {
            return false;
        }
        names.sort();
        let kind = match name {
            "files-other"
            | "files-other-off"
            | "edit-asking"
            | "edit-stopped-ahead"
            | "edit-added-wait"
            | "edit-changed-since-sent" => TaskKind::Rewrite,
            _ => TaskKind::File,
        };
        let ai_on = !matches!(name, "files-off" | "files-other-off");
        let via = if ai_on {
            "Claude".to_string()
        } else {
            self.ai_via()
        };
        self.task_seq += 1;
        let window = self.task_seq;
        let mut s = TaskScreen::new(
            kind,
            Vec::new(),
            DestChoice::New("Recipes".to_string()),
            self.docs.ai_file_prompts.clone(),
            via.clone(),
        );
        s.id = window;
        s.win = self.logical();
        s.scale = self.scale;
        s.ai_on = ai_on;
        self.task = Some(s);
        self.task_history_sync();
        self.close_for_ai_panel();
        let probed: Vec<_> = names.iter().map(|p| self.task_probe(p)).collect();
        let Some(s) = self.task.as_mut() else {
            return true;
        };
        s.files = probed;
        s.recount_limit();
        if name == "files-same" && s.win.0 < 700.0 {
            // The narrow shot shows the pair the mark is on: scrolled past the heading and the
            // two text rows above them (the wide window shows every row, and scrolls none).
            s.list.scroll = task_ui::GROUP_H + 2.0 * task_ui::ROW_H;
        }
        if name == "files-long-dest" {
            // A group whose folder is deep and long, made up for the shot: the WHERE IT GOES
            // row must fit it beside the section field at every width.
            let home = if cfg!(windows) {
                r"C:\Users\someone\AppData\Local\mdedit\library\Recipes from my grandmother's kitchen"
            } else {
                "/home/someone/.local/share/mdedit/library/Recipes from my grandmother's kitchen"
            };
            s.groups = vec![crate::task_ui::Group {
                name: "Recipes from my grandmother's kitchen".to_string(),
                file: PathBuf::from(home).with_extension("md"),
                home: PathBuf::from(home),
            }];
            s.section.set_text("Italian main courses");
        }
        if !s.groups.is_empty() {
            s.dest = DestChoice::Group(0);
        } else {
            s.dest = DestChoice::New("Recipes".to_string());
        }
        s.instruction.set_text(match s.task {
            TaskKind::Notes => "One note per room, with what to buy for it.",
            TaskKind::File => "Sort these into my recipes and bread notes.",
            TaskKind::Split => "One note per recipe.",
            TaskKind::Rewrite => "Make the method clearer, not longer.",
            TaskKind::Parts => "Each recipe to the note of its dish.",
        });
        if matches!(
            name,
            "files-plan" | "files-adding" | "files-drop-during-write"
        ) {
            demo_plan(s);
        }
        if name == "files-plan-nogroup" {
            // The plan face with no group chosen: "Add N to the library" off, the reason in
            // the footer (the hand-driven run, finding 8).
            demo_plan(s);
            s.dest = DestChoice::Decide;
        }
        if name == "files-esc" {
            // Esc on a window holding files: what closing drops, said once in the window
            // (finding 2).
            s.focus = Focus::None;
            s.esc_warned = true;
            s.notice = Some(s.esc_warning());
        }
        if name == "files-empty" {
            // No file: the button off with no count, the footer saying what to do (finding 16).
            s.files.clear();
            s.instruction.set_text("");
        }
        if name == "files-ask-empty" {
            // The first add of a big folder: the window empty, with the empty state's words, and
            // the question over the foot of the list (D-250): shot `task-files-ask-empty`.
            s.files.clear();
            s.ask = Some(format!(
                "Add {} files from Photos?",
                import::group_digits(1_240)
            ));
        }
        if name == "files-unreadable" {
            // A folder the walk could not read at all says so in the window (D-250): shot
            // `task-files-unreadable`.
            s.notice = Some("Could not read Locked.".to_string());
        }
        if name == "files-nothing-new" {
            // A folder that brought nothing new says so, rather than adding nothing in silence
            // (D-251): shot `task-files-nothing-new`.
            s.notice = Some("Nothing new in Bread.".to_string());
        }
        if name == "files-copy" || name == "files-link" || name == "files-move" {
            // THE FILES (pictures plan 4.3, D-209) on the plan face: on "Copy them in" each row
            // says whether its file is copied in, and one already inside the library (made up
            // for the shot) is linked where it is; "files-link" is the switch on "Link them".
            demo_plan(s);
            let library = if cfg!(windows) {
                PathBuf::from(r"C:\Users\someone\Notes")
            } else {
                PathBuf::from("/home/someone/Notes")
            };
            if let Some(f) = s.files.iter_mut().find(|f| f.name == "notes.md") {
                f.path = library.join("Bread").join("notes.md");
            }
            s.library = library;
            if name == "files-link" {
                s.files_go = mdedit_core::prefs::FilesGo::Link;
            }
            if name == "files-move" {
                s.files_go = mdedit_core::prefs::FilesGo::Move;
            }
        }
        if name.starts_with("files-names")
            || matches!(name, "files-adding" | "files-drop-during-write")
        {
            // A copy named from its title (phase 5): "Copy them in" into a group whose folder
            // is `fixtures/task-demo-library/Recipes`, where `Pasta/fresh-pasta.md` is already.
            // `files-names` names each copy from the title the model gave it (the PDF keeps its
            // extension; a title of punctuation leaves the file its own name); `-taken` refuses
            // two names, one the folder has and one an earlier row's copy takes; `-edit` has F2's
            // field open on the first refused row; `-renamed` has the words typed there kept.
            let home = Path::new("fixtures")
                .join("task-demo-library")
                .join("Recipes");
            s.groups = vec![crate::task_ui::Group {
                name: "Recipes".to_string(),
                file: home.with_extension("md"),
                home,
            }];
            s.dest = DestChoice::Group(0);
            s.files_go = mdedit_core::prefs::FilesGo::Copy;
            s.planned = true;
            let taken = matches!(
                name,
                "files-names-taken" | "files-names-edit" | "files-names-renamed"
            );
            for f in s.files.iter_mut() {
                let (title, section) = match f.name.as_str() {
                    "pasta.md" if taken => ("Fresh pasta", "Pasta"),
                    "pasta.md" => ("Lasagne al forno", "Pasta"),
                    "bread.md" => ("Sourdough loaf", "Bread"),
                    "notes.md" if taken => ("Sourdough loaf", "Bread"),
                    "notes.md" => ("!!!", "Lists"),
                    "menu.pdf" => ("Dinner menu for Sunday", "Lists"),
                    _ => continue,
                };
                f.title = Some(title.to_string());
                f.title_names = true;
                f.sections = vec![section.to_string()];
            }
            let pasta = s.files.iter().position(|f| f.name == "pasta.md");
            let menu = s.files.iter().position(|f| f.name == "menu.pdf");
            let bread = s.files.iter().position(|f| f.name == "bread.md");
            let mut show = None;
            if let Some(i) = pasta {
                match name {
                    "files-names-changed" => {
                        s.files_go = mdedit_core::prefs::FilesGo::Move;
                        s.notice = Some(task_ui::NAMES_CHANGED.to_string());
                        show = Some(i);
                    }
                    "files-names-long-path" => {
                        s.files[i].sections = [
                            "Pasta recipes collected from friends and family over the years",
                            "Fresh pasta dough and recipes for special occasions at home",
                            "Lasagne recipes for family celebrations and Sunday lunches",
                        ]
                        .map(str::to_string)
                        .to_vec();
                        s.files[i].title = Some(
                            "Handmade fresh pasta and slow cooked Sunday lasagne with tomato sauce"
                                .to_string(),
                        );
                        show = Some(i);
                    }
                    "files-names-untitled-edit" => {
                        s.files[i].title = None;
                        show = Some(i);
                    }
                    "files-names-wide-title" => {
                        s.files[i].title = Some(
                            "Lasagne with handmade pasta, tomatoes from the garden, fresh basil and slow cooked sauce for a family lunch"
                                .to_string(),
                        );
                        show = Some(i);
                    }
                    "files-names-copy-stopped" => {
                        s.notice = Some(named_copy_failure(
                            "lasagne-al-forno.md",
                            "not a file that can be copied",
                        ));
                        show = Some(i);
                    }
                    _ => {}
                }
            }
            if let Some(i) = menu.filter(|_| name == "files-names-with") {
                s.files[i].with = bread;
                if let Some(bread) = bread {
                    s.files[i].sections = s.files[bread].sections.clone();
                }
                show = Some(i);
            }
            s.leave_out_unplaced();
            s.install_copy_names(s.copy_name_inputs().read(&Default::default()));
            if let Some(i) = pasta.filter(|_| name == "files-names-untitled-edit") {
                s.start_title_edit(i);
            }
            if let Some(i) =
                pasta.filter(|_| name == "files-names-edit" || name == "files-names-renamed")
                && s.start_title_edit(i)
                && let Some(edit) = s.title_edit.as_mut()
            {
                edit.field.set_text("Pasta for Sunday");
                if name == "files-names-renamed" {
                    s.commit_title_edit();
                }
            }
            if s.win.0 < 700.0 {
                // The narrow shots show the rows they are about: the PDF and the title with no
                // name, or the two refused rows (the wide window shows every row).
                let rows = if let Some(i) = show {
                    (0..i).filter(|&k| s.is_placed(k)).count() as f32
                } else if name == "files-names" {
                    1.0
                } else {
                    2.0
                };
                s.list.scroll = 4.0 + task_ui::GROUP_H + rows * task_ui::ROW_H;
            }
        }
        if name == "files-from" {
            // Opened from a section of the Notes pane (pictures plan 4.2): Edit each, and
            // the header says where the notes came from.
            s.task = TaskKind::Rewrite;
            s.instruction
                .set_text("Make the method clearer, not longer.");
            s.from =
                Some("The 3 notes of Recipes \u{203A} Pasta, from the Notes pane.".to_string());
        }
        if name == "files-add" {
            // The Add menu open, over made-up tabs: the one in front first and said so (D-207).
            let tab = |n: &str, front: bool| crate::task_ui::AddItem::Tab {
                path: PathBuf::from(n),
                name: n.to_string(),
                front,
            };
            s.add_items = vec![
                tab("shopping list.md", true),
                tab("week plan.txt", false),
                crate::task_ui::AddItem::Files,
            ];
            s.add_open = true;
        }
        if name == "files-stopped" {
            // The line a folder walk stopped at the window's cap says (D-248): the shots
            // `task-files-stopped` and `task-files-stopped-520`.
            s.notice = Some(format!(
                "Stopped at {} files; the rest of Photos was left out.",
                import::group_digits(task_ui::FILES_MAX)
            ));
        }
        if name == "edit-stopped-ahead" {
            // Stop on Edit each with the next file asked for ahead (D-326): the window says that
            // file was not written. Shots `task-edit-stopped-ahead` and its 520 px form.
            // The file ahead is the one after the file in front: the second that holds text.
            let ahead = (0..s.files.len())
                .filter(|&i| s.files[i].text.is_some())
                .nth(1)
                .and_then(|i| s.files.get(i))
                .map(|f| f.name.clone())
                .unwrap_or_default();
            s.notice = Some(stopped_ahead(&ahead));
        }
        if name == "edit-added-wait" {
            // Edit each's run is done with its files, and one dropped in during it waits for the
            // next press (review of #54, 1). Shots `task-edit-added-wait` and its 520 px form.
            let texts: Vec<usize> = (0..s.files.len())
                .filter(|&i| s.files[i].text.is_some())
                .collect();
            let (&last, done) = texts.split_last().unwrap_or((&0, &[]));
            for &i in done {
                s.files[i].done = true;
                s.files[i].ticked = false;
            }
            let name = s
                .files
                .get(last)
                .map(|f| f.name.clone())
                .unwrap_or_default();
            let label = s.primary_label();
            s.notice = Some(added_wait(1, &name, &label));
        }
        if name == "edit-changed-since-sent" {
            // The AI changed nothing in a file that changed on disk after it was sent: the run
            // stops at it (review of #54, 3). Shots `task-edit-changed-since-sent` and its
            // 520 px form.
            let texts: Vec<usize> = (0..s.files.len())
                .filter(|&i| s.files[i].text.is_some())
                .collect();
            if let Some(f) = texts.first().and_then(|&i| s.files.get_mut(i)) {
                f.done = true;
                f.ticked = false;
            }
            let name = texts
                .get(1)
                .and_then(|&i| s.files.get(i))
                .map(|f| f.name.clone())
                .unwrap_or_default();
            let label = s.primary_label();
            s.notice = Some(changed_since_sent(&name, &label));
        }
        if matches!(name, "files-adding" | "files-drop-during-write") {
            s.filing = true;
            s.notice = Some(
                if name == "files-drop-during-write" {
                    FILE_DROP_DURING_WRITE
                } else {
                    "Adding the files…"
                }
                .into(),
            );
        }
        if name == "files-ask" {
            // The question a folder add of more than 200 files asks (D-249): the shots
            // `task-files-ask` and `task-files-ask-520`.
            s.ask = Some(format!(
                "Add {} files from Photos?",
                import::group_digits(1_240)
            ));
        }
        if matches!(name, "files-asking" | "edit-asking") {
            s.asking = Some(Asking {
                request: 0,
                task: s.task,
                what: if name == "files-asking" {
                    "Asking Claude · 4 files…".into()
                } else {
                    "Asking Claude · pasta.md…".into()
                },
                chars: 1240,
                index: 0,
                prompt: String::new(),
                batch: Vec::new(),
            });
        }
        let review = if name == "review" {
            // The rewrite's review over the first text file, with a made-up result and no
            // engine: 5.5's list over the whole file, Apply writing in place.
            let at = s
                .files
                .iter()
                .position(|f| f.text.as_deref().is_some_and(|t| t.contains("Layer it.")))
                .or_else(|| s.files.iter().position(|f| f.text.is_some()))
                .unwrap_or(0);
            let f = &s.files[at];
            let original = f.text.clone().unwrap_or_default();
            let result = original.replace("Layer it.", "Layer it, then rest it for ten minutes.");
            let file_name = f.name.clone();
            let path = f.path.clone();
            let eol = f.eol.clone();
            let bom = f.bom;
            let instruction = s.instruction.text().to_string();
            s.task = TaskKind::Rewrite;
            s.tick += 1;
            Some((at, original, result, file_name, path, eol, bom, instruction))
        } else {
            None
        };
        s.tick += 1;
        self.relayout_areas();
        if let Some((at, original, result, file_name, path, eol, bom, instruction)) = review {
            let hunks = mdedit_core::hunks::Hunks::new(&original, &result);
            self.close_for_ai_panel();
            self.ai.panel = Some(Panel::Review(Review {
                doc: DocId::default(),
                start: 0,
                end: original.len(),
                original,
                result,
                subtitle: format!("{file_name} \u{00B7} whole file \u{00B7} {}", via),
                spec: Spec {
                    title: format!("Edit {file_name}"),
                    instruction: instruction.clone(),
                },
                hunks,
                list: Default::default(),
                blocked: None,
                preview: false,
                panes: None,
                sent: 0,
                due: None,
                base_dir: path.parent().map(Path::to_path_buf),
                file: Some(FileReview {
                    path,
                    window,
                    index: at,
                    bom,
                    eol,
                    instruction,
                    sent: Sent::default(),
                    back: true,
                }),
            }));
            self.ai.tick += 1;
        }
        if name == "sent" {
            self.task_show_sent();
        }
        if name == "files-settings" {
            // "Open AI settings" from the window: Settings in front, the window hidden behind
            // it until Settings closes (the hand-driven run, finding 1).
            self.ai_open_settings();
        }
        self.redraw();
        true
    }
}

fn named_copy_failure(name: &str, why: &str) -> String {
    format!("Nothing was added. Could not copy as {name} ({why}).")
}

/// The plan face of the shot `task-files-plan`: every file but the other kind is placed under
/// "Bread", and the one left over is left out as an answer leaves it: unticked.
pub(super) fn demo_plan(s: &mut TaskScreen) {
    s.planned = true;
    for (i, f) in s.files.iter_mut().enumerate() {
        if f.kind == FileKind::Other {
            continue;
        }
        f.title = Some(format!("A title {i}"));
        f.sections = vec!["Bread".to_string()];
    }
    s.leave_out_unplaced();
}

fn approved_copy_names(screen: &TaskScreen) -> Vec<(usize, Option<PathBuf>)> {
    screen
        .to_write()
        .into_iter()
        .map(|i| {
            let target = match screen.copy_name(i) {
                task_ui::CopyName::Named(name) => screen.file_folder(i).map(|dir| dir.join(name)),
                _ => None,
            };
            (i, target)
        })
        .collect()
}

/// What one read brings back from its thread: the files it probed (probe job, or a set of
/// `ASK_FILES` or fewer), or the paths it walked and read nothing of, for the question (D-250).
#[derive(Default)]
pub(super) struct TaskAdd {
    /// The window the read was started for: a result for another window is dropped (D-250).
    pub(super) window: u64,
    pub(super) probed: bool,
    pub(super) files: Vec<FileEntry>,
    explicit: Vec<FileEntry>,
    /// The paths the walk found and did not read: more than `ASK_FILES` of them (D-250).
    pub(super) walked: Vec<PathBuf>,
    /// How many files this read probed: none, when the question is asked first (D-250).
    pub(super) reads: usize,
    /// What the walk left out or could not read, one line each (D-250, D-251).
    pub(super) notes: Vec<String>,
    /// Folders of this read that brought nothing new, each named: it speaks for itself, unless
    /// the read was folded into a question (D-252).
    pub(super) empty: Vec<String>,
    /// How many folders the read walked, and the first one's name, as the question says them.
    pub(super) folders: usize,
    pub(super) folder: Option<String>,
    /// Started while the question stood: its paths belong to that question, so a "Leave them
    /// out" that comes before this read ends drops them too (D-251).
    pub(super) fold: bool,
}

/// A walked set of more than `ASK_FILES` files, waiting on the question: nothing of it has been
/// read (D-250).
#[derive(Default)]
pub(super) struct TaskHeld {
    pub(super) paths: Vec<PathBuf>,
    pub(super) folders: usize,
    pub(super) folder: Option<String>,
    pub(super) notes: Vec<String>,
}

/// What probing a file needs of the window, copied before a folder is read on its thread: the
/// window's own state is not read there (D-248).
#[derive(Clone)]
pub(super) struct Probe {
    limits: task_ui::Limits,
    load: mdedit_core::load::LoadOptions,
    /// The library's notes, as "already in the library" reads them.
    listed: Vec<PathBuf>,
}

impl Probe {
    /// What a file is to a task: text, a picture or another kind, and the reason it is left out
    /// when it is. A picture's bytes are never read; nor a PDF's or a Word file's. Nothing here
    /// reads the window: everything it needs is in the [`Probe`].
    fn file(&self, path: &Path) -> FileEntry {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut out = FileEntry {
            path: path.to_path_buf(),
            name,
            size: 0,
            kind: FileKind::Other,
            why: None,
            ticked: true,
            text: None,
            bom: false,
            sample: String::new(),
            digest: None,
            heading: None,
            title: None,
            title_names: false,
            sections: Vec::new(),
            with: None,
            over_limit: false,
            limited: false,
            eol: "\n".to_string(),
            modified: None,
            already: false,
            done: false,
            limits: self.limits,
            measure: Default::default(),
            thumb: None,
        };
        let meta = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) => {
                out.why = Some(format!("could not be read: {e}"));
                return out;
            }
        };
        if !meta.is_file() {
            out.why = Some("not a file".to_string());
            return out;
        }
        out.size = meta.len();
        out.modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| task_ui::date_of(d.as_secs()));
        out.already = self
            .listed
            .iter()
            .any(|p| crate::library_pane::same_note(p, path));
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if task_ui::PICTURES.contains(&ext.as_str()) {
            out.kind = FileKind::Picture;
            return out;
        }
        if let Some(why) = task_ui::other_reason(&ext) {
            out.why = Some(why.to_string());
            return out;
        }
        if out.size == 0 {
            out.why = Some("empty".to_string());
            // Two empty files have the same bytes — none of them — and their rows say so
            // (D-332). Nothing is read: the digest of no bytes is a constant.
            out.digest = Some(task_ui::whole_digest(&[]));
            return out;
        }
        if out.size > task_ui::ADD_MAX {
            out.why = Some(format!(
                "too large for this window: {} of {} MB",
                task_ui::size_text(out.size),
                task_ui::ADD_MAX / (1024 * 1024)
            ));
            return out;
        }
        let bytes = match crate::library_pane::read_regular_bounded(path, task_ui::ADD_MAX as usize)
        {
            Ok(b) => b,
            Err(e) => {
                out.why = Some(format!("could not be read: {e}"));
                return out;
            }
        };
        // The whole bytes are in hand: their digest is what a row's "the same as …" compares
        // (D-332). Made here, on the thread this probe runs on, once per add — a file whose
        // bytes are not text is hashed all the same: its rows can still say it is a twin.
        out.digest = Some(task_ui::whole_digest(&bytes));
        let loaded = mdedit_core::load::load_bytes(&bytes, &self.load);
        if loaded.info.has_nul || loaded.info.lossy {
            out.why = Some("not a text file".to_string());
            return out;
        }
        let all = loaded.buffer.rope().to_string();
        out.kind = FileKind::Text;
        out.sample = all.chars().take(task_ui::DIGEST_BYTES).collect();
        out.heading = task_ui::first_heading(&all);
        out.eol = loaded.info.eol.dominant().to_string();
        let utf8 = matches!(
            loaded.info.encoding,
            mdedit_core::encoding::Encoding::Utf8 | mdedit_core::encoding::Encoding::Utf8Bom
        );
        out.bom = loaded.info.encoding == mdedit_core::encoding::Encoding::Utf8Bom;
        if utf8 && bytes.len() <= out.limits.rewrite_bytes {
            out.text = Some(all);
        }
        out
    }
}

/// Walks `paths` for the window on the job's thread, counting the files that are new to it:
/// `known` and `room` are the window's and the question's, what they hold already and how many
/// new files the window takes; `held` is how many the question holds. `ASK_FILES` or fewer new
/// files are probed in this same job; more are returned unread, for the question (D-250). A
/// cancel returns nothing at all (D-248).
#[allow(clippy::too_many_arguments)]
pub(super) fn task_read(
    paths: Vec<PathBuf>,
    window: u64,
    probe: Probe,
    library: Option<PathBuf>,
    known: HashSet<String>,
    room: usize,
    mut held: HashSet<String>,
    probe_when_small: bool,
    fold: bool,
    cancel: &dyn Fn() -> bool,
) -> TaskAdd {
    let known = std::cell::RefCell::new(known);
    let mut add = TaskAdd {
        window,
        fold,
        ..TaskAdd::default()
    };
    let mut walked: Vec<PathBuf> = Vec::new();
    let mut explicit = HashSet::new();
    let mut direct = Vec::new();
    let mut folders = Vec::new();
    for path in paths {
        if cancel() {
            return TaskAdd::default();
        }
        if path.is_file() {
            if explicit.insert(path_key(&path)) {
                direct.push(path);
            }
        } else {
            folders.push(path);
        }
    }
    let mut room = room;
    let mut overflow = None;
    for path in direct {
        if cancel() {
            return TaskAdd::default();
        }
        let key = path_key(&path);
        if known.borrow().contains(&key) {
            continue;
        }
        if !held.remove(&key) {
            if room == 0 {
                overflow.get_or_insert_with(|| {
                    format!(
                        "Stopped at {} files; the rest was left out.",
                        import::group_digits(task_ui::FILES_MAX)
                    )
                });
                continue;
            }
            room -= 1;
        }
        known.borrow_mut().insert(key);
        add.explicit.push(probe.file(&path));
    }
    let held_count = held.len();
    known.borrow_mut().extend(held);
    let paths = folders;
    for path in paths {
        if cancel() {
            return TaskAdd::default();
        }
        let left = room.saturating_sub(walked.len());
        if left == 0 {
            // The window is full and the folder is not walked: the window says what it left
            // out, even so (D-250).
            overflow.get_or_insert_with(|| {
                format!(
                    "Stopped at {} files; the rest of {} was left out.",
                    import::group_digits(task_ui::FILES_MAX),
                    folder_name(&path)
                )
            });
            continue;
        }
        let wanted = |p: &Path| !known.borrow().contains(&path_key(p));
        let found = import::walk_every(
            &path,
            import::EveryWalk {
                files: left,
                library: library.as_deref(),
                wanted: &wanted,
            },
            cancel,
        );
        // What the walk left out and what it could not open are both kept (D-251).
        let notes_before = add.notes.len();
        if let Some(note) = walk_stopped_note(&path, &found) {
            if found.more {
                overflow.get_or_insert(note);
            } else {
                add.notes.push(note);
            }
        }
        if let Some(bad) = found.unreadable.first() {
            add.notes
                .push(format!("Could not read {}.", folder_name(bad)));
        }
        let before = walked.len();
        for file in found.files {
            if cancel() {
                return TaskAdd::default();
            }
            if known.borrow_mut().insert(path_key(&file)) {
                walked.push(file);
            }
        }
        // Only a folder that brings something new is one of the folders the question names.
        if walked.len() > before {
            add.folders += 1;
            if add.folder.is_none() {
                add.folder = Some(folder_name(&path));
            }
        } else if add.notes.len() == notes_before {
            // Nothing new, and nothing wrong with it: the folder speaks for itself, beside
            // what other folders of the same read said (D-252).
            add.empty.push(folder_name(&path));
        }
    }
    if let Some(notice) = overflow {
        add.notes.push(notice);
    }
    if probe_when_small && walked.len() + add.explicit.len() + held_count <= task_ui::ASK_FILES {
        add.probed = true;
        add.reads = walked.len() + add.explicit.len();
        add.files = walked.iter().map(|p| probe.file(p)).collect();
    } else {
        add.walked = walked;
    }
    add
}

/// Reads the files the question said yes to, on the job's thread, all ticked as an add does
/// (D-250), with what the walk said about them (D-251).
pub(super) fn task_probe_paths(
    paths: Vec<PathBuf>,
    window: u64,
    notes: Vec<String>,
    probe: Probe,
    cancel: &dyn Fn() -> bool,
) -> TaskAdd {
    let mut add = TaskAdd {
        window,
        probed: true,
        notes,
        ..TaskAdd::default()
    };
    for path in paths {
        if cancel() {
            return TaskAdd::default();
        }
        add.files.push(probe.file(&path));
        add.reads += 1;
    }
    add
}
/// What the window says of a folder walk that stopped before the end of the folder: at its cap on
/// files, at the entries it read, or at the depth it went to (D-247).
fn walk_stopped_note(folder: &Path, walked: &import::Every) -> Option<String> {
    let name = folder_name(folder);
    if walked.more {
        return Some(format!(
            "Stopped at {} files; the rest of {name} was left out.",
            import::group_digits(task_ui::FILES_MAX)
        ));
    }
    match walked.stopped? {
        import::Stop::Entries => Some(format!(
            "Stopped after reading {} files and folders; the rest of {name} was left out.",
            import::group_digits(import::MAX_READ)
        )),
        import::Stop::Depth => Some(format!(
            "Stopped at folders {} deep; the rest of {name} was left out.",
            import::MAX_DEPTH
        )),
    }
}

/// What Stop says when Edit each had a file asked for ahead (D-326): its answer is never read.
pub(super) fn stopped_ahead(name: &str) -> String {
    format!("Stopped. {name} was asked for ahead: nothing was written to it.")
}

/// What Edit each says when the AI changed nothing in a file that changed on disk after it
/// was sent (review of #54, 3): the answer is of the text before, so the run stops at it, and
/// the button, `label`, asks for it as it is now.
pub(super) fn changed_since_sent(name: &str, label: &str) -> String {
    format!(
        "{name} changed after it was sent: nothing was written to it. “{label}” asks for it as \
         it is now."
    )
}

/// What Edit each says when its run's files are done and `count` files added during the run
/// wait, the first of them `first` (review of #54, 1): nothing was sent for them, and the
/// button, `label`, sends them.
pub(super) fn added_wait(count: usize, first: &str, label: &str) -> String {
    if count == 1 {
        format!("{first} was added during the run, so it was not sent. “{label}” sends it.")
    } else {
        format!(
            "{count} files were added during the run, so they were not sent. “{label}” sends \
             them."
        )
    }
}

/// A row takes what was read again for its file's rewrite request: its text and what is told
/// from it. Its tick, its place and the window's limits stay the row's.
fn parts_request_preview(input: Result<PartsInput, String>) -> String {
    match input.and_then(|input| input.request(&input.instruction)) {
        Ok(request) => format!(
            "SYSTEM:\n{}\n\nPROMPT:\n{}",
            parts::SYSTEM_NEW,
            request.prompt
        ),
        Err(why) => why,
    }
}

fn check_parts_source(
    path: &Path,
    library: &Path,
) -> Result<crate::library_pane::LibraryRead, String> {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let meta = std::fs::metadata(path).map_err(|_| format!("“{name}” is not there any more."))?;
    if meta.is_dir() {
        return Err(format!(
            "“{name}” is a folder now, not the note the run wrote."
        ));
    }
    crate::library_pane::open_regular(path)
        .map_err(|e| format!("“{name}” could not be read: {e}"))?;
    let read = crate::library_pane::read_library_now(library);
    if !read
        .library
        .entries()
        .any(|(_, entry)| crate::library_pane::same_note(&entry.path, path))
    {
        return Err(format!("“{name}” is not a note of the library any more."));
    }
    Ok(read)
}

fn take_fresh(f: &mut FileEntry, fresh: &FileEntry) {
    f.size = fresh.size;
    f.kind = fresh.kind;
    f.why.clone_from(&fresh.why);
    f.text.clone_from(&fresh.text);
    f.bom = fresh.bom;
    f.sample.clone_from(&fresh.sample);
    f.heading.clone_from(&fresh.heading);
    f.eol.clone_from(&fresh.eol);
    f.modified.clone_from(&fresh.modified);
}

/// A folder as the window names it: its own name, or its whole path when it has none.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A path as the window tells two of them apart: the parts `same_path` compares, joined, each
/// folded where it folds them. One key per file, so a file and its folder are never added twice
/// (D-248).
pub(super) fn path_key(path: &Path) -> String {
    let mut out = String::new();
    for part in path.components() {
        if !out.is_empty() {
            out.push('/');
        }
        let text = part.as_os_str().to_string_lossy();
        if mdshared_app::paths::NAMES_IGNORE_CASE {
            out.push_str(&text.to_lowercase());
        } else {
            out.push_str(&text);
        }
    }
    out
}

/// The list's bar pair, as the list was last drawn.
fn task_list_bars(s: &task_ui::TaskScreen) -> Bars {
    (s.list.bar(), None)
}

/// The list as `BarPointer` sees it: the content and the view down, the scroll as the offset
/// (the view as the bar draws it, `ListState::view`).
fn task_list_vp(s: &task_ui::TaskScreen) -> Viewport {
    let mut vp = Viewport::new(
        (0.0, f64::from(s.list.content)),
        (0.0, f64::from(s.list.view)),
    );
    vp.offset = (0.0, f64::from(s.list.scroll));
    vp
}

#[cfg(test)]
#[test]
fn r14_file_them_final_link_writer_checks_the_home_in_its_input() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Group.md");
    let group = Group {
        name: "Group".into(),
        file: file.clone(),
        home: dir.path().join("Approved"),
    };
    let changed = "# Group\n\nhome: Changed\n";
    std::fs::write(&file, changed).unwrap();
    let link = runs::Link {
        line: "- [Note](Note.md)".into(),
        path: PathBuf::from("Note.md"),
        title: "Note".into(),
        sections: Vec::new(),
    };
    assert!(
        task_file_links(&group, dir.path(), &[link])
            .unwrap_err()
            .contains("home changed")
    );
    assert_eq!(std::fs::read_to_string(file).unwrap(), changed);
}

#[cfg(test)]
#[test]
fn r14_move_receipt_leaves_a_new_tab_at_the_reused_source_name() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("source.md");
    let to = dir.path().join("destination.md");
    std::fs::write(&from, "# A replacement at the old name").unwrap();
    std::fs::write(&to, "# What was moved").unwrap();
    let mut a = super::files_tests::app();
    let current = super::files_tests::open_now(&mut a, &from);
    let result = FileTaskWritten {
        rows: Vec::new(),
        first: None,
        moved: vec![(from.clone(), to)],
        reload: Vec::new(),
        read: None,
        message: "Moved".into(),
        recorded: true,
    };
    // No tab was on the original at submission. A new tab opened the reused name.
    a.file_task_written(
        0,
        &from,
        a.library_read_revision,
        false,
        &HashSet::new(),
        Ok(result),
    );
    assert_eq!(a.docs.tabs[current].path.as_ref(), Some(&from));
}
