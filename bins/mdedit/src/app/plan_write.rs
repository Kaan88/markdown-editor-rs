//! What "Write the notes" does: the plan becomes files, through the order of 4.3, and the
//! record and undo of 4.4 and 4.5. Every write to a library file goes through the window's own
//! gate ([`App::library_attempt`]): it refuses a file that is open with unsaved changes, reads it
//! again, checks the new text and writes it at once.
//!
//! Nothing here can overwrite, move or rename a file: the notes and the pictures are created by
//! `mdedit_core::runs`, which never replaces a name that is taken, and the source document is
//! read and never touched.

use super::disk_scan::ReadLane;
use super::library_write::{Wrote, file_stem_for, note_stem_for};
use super::*;
use crate::commands::strings;
use crate::library_pane::{RowId, key_of};
use crate::plan_ui::PlanScreen;
use crate::replace_ui::Outcome;
use crate::ui::PaneFace;
use mdedit_core::runs::{self, Gate, Group, LinkRemoval, NewNote, NewPicture, Request};
use mdshared_app::files::create_new;
use mdshared_app::library;
use mdshared_app::paths::same_path;

/// The window's half of [`runs::Gate`]: the same library writer every other command uses.
pub(super) struct PlanGate<'a> {
    app: &'a mut App,
    library: PathBuf,
    pub(super) links_written: usize,
    pub(super) after_links: Option<&'a mut dyn FnMut() -> Result<(), String>>,
}

impl<'a> PlanGate<'a> {
    pub(super) fn new(app: &'a mut App, library: PathBuf) -> Self {
        Self {
            app,
            library,
            links_written: 0,
            after_links: None,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Tests only: step 6's write is refused, as a race in the field would refuse it. Nothing on
    /// disk can refuse the links into a group file the run made a moment before without refusing
    /// the making of it too (review of the audit 4 fixes, T4).
    pub(super) static REFUSE_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test may interrupt the record write after a real library write succeeded.
    pub(super) static AFTER_LINKS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

impl Gate for PlanGate<'_> {
    fn add_links(&mut self, file: &Path, links: &[mdedit_core::runs::Link]) -> Result<(), String> {
        self.add_links_read(file, links).map(|_| ())
    }

    /// The add, and the text it read and the text it wrote: the record keeps that text, so
    /// undo gives the library file back byte for byte, a last line with no line break included
    /// (toolkit #371, the review of #369, finding 8).
    fn add_links_read(
        &mut self,
        file: &Path,
        links: &[mdedit_core::runs::Link],
    ) -> Result<Option<runs::LinksAdded>, String> {
        self.app.library_file_free(file)?;
        let seen = add_links_on_disk(file, links, &self.library, None)?;
        self.app.library_changed();
        self.links_written = links.len();
        if let Some(after) = self.after_links.as_mut() {
            after()?;
        }
        #[cfg(test)]
        if let Some(after) = AFTER_LINKS.with(|slot| slot.take()) {
            after();
        }
        Ok(seen)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        let base = self.library.clone();
        match self.app.library_attempt_at(
            file,
            &base,
            |text| runs::with_removals(text, links, headings, &base),
            |old, new| runs::check_links_removed(old, new, links, &base),
        ) {
            Wrote::Done => Ok(()),
            // Nothing to take out is not success: the notes of those lines stay, and the run
            // says it is not undone.
            Wrote::Nothing => Err("none of the run's lines is in it any more".to_string()),
            Wrote::Refused(why) => Err(why),
        }
    }

    /// The window opts in: while the file still holds what the run's links left, undo gives it
    /// back byte for byte, its blank lines, line ends and last line as they were; otherwise
    /// the lines are taken out as `remove_links` does (review of the audit 4 fixes, S3). The
    /// same writer, refusal and check as every other library write.
    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &runs::Added,
    ) -> Result<(), String> {
        let base = self.library.clone();
        match self.app.library_attempt_at(
            file,
            &base,
            |text| runs::with_removals_added(text, links, headings, &base, added),
            |old, new| runs::check_links_removed(old, new, links, &base),
        ) {
            Wrote::Done => Ok(()),
            Wrote::Nothing => Err("none of the run's lines is in it any more".to_string()),
            Wrote::Refused(why) => Err(why),
        }
    }

    fn remove_links_verified(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &runs::Added,
    ) -> Result<(), String> {
        let base = self.library.clone();
        match self.app.library_attempt_at(
            file,
            &base,
            |text| {
                verified_link_removal(text, links, headings, &base, added)
            },
            |old, new| runs::check_links_removed(old, new, links, &base),
        ) {
            Wrote::Done => Ok(()),
            Wrote::Nothing => Err("The library file no longer matches the run's link receipt. Remove the run's lines by hand and try Undo again.".into()),
            Wrote::Refused(why) => Err(why),
        }
    }
}

pub(super) fn add_links_on_disk(
    file: &Path,
    links: &[runs::Link],
    base: &Path,
    approved_group: Option<&Group>,
) -> Result<Option<runs::LinksAdded>, String> {
    #[cfg(test)]
    if REFUSE_LINKS.with(|flag| flag.get()) {
        return Err("a test refused the write".into());
    }
    let mut seen = None;
    let mut refusal = None;
    let written = super::library_write::library_attempt_on_disk(
        file,
        base,
        |text| {
            let before = library::parse(text, base);
            if let Some(group) = approved_group
                && let Err(why) = check_split_home(group, base, &before)
            {
                refusal = Some(why);
                return None;
            }
            if before.entries.len().saturating_add(links.len()) > library::MAX_ENTRIES {
                refusal = Some(format!(
                    "the group would have more than {} notes",
                    library::MAX_ENTRIES
                ));
                return None;
            }
            let after = runs::with_links_added(text, links);
            seen = Some(runs::LinksAdded {
                before: text.to_owned(),
                after: after.clone(),
            });
            Some(after)
        },
        |old, new| runs::check_links_added(old, new, links, base),
        || Ok(()),
    );
    match written {
        Wrote::Done => Ok(seen),
        Wrote::Nothing => Err(refusal.unwrap_or_else(|| "the file was not changed".into())),
        Wrote::Refused(why) => Err(why),
    }
}

fn verified_link_removal(
    text: &str,
    links: &[LinkRemoval],
    headings: &[Vec<String>],
    base: &Path,
    added: &runs::Added,
) -> Option<String> {
    // The pinned verifier strips a BOM too. Here a leading FEFF already belongs to the body.
    if text.starts_with('\u{FEFF}') {
        return None;
    }
    runs::with_removals_verified(text, links, headings, base, added)
}

pub(super) struct SplitGate<'a> {
    pub(super) library: &'a Path,
    pub(super) approved_group: Option<&'a Group>,
    pub(super) unsaved: &'a [PathBuf],
}

impl Gate for SplitGate<'_> {
    fn add_links(&mut self, file: &Path, links: &[runs::Link]) -> Result<(), String> {
        self.add_links_read(file, links).map(|_| ())
    }

    fn add_links_read(
        &mut self,
        file: &Path,
        links: &[runs::Link],
    ) -> Result<Option<runs::LinksAdded>, String> {
        if self.unsaved.iter().any(|path| same_path(path, file)) {
            return Err(strings::library_unsaved(&shown(file)));
        }
        add_links_on_disk(file, links, self.library, self.approved_group)
    }

    fn remove_links(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
    ) -> Result<(), String> {
        self.remove(
            file,
            links,
            |text| runs::with_removals(text, links, headings, self.library),
            "none of the run's lines is in it any more",
        )
    }

    fn remove_links_added(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &runs::Added,
    ) -> Result<(), String> {
        self.remove(
            file,
            links,
            |text| runs::with_removals_added(text, links, headings, self.library, added),
            "none of the run's lines is in it any more",
        )
    }

    fn remove_links_verified(
        &mut self,
        file: &Path,
        links: &[LinkRemoval],
        headings: &[Vec<String>],
        added: &runs::Added,
    ) -> Result<(), String> {
        self.remove(file, links, |text| {
            verified_link_removal(text, links, headings, self.library, added)
        }, "The library file no longer matches the run's link receipt. Remove the run's lines by hand and try Undo again.")
    }
}

impl SplitGate<'_> {
    fn remove(
        &self,
        file: &Path,
        links: &[LinkRemoval],
        change: impl FnOnce(&str) -> Option<String>,
        unchanged: &str,
    ) -> Result<(), String> {
        if self.unsaved.iter().any(|path| same_path(path, file)) {
            return Err(strings::library_unsaved(&shown(file)));
        }
        match super::library_write::library_attempt_on_disk(
            file,
            self.library,
            change,
            |old, new| runs::check_links_removed(old, new, links, self.library),
            || Ok(()),
        ) {
            Wrote::Done => Ok(()),
            Wrote::Nothing => Err(unchanged.into()),
            Wrote::Refused(why) => Err(why),
        }
    }
}

pub(super) struct WrittenSplit {
    request: Request,
    pub(super) report: runs::Report,
    first_verified: Option<PathBuf>,
    open_note: Option<Result<(PathBuf, mdedit_core::load::Loaded), String>>,
    read: Option<crate::library_pane::LibraryRead>,
    pub(super) recycled: Option<Result<Vec<String>, String>>,
    log_warning: Option<String>,
}

pub(super) enum SplitWork {
    Written(Box<(Result<WrittenSplit, String>, u64)>),
    Finished(Box<FinishedRun>),
    Undone(Box<FinishedUndo>),
    RecoveryCleared(Result<Box<crate::ui::RunsDialog>, String>),
    ListingEdited(super::disk_scan::WindowWrite),
    Filed(
        Box<(
            Box<crate::parts_ui::Review>,
            Result<super::parts_review::WrittenParts, String>,
        )>,
    ),
}

pub(super) struct FinishedRun {
    path: PathBuf,
    library: PathBuf,
    report: runs::FinishReport,
    recovery: Option<crate::ui::UndoRecoveryApproval>,
    read: Option<crate::library_pane::LibraryRead>,
    list: Option<crate::ui::RunsDialog>,
    revision: u64,
}

pub(super) struct PreparedUndo {
    origin: super::disk_scan::WindowOrigin,
    path: PathBuf,
    library: PathBuf,
    dialog: Option<DialogKind>,
    question: UndoQuestion,
}

pub(super) struct FinishedUndo {
    path: PathBuf,
    library: PathBuf,
    result: UndoResult,
}

enum UndoResult {
    Changed,
    Unreadable,
    NeedsConsent(UndoQuestion),
    Recovery(Box<crate::ui::UndoRecoveryApproval>),
    Undone(Box<CompletedUndo>),
}

struct CompletedUndo {
    parts: bool,
    report: runs::UndoReport,
    read: Option<crate::library_pane::LibraryRead>,
    list: Option<crate::ui::RunsDialog>,
    revision: u64,
    reload: Vec<PathBuf>,
}

pub(super) enum UndoQuestion {
    Refused(String),
    Recovery(Box<crate::ui::UndoRecoveryApproval>),
    Move(Box<runs::Record>),
    Ready(Box<crate::ui::UndoApproval>, usize, bool, Vec<PathBuf>),
}

fn read_run(path: &Path, library: &Path) -> Option<(runs::Record, crate::ui::RunRevision)> {
    let revision = super::split_write::record_bytes(path).ok()?;
    let record = runs::load(path, library)?;
    Some((record, revision))
}

fn read_runs(library: &Path) -> crate::ui::RunsDialog {
    read_runs_cancellable(library, &Default::default())
}

fn read_runs_cancellable(
    library: &Path,
    stop: &std::sync::atomic::AtomicBool,
) -> crate::ui::RunsDialog {
    let (list, mut unread) = runs::list_all(library);
    unread.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| a.path.cmp(&b.path)));
    let marks = list
        .iter()
        .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
        .filter_map(|run| {
            crate::run_standing::of(&run.record, library).map(|mark| (run.path.clone(), mark))
        })
        .collect();
    crate::ui::RunsDialog {
        library: Some(library.to_owned()),
        list,
        unread,
        marks,
        ..Default::default()
    }
}

fn finish_run(
    path: PathBuf,
    library: PathBuf,
    expected: Option<runs::Record>,
    unsaved: &[PathBuf],
    read_list: bool,
    revision: u64,
) -> FinishedRun {
    let mut report = runs::FinishReport::default();
    let read = if let Some((record, before)) = read_run(&path, &library) {
        if expected.is_some_and(|asked| {
            record != asked && record.to_json(&library) != asked.to_json(&library)
        }) || !super::split_write::record_bytes(&path).is_ok_and(|now| now == before)
        {
            report.error = Some("The run record changed. Open AI runs again.".into());
            None
        } else {
            let mut gate = SplitGate {
                library: &library,
                approved_group: (record.kind == runs::Kind::Split).then_some(&record.group),
                unsaved,
            };
            report = runs::finish(&path, &record, &library, &mut gate);
            crate::library_pane::read_library_for_commit(&library)
        }
    } else {
        report.error = Some("The record of that run cannot be read.".into());
        None
    };
    let recovery = report
        .recovery
        .take()
        .map(|r| recovery_approval(&path, Some(&library), r));
    let list = (read_list && recovery.is_none()).then(|| read_runs(&library));
    FinishedRun {
        path,
        library,
        report,
        recovery,
        read,
        list,
        revision,
    }
}

fn prepare_undo(
    path: &Path,
    library: &Path,
    bin: &dyn crate::recycle::RecycleBin,
    unsaved: &[PathBuf],
    stop: &std::sync::atomic::AtomicBool,
) -> UndoQuestion {
    let cancelled = || super::disk_scan::cancelled(stop).is_err();
    let stopped = || UndoQuestion::Refused("Undo check cancelled.".into());
    let Some((record, revision)) = read_run(path, library) else {
        return UndoQuestion::Refused(
            "Undo stopped because the record of that run cannot be read.".into(),
        );
    };
    if cancelled() {
        return stopped();
    }
    if let Some(recovery) = pending_undo_recovery(path) {
        return UndoQuestion::Recovery(Box::new(recovery_approval(path, Some(library), recovery)));
    }
    if record.kind == runs::Kind::Move {
        return UndoQuestion::Move(Box::new(record));
    }
    let mut plan = runs::prepare(&record, library);
    if cancelled() {
        return stopped();
    }
    if record.kind == runs::Kind::Parts && plan.refusal.is_none() {
        plan.refusal = undo_unsaved(&record, &plan, unsaved);
    }
    let mut permanent = Vec::new();
    let mut recycled = 0;
    if plan.refusal.is_none() {
        for file in removals(&plan) {
            if cancelled() {
                return stopped();
            }
            match bin.bin_refusal(&file) {
                None => recycled += 1,
                Some(crate::platform::BinRefusal::NoBin) => permanent.push(file),
                _ => {}
            }
        }
    }
    let gone = if record.kind == runs::Kind::Parts {
        parts_undo_gone(&record, &plan, stop)
    } else {
        Vec::new()
    };
    if cancelled() {
        return stopped();
    }
    if !super::split_write::record_bytes(path).is_ok_and(|now| now == revision) {
        return UndoQuestion::Refused(
            "The run record changed while checking Undo. Open the question again.".into(),
        );
    }
    let revision = (record.kind == runs::Kind::Split).then_some(revision);
    UndoQuestion::Ready(
        Box::new(crate::ui::UndoApproval {
            run: path.to_owned(),
            record,
            plan,
            permanent,
            revision,
        }),
        recycled,
        bin.can_open(),
        gone,
    )
}

fn undo_needs_consent(
    approval: &crate::ui::UndoApproval,
    bin: &dyn crate::recycle::RecycleBin,
) -> bool {
    removals(&approval.plan).iter().any(|p| {
        bin.bin_refusal(p) == Some(crate::platform::BinRefusal::NoBin)
            && !approval.permanent.iter().any(|a| same_path(a, p))
    })
}

fn undo_split(
    path: PathBuf,
    library: PathBuf,
    approval: crate::ui::UndoApproval,
    open: &(Vec<PathBuf>, Vec<PathBuf>),
    bin: &mut dyn crate::recycle::RecycleBin,
    read_list: bool,
    revision: u64,
) -> FinishedUndo {
    let (unsaved, tabs) = open;
    let parts = approval.record.kind == runs::Kind::Parts;
    let result = if approval.revision.is_none() && read_run(&path, &library).is_none() {
        UndoResult::Unreadable
    } else if undo_needs_consent(&approval, bin) {
        UndoResult::NeedsConsent(prepare_undo(
            &path,
            &library,
            bin,
            unsaved,
            &Default::default(),
        ))
    } else if approval.revision.as_ref().is_some_and(|expected| {
        !super::split_write::record_bytes(&path).is_ok_and(|current| &current == expected)
    }) {
        UndoResult::Changed
    } else {
        let mut gate = SplitGate {
            library: &library,
            approved_group: None,
            unsaved,
        };
        let mut report = if let Some(why) = undo_unsaved(&approval.record, &approval.plan, unsaved)
        {
            runs::UndoReport {
                refusal: Some(why),
                ..Default::default()
            }
        } else {
            runs::undo_with_approved(
                &path,
                &approval.record,
                &library,
                &mut gate,
                &mut super::split_write::OwnedNotes {
                    record: &approval.record,
                    bin: crate::recycle::SparingUnsaved {
                        unsaved,
                        bin: &mut crate::recycle::ForUndo::with_approval(bin, &approval.permanent),
                    },
                },
                &approval.plan,
            )
        };
        if let Some(recovery) = report.recovery.take() {
            let recovery = recovery_approval(&path, Some(&library), recovery);
            return FinishedUndo {
                path,
                library,
                result: UndoResult::Recovery(Box::new(recovery)),
            };
        }
        let changed = report.removed_links > 0
            || !report.removed_notes.is_empty()
            || !report.removed_pictures.is_empty()
            || report.group_removed;
        let read = changed
            .then(|| crate::library_pane::read_library_for_commit(&library))
            .flatten();
        let list = (read_list && !parts && undo_complete(&report)).then(|| read_runs(&library));
        let reload = super::parts_review::parts_reload_paths(&report.restored, tabs);
        UndoResult::Undone(Box::new(CompletedUndo {
            parts,
            reload,
            report,
            read,
            list,
            revision,
        }))
    };
    FinishedUndo {
        path,
        library,
        result,
    }
}

fn undo_complete(report: &runs::UndoReport) -> bool {
    report.recovery.is_none()
        && report.refusal.is_none()
        && report.failures.is_empty()
        && report.bin_failures.is_empty()
        && report.mark_error.is_none()
}

const PARENT_SYNC_MARKER: &str = ".mdedit-split-parent-sync";
const PARENT_SYNC_CONTENTS: &[u8] = b"mdedit Split parent flush pending\n";

fn split_sync_marker(dir: &Path) -> std::io::Result<Option<crate::docs::FileIdentity>> {
    let marker = dir.join(PARENT_SYNC_MARKER);
    match crate::library_pane::open_regular_own(&marker) {
        Ok((file, meta)) => {
            let bytes =
                crate::library_pane::read_open_regular(&file, &meta, PARENT_SYNC_CONTENTS.len())?;
            if bytes != PARENT_SYNC_CONTENTS {
                return Err(std::io::Error::other(format!(
                    "Unrecognized Split sync marker at {}",
                    marker.display()
                )));
            }
            crate::docs::file_identity(&file).map(Some)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn retry_split_sync(dir: &Path) -> std::io::Result<()> {
    let Some(marker_id) = split_sync_marker(dir)? else {
        return Ok(());
    };
    let dir_id = super::split_write::directory_identity(dir)?;
    if let Some(parent) = dir.parent() {
        super::split_write::sync_dir(&parent.canonicalize()?)?;
    }
    if super::split_write::directory_identity(dir)? != dir_id
        || split_sync_marker(dir)? != Some(marker_id)
    {
        return Err(std::io::Error::other(format!(
            "The folder or Split sync marker changed at {}",
            dir.display()
        )));
    }
    std::fs::remove_file(dir.join(PARENT_SYNC_MARKER))
}

/// Publish a new directory with a durable witness inside it. A restart can
/// discover the witness even if the directory's entry was never flushed.
pub(super) fn make_split_library(root: &Path) -> std::io::Result<()> {
    let mut missing = Vec::new();
    // A marker can be on the first existing ancestor if its creation failed
    // before the rest of the requested path could be made.
    let mut existing = root;
    for dir in root.ancestors() {
        match dir.symlink_metadata() {
            Ok(_) => {
                existing = dir;
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(dir),
            Err(error) => return Err(error),
        }
    }
    for dir in existing.ancestors().collect::<Vec<_>>().into_iter().rev() {
        retry_split_sync(dir)?;
    }
    for dir in missing.into_iter().rev() {
        let Some(parent) = dir.parent() else {
            return Err(std::io::Error::other("The library folder has no parent"));
        };
        let stage = tempfile::Builder::new()
            .prefix(".mdedit-split-dir-")
            .tempdir_in(parent)?
            .keep();
        let marker = stage.join(PARENT_SYNC_MARKER);
        let publish = (|| {
            create_new(&marker, PARENT_SYNC_CONTENTS)?;
            super::split_write::sync_dir(&stage.canonicalize()?)?;
            let expected = super::split_write::directory_identity(&stage)?;
            crate::docs::move_no_replace(&stage, dir)?;
            Ok::<_, std::io::Error>(expected)
        })();
        let expected = publish.map_err(|error| {
            std::io::Error::other(format!(
                "{error}. The staged folder was kept at {}",
                stage.display()
            ))
        })?;
        if let Err(error) = retry_split_sync(dir) {
            // If our witness is alone, roll back the name. Keep the witness
            // throughout the rollback in case either rename is lost on restart.
            let alone = std::fs::read_dir(dir).is_ok_and(|mut entries| {
                entries.next().is_some_and(|entry| {
                    entry.is_ok_and(|entry| entry.file_name() == PARENT_SYNC_MARKER)
                }) && entries.next().is_none()
            });
            let kept = if alone
                && super::split_write::directory_identity(dir).is_ok_and(|id| id == expected)
                && crate::docs::move_no_replace(dir, &stage).is_ok()
            {
                &stage
            } else {
                dir
            };
            return Err(std::io::Error::other(format!(
                "{error}. The folder was kept at {}",
                kept.display()
            )));
        }
    }
    Ok(())
}

pub(super) fn split_on_disk(
    mut request: Request,
    source: crate::plan_ui::Source,
    rest: Option<String>,
    bin: Option<&mut (dyn crate::recycle::RecycleBin + 'static)>,
    open: Option<mdedit_core::load::LoadOptions>,
) -> Result<WrittenSplit, String> {
    let result = (|| {
        plan_check_on_disk(&source, &mut request, rest)?;
        let group_created = request.group.created;
        if !group_created {
            make_split_library(&request.library).map_err(|e| e.to_string())?;
        }
        if group_created {
            let text = new_group_text(&request)?;
            make_split_library(&request.library)
                .map_err(|e| format!("{} could not be made: {e}", request.library.display()))?;
            create_new(&request.group.file, text.as_bytes())
                .map_err(|e| format!("{} could not be made: {e}", shown(&request.group.file)))?;
            request.group.created = false;
        }
        let mut gate = SplitGate {
            library: &request.library,
            approved_group: Some(&request.group),
            unsaved: &[],
        };
        let mut openable = Vec::new();
        let mut report =
            super::split_write::write(&request, &source, group_created, &mut gate, &mut openable);
        if let Some(why) = &report.start_error {
            let why = why.strip_prefix("The run could not start: ").unwrap_or(why);
            return Err(if group_created {
                format!(
                    "{why} The group file was kept at {}.",
                    request.group.file.display()
                )
            } else {
                why.to_owned()
            });
        }
        #[cfg(test)]
        super::split_write::BEFORE_RECYCLE.with(|hook| {
            if let Some(hook) = hook.take() {
                hook();
            }
        });
        let binned = bin.map(|bin| {
            super::split_write::recycle_source(&mut report, &request, bin, &mut openable)
        });
        let log_warning = report.record_path.as_deref().and_then(|path| {
            let record = report.record.as_ref()?;
            let state = if record.source.recycled {
                "recycled"
            } else {
                record.state.as_str()
            };
            super::split_write::note_done(path, state).err().map(|e| {
                format!(
                    "Could not append to the Split activity log at {} ({e}).",
                    path.with_extension("done").display()
                )
            })
        });
        let read = crate::library_pane::read_library_for_commit(&request.library);
        let verified = |path: &Path| openable.iter().find(|note| note.path == path);
        let auto_open = open.and_then(|opts| {
            report
                .notes_written
                .iter()
                .find_map(|path| verified(path))
                .map(|note| (&note.path, note.load(&opts)))
        });
        let open_note = auto_open.map(|(_, result)| result);
        let first_verified = if open_note.as_ref().is_some_and(Result::is_err) {
            None
        } else {
            report
                .notes_written
                .iter()
                .chain(&report.notes_present)
                .find(|path| verified(path).is_some())
                .cloned()
        };
        let recycled = binned.map(|result| {
            result.map(|()| {
                read.as_ref().map_or_else(Vec::new, |read| {
                    read.library
                        .groups
                        .iter()
                        .filter(|group| {
                            group
                                .entries
                                .iter()
                                .any(|entry| same_path(&entry.path, &request.source))
                        })
                        .map(|group| group.name.clone())
                        .collect()
                })
            })
        });
        Ok(WrittenSplit {
            request,
            report,
            first_verified,
            open_note,
            read,
            recycled,
            log_warning,
        })
    })();
    result.map_err(|why: String| format!("The run could not start: {why}"))
}

pub(super) fn split_open_skipped(outcome: &mut Outcome, why: String) {
    outcome.rows.insert(
        0,
        crate::replace_ui::OutRow::Skipped {
            name: "Open first note".into(),
            why,
        },
    );
}

pub(super) fn split_log_skipped(outcome: &mut Outcome, why: String) {
    outcome.rows.push(crate::replace_ui::OutRow::Skipped {
        name: "Split activity log".into(),
        why,
    });
}

const SPLIT_WRITING: &str = "Writing the notes…";

pub(super) fn split_writing(screen: &mut PlanScreen) {
    screen.blocked = Some(SPLIT_WRITING.into());
    screen.tick += 1;
}

impl App {
    /// "Write the notes": the plan is written, the card closes, the report takes the results
    /// panel and the Notes pane opens on the first new note. Everything that could be refused is
    /// checked first, and the group's file is made before the notes (D2).
    pub(super) fn plan_write(&mut self) {
        if self.disk_busy() {
            return;
        }
        let Some(screen) = self.plan.as_ref() else {
            return;
        };
        if !self.split_runs_inline() {
            if self.split_edit.as_ref() != Some(&super::plan::PlanEdit::of(screen)) {
                self.check_split_preview(super::plan::Relink::KeepTicks);
                return;
            }
            if screen.blocked.is_some() {
                return;
            }
        }
        let (request, rest) = match plan_request(screen).and_then(|(request, rest)| {
            self.library_file_free(&request.group.file)?;
            self.library_file_free(&request.source)?;
            Ok((request, rest))
        }) {
            Ok(request) => request,
            Err(why) => {
                self.docs
                    .fail_toast(&format!("The run could not start: {why}"));
                self.redraw();
                return;
            }
        };
        let source = screen.source.clone();
        let open = (self.docs.prefs.ai_after_run != mdedit_core::prefs::AfterRun::Nothing
            && !(self.task_plan.is_some()
                && self.task_parked.as_ref().is_some_and(|t| t.split_opened)))
        .then(|| self.docs.load_options());
        let recycle = screen.recycle_on();
        if self.ai.split.is_some() {
            self.ai.cancel_split();
            self.docs.ai_status = None;
        }
        // Most window tests use synchronous fixture input and thread-local fault hooks.
        // The worker path has its own test with an asynchronous completion.
        #[cfg(test)]
        if !self.split_background_in_test {
            let revision = self.library_read_revision;
            let bin = recycle.then_some(&mut *self.recycle);
            let result = split_on_disk(request, source, rest, bin, open);
            self.split_written(result, revision, true);
            return;
        }
        let revision = self.library_read_revision;
        if self.start_split_work(move || {
            #[cfg(not(test))]
            let mut bin = crate::recycle::SystemBin;
            #[cfg(test)]
            let mut bin = crate::recycle::NoBin;
            SplitWork::Written(Box::new((
                split_on_disk(
                    request,
                    source,
                    rest,
                    recycle.then_some(&mut bin as &mut dyn crate::recycle::RecycleBin),
                    open,
                ),
                revision,
            )))
        }) && let Some(screen) = self.plan.as_mut()
        {
            split_writing(screen);
        }
        self.redraw();
    }

    pub(super) fn start_split_work(
        &mut self,
        work: impl FnOnce() -> SplitWork + Send + 'static,
    ) -> bool {
        self.dismiss_undo_check();
        self.split_write_origin = Some(super::disk_scan::WindowOrigin::of(
            self,
            ReadLane::WorkflowWrite,
        ));
        let wake = self.docs.waker();
        match self.split_worker.start(
            "write-split",
            move || wake(Wake::SplitWritten),
            move |_| work(),
        ) {
            Ok(job) => {
                self.split_job = Some(job);
                true
            }
            Err(e) => {
                self.docs
                    .fail_toast(&format!("The run could not start: {e}"));
                false
            }
        }
    }

    pub(super) fn split_take_written(&mut self) {
        if let Some(result) = self
            .split_job
            .as_ref()
            .and_then(super::disk_scan::Scan::take)
        {
            self.split_job = None;
            let present = self
                .split_write_origin
                .take()
                .is_none_or(|origin| origin.current(self, ReadLane::WorkflowWrite));
            match result {
                SplitWork::Written(written) => {
                    let (result, revision) = *written;
                    self.split_written(result, revision, present);
                }
                SplitWork::Finished(finished) => self.run_finished(*finished, present),
                SplitWork::Undone(undone) => {
                    self.run_split_undone(*undone, present);
                }
                SplitWork::RecoveryCleared(result) => self.recovery_cleared(result, present),
                SplitWork::Filed(result) => self.parts_written(*result, present),
                SplitWork::ListingEdited(deliver) => deliver(self, present),
            }
            self.resume_disk_exit();
        }
    }

    pub(super) fn split_written(
        &mut self,
        result: Result<WrittenSplit, String>,
        revision: u64,
        present: bool,
    ) {
        let WrittenSplit {
            request,
            report,
            first_verified,
            open_note,
            read,
            recycled,
            log_warning,
        } = match result {
            Ok(written) => written,
            Err(why) => {
                if let Some(screen) = self.plan.as_mut()
                    && screen.blocked.as_deref() == Some(SPLIT_WRITING)
                {
                    screen.blocked = None;
                    screen.blocked_for = None;
                    screen.tick += 1;
                }
                // A group can have been created before the run record failed.
                self.library_after_disk_change(None, revision);
                self.workflow_refresh_tabs();
                self.docs.fail_toast(&why);
                self.redraw();
                return;
            }
        };
        let had_plan = self.plan.take().is_some();
        let present = present && had_plan;
        let library = request.library.clone();
        self.plan_parked = None;
        self.plan_clear_cache();
        let complete = report.closed
            && report.close_error.is_none()
            && report.group_failure.is_none()
            && report.folder_failures.is_empty()
            && report.note_failures.is_empty()
            && report.check_failures.is_empty()
            && report.link_failures.is_empty()
            && report.notes() == request.notes.len()
            && report.linked.contains(&request.group.file);
        let link_failure = report
            .link_failures
            .first()
            .or(report.group_failure.as_ref());
        if let Some(failure) = link_failure {
            let name = failure
                .path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // The two ways on are in "AI runs…": Finish writes the links, Undo takes the notes
            // out (audit 3 C4, audit 4 F3).
            self.docs.fail_toast(&format!(
                "The notes are written, but {name} could not be updated: {}. {}",
                failure.why,
                strings::LINKS_PENDING_NEXT
            ));
        } else if let Some(Err(why)) = &recycled {
            self.docs.fail_toast(&format!(
                "The notes are written. {} could not be put in the Recycle Bin: {why}. It is where it was.",
                shown(&request.source)
            ));
        }
        self.library_after_disk_change(read.filter(|_| present), revision);
        let mut outcome = Outcome::run(&report, &library);
        if let Some(warning) = log_warning {
            split_log_skipped(&mut outcome, warning);
        }
        if let Some(result) = recycled {
            let listed = result.as_deref().unwrap_or_default();
            outcome.recycled(
                &request.source,
                &result.as_ref().map(|_| ()).map_err(|why| why.clone()),
                listed,
            );
        }
        if present && let Some(first) = first_verified {
            self.open_note_row(&request, &first);
        }
        let mut open_warning = None;
        if present
            && let Some(result) = open_note
            && self.docs.prefs.ai_after_run != mdedit_core::prefs::AfterRun::Nothing
        {
            match result {
                Ok((path, loaded)) => {
                    let dark = self.dark();
                    if self
                        .docs
                        .open_split_note(path.clone(), loaded, self.service.as_ref(), dark)
                    {
                        self.library_opened_known_path(&path);
                        self.caret_reset();
                        if self.task_plan.is_some()
                            && let Some(task) = self.task_parked.as_mut()
                        {
                            task.split_opened = true;
                        }
                    } else {
                        open_warning = Some(format!(
                            "Split did not open {}. Its tab has other work.",
                            path.display()
                        ));
                    }
                }
                Err(why) => open_warning = Some(why),
            }
        }
        if let Some(why) = open_warning {
            self.docs.fail_toast(&why);
            split_open_skipped(&mut outcome, why);
        }
        self.deliver_workflow_outcome(outcome, present);
        // Starting the next preview must see this run's accepted library and tab state.
        self.task_plan_complete(complete, present);
        self.redraw();
    }
}

/// The request a plan makes: every ticked note and the rest, at the names the screen worked out.
fn plan_request(screen: &PlanScreen) -> Result<(Request, Option<String>), String> {
    let source = screen
        .source
        .path
        .clone()
        .ok_or_else(|| "this is a demonstration of the plan screen.".to_string())?;
    let root = screen.root().to_path_buf();
    let home = screen.dest.home.clone();
    let (file, created) = if screen.dest.is_new {
        let stem = match file_stem_for(&screen.dest.name) {
            Some(stem) => stem,
            None => return Err("the group has no name.".to_string()),
        };
        (root.join(format!("{stem}.md")), true)
    } else {
        (screen.dest.file.clone(), false)
    };
    let mut notes = Vec::new();
    let mut rest_stem = None;
    for (i, note) in screen.plan.notes().iter().enumerate() {
        if !note.ticked() {
            continue;
        }
        let Some(target) = screen.targets.get(i) else {
            continue;
        };
        let text = screen.plan.note_text(i);
        notes.push(NewNote {
            path: target.path.clone(),
            from_source: text.clone(),
            text,
            title: note.title().to_string(),
            link_path: PathBuf::new(),
            sections: note.sections().to_vec(),
            ranges: vec![(note.first_line(), note.last_line())],
            heading_shift: note.heading_shift(),
            title_added: note.title_added(),
            already: target.already,
        });
    }
    // The rest, when it is ticked: the document's own name, in the group's folder.
    if screen.plan.rest_ticked() && screen.rest.lines() > 0 {
        let title = screen.rest.title().to_string();
        let stem = match note_stem_for(&title) {
            Some(stem) => stem,
            None => return Err("the note of the rest has no name.".to_string()),
        };
        let folder = library::note_folder(&home, &[]);
        let text = screen.plan.rest_text();
        let path = folder.join(format!("{stem}.md"));
        rest_stem = Some(stem);
        notes.push(NewNote {
            path: path.clone(),
            from_source: text.clone(),
            text,
            title,
            link_path: PathBuf::new(),
            sections: Vec::new(),
            ranges: screen
                .rest
                .runs()
                .iter()
                .map(|r| (r.start.saturating_add(1), r.end))
                .collect(),
            heading_shift: 0,
            title_added: true,
            already: false,
        });
    }
    if notes.is_empty() {
        return Err("nothing is ticked.".to_string());
    }
    // The folders: the group's, then each note's, parents first.
    let mut folders: Vec<PathBuf> = notes
        .iter()
        .filter_map(|n| n.path.parent().map(Path::to_path_buf))
        .filter(|p| p.starts_with(&home) || p.starts_with(&root))
        .collect();
    if home.starts_with(&root) || home == root {
        folders.push(home.clone());
    }
    folders.sort_by_key(|f| f.components().count());
    folders.dedup();
    // A plan from a model records what it was asked and what was sent (4.4); a cut at headings
    // sent nothing.
    let (instruction, sent) = match &screen.ai_cut {
        Some(cut) => (
            cut.instruction.clone(),
            Some(mdedit_core::runs::Sent {
                connection: cut.connection.clone(),
                model: cut.model.clone(),
                bytes: cut.bytes,
                requests: cut.requests,
            }),
        ),
        None => (String::new(), None),
    };
    Ok((
        Request {
            library: root,
            source,
            instruction,
            sent,
            group: Group {
                name: screen.dest.name.clone(),
                file,
                created,
                home,
            },
            folders,
            notes,
            pictures: Vec::<NewPicture>::new(),
        },
        rest_stem,
    ))
}

fn resolve_rest(req: &mut Request, stem: Option<String>) -> Result<(), String> {
    if let Some(stem) = stem
        && let Some((rest, notes)) = req.notes.split_last_mut()
    {
        let folder = library::note_folder(&req.group.home, &[]);
        let taken: Vec<_> = notes.iter().map(|note| note.path.clone()).collect();
        let (path, already) = free_or_same(&folder, &stem, &rest.text, &taken)?;
        rest.path = path;
        rest.already = already;
    }
    Ok(())
}

/// Only the window can know whether a tab has unsaved changes.
pub(super) fn plan_blocked(app: &App, screen: &PlanScreen) -> Option<String> {
    if screen.totals.notes == 0 {
        return Some("nothing is ticked.".into());
    }
    let group = if screen.dest.is_new {
        let Some(stem) = file_stem_for(&screen.dest.name) else {
            return Some("the group has no name.".into());
        };
        screen.root().join(format!("{stem}.md"))
    } else {
        screen.dest.file.clone()
    };
    let source = screen.source.path.as_deref()?;
    let local = app
        .library_file_free(&group)
        .and_then(|()| app.library_file_free(source))
        .err();
    #[cfg(test)]
    if !app.split_background_in_test {
        return local.or_else(|| {
            plan_request(screen)
                .and_then(|(mut req, rest)| plan_check_on_disk(&screen.source, &mut req, rest))
                .err()
        });
    }
    local
}

pub(super) fn split_check_input(screen: &PlanScreen) -> Result<(Request, Option<String>), String> {
    plan_request(screen)
}

pub(super) fn plan_check_on_disk(
    source: &crate::plan_ui::Source,
    req: &mut Request,
    rest: Option<String>,
) -> Result<(), String> {
    resolve_rest(req, rest)?;
    for note in &mut req.notes {
        note.link_path = crate::library_pane::link_path(&req.library, &note.path);
    }
    plan_preflight_on_disk(source, req)
}

pub(super) fn check_split_home(
    group: &Group,
    library: &Path,
    parsed: &library::Parsed,
) -> Result<(), String> {
    let name = parsed.name.as_deref().unwrap_or_else(|| {
        group
            .file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
    });
    let canonical = mdshared_app::paths::canonical_or_absolute;
    let home = parsed
        .home
        .clone()
        .unwrap_or_else(|| library.join(library::folder_name(name)));
    if canonical(&home) != canonical(&group.home) {
        return Err(format!(
            "{} changed its home folder. Open the split plan again.",
            shown(&group.file)
        ));
    }
    Ok(())
}

fn plan_preflight_on_disk(source: &crate::plan_ui::Source, req: &Request) -> Result<(), String> {
    let library = &req.library;
    // A6: an empty or relative library root makes every path "inside" it. A plan never reaches
    // here without one, because it is refused where it opens.
    if library.as_os_str().is_empty() || !library.is_absolute() {
        return Err("there is no library folder to write the notes into.".to_string());
    }
    // A7: the group's folder must not be the library folder itself: its notes would be files the
    // reader takes for library files.
    if super::library_write::same_folder(&req.group.home, library) {
        return Err(format!(
            "{} is the library folder itself, so the notes would be library files. Choose another folder for the group.",
            shown(&req.group.home)
        ));
    }
    for note in &req.notes {
        if note
            .path
            .parent()
            .is_some_and(|p| super::library_write::same_folder(p, library))
        {
            return Err(format!(
                "{} would be a library file, not a note.",
                shown(&note.path)
            ));
        }
    }
    // The group's library file, as it reads now, or as it will read once made.
    let group_count = library_files(library)
        .map_err(|e| format!("the library could not be checked in full: {e}."))?;
    if group_count > library::MAX_FILES {
        return Err(split_group_limit(group_count - library::MAX_FILES));
    }
    let group_text = if req.group.created {
        if req.group.file.exists() {
            return Err(strings::plan_group_taken(&shown(&req.group.file)));
        }
        if group_count >= library::MAX_FILES {
            return Err(format!(
                "the library already holds its {} files.",
                library::MAX_FILES
            ));
        }
        let text = new_group_text(req)?;
        let read = library::parse(&text, library);
        if read.name.as_deref() != Some(req.group.name.trim()) || read.home.is_none() {
            return Err(format!(
                "{} would not read back as its notes.",
                shown(&req.group.file)
            ));
        }
        text
    } else {
        // Read as step 6's gate reads it (`library_text`): a byte order mark set aside, a file
        // that is not UTF-8 text refused. A read-only one is refused too, since the gate's
        // `files::replace` would refuse it after the notes are on disk (audit 4, RB3, F17).
        if std::fs::metadata(&req.group.file).is_ok_and(|m| m.permissions().readonly()) {
            return Err(format!(
                "{} is read-only, so its links could not be written.",
                shown(&req.group.file)
            ));
        }
        match super::library_write::library_text(&req.group.file) {
            Ok((text, _)) => text,
            Err(why) => {
                return Err(format!(
                    "{} could not be read: {why}",
                    shown(&req.group.file)
                ));
            }
        }
    };
    let parsed = library::parse(&group_text, library);
    if !req.group.created {
        check_split_home(&req.group, &req.library, &parsed)?;
    }
    // The library's own 2,000.
    if parsed.entries.len().saturating_add(req.notes.len()) > library::MAX_ENTRIES {
        return Err(format!(
            "the group would have more than {} notes.",
            library::MAX_ENTRIES
        ));
    }
    // No library file involved has unsaved changes, at the destination the plan names now (C2).
    for note in req.notes.iter().filter(|note| note.already) {
        super::split_write::verify(&note.path, &note.text).map_err(|why| {
            format!(
                "{} changed after the split was planned: {why}",
                note.path.display()
            )
        })?;
    }
    // The source is still the file the plan was made from (A8).
    // Read no further than the length the plan was made from: a longer file has changed.
    let most = usize::try_from(source.len).unwrap_or(usize::MAX);
    let bytes = match crate::library_pane::read_regular_bounded(&req.source, most) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => Vec::new(),
        Err(e) => return Err(format!("{} could not be read: {e}", shown(&req.source))),
    };
    if bytes.len() as u64 != source.len
        || !mdshared_app::update::sha256_hex(&bytes).eq_ignore_ascii_case(&source.sha256)
    {
        return Err(format!(
            "{} has changed since this plan was made. Save it, then split it again.",
            shown(&req.source)
        ));
    }
    // The dry run: the links exactly as step 6 would write them, against the file as it reads
    // now. C3 is refused here instead of after the notes are on disk.
    let links: Vec<runs::Link> = req.notes.iter().map(runs::Link::new).collect();
    let new = runs::with_links_added(&group_text, &links);
    if !runs::check_links_added(&parsed, &library::parse(&new, library), &links, library) {
        return Err(why_links_would_not_read_back(
            &links,
            &shown(&req.group.file),
        ));
    }
    // The group's folder, as the write will find it: a file where it should be.
    if req.group.home.exists() && !req.group.home.is_dir() {
        return Err(format!(
            "{} is a file, not a folder.",
            req.group.home.display()
        ));
    }
    Ok(())
}

pub(super) fn split_group_limit(omitted: usize) -> String {
    format!(
        "The library exceeds its {}-group limit by {omitted}. Move extra groups out of the library folder before splitting.",
        library::MAX_FILES
    )
}

/// The text a new group's library file is made from, the same one `runs` makes at step 6.
fn new_group_text(req: &Request) -> Result<String, String> {
    let name = req.group.name.trim();
    let home = written_home(&req.group.home, &req.library);
    library::set_group_home(&format!("# {name}\n"), &home)
        .ok_or_else(|| "the group has no name.".to_string())
}

/// A folder as a library file writes it: relative to the library when it is inside it, so the
/// library can be moved as a whole (`runs::written_home`).
fn written_home(home: &Path, library: &Path) -> PathBuf {
    match home.strip_prefix(library) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.to_path_buf(),
        _ => home.to_path_buf(),
    }
}

/// How many Markdown files are directly in the library folder: what `library::MAX_FILES` counts.
pub(super) fn library_files(dir: &Path) -> std::io::Result<usize> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut count = 0;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        {
            let kind = entry.file_type()?;
            if !kind.is_dir() && (!kind.is_symlink() || !std::fs::metadata(path)?.is_dir()) {
                count += 1;
            }
        }
    }
    Ok(count)
}

/// Why the links would not read back, in the words of the fault that is known: the dry run
/// cannot say more than that the file would not be its old notes plus the new ones.
fn why_links_would_not_read_back(links: &[runs::Link], file: &str) -> String {
    // C3: the shared reader takes a heading's closing '#' off, so `## C#` reads back as `C`.
    if links.iter().any(|l| {
        l.title.trim_end().ends_with('#') || l.sections.iter().any(|s| s.trim_end().ends_with('#'))
    }) {
        return format!(
            "{file} would not read back: a heading that ends in '#' loses its last '#' when the library is read."
        );
    }
    format!("{file} would not read back as its old notes plus the new ones.")
}

/// The name of a file as a person reads it: its own name, or its whole path when it has none.
fn shown(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A sentence of the card ("This drive has no Recycle Bin") as the middle of another one.
pub(super) fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn lock_undo_recovery(path: &Path) -> std::io::Result<std::fs::File> {
    use std::io::{Error, ErrorKind};
    let changed = || Error::other("the run record changed");
    let runs = std::fs::canonicalize(path.parent().ok_or_else(changed)?)?;
    let folder = runs.parent().ok_or_else(changed)?.join(".run-locks");
    match std::fs::create_dir(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists && folder.symlink_metadata()?.is_dir() => {}
        Err(e) => return Err(e),
    }
    let lock = folder
        .join(path.file_name().ok_or_else(changed)?)
        .with_extension("lock");
    if lock.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return Err(Error::other("the run lock is not a regular file"));
    }
    let mut options = std::fs::File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(lock)?;
    if !file.metadata()?.is_file() {
        return Err(Error::other("the run lock is not a regular file"));
    }
    file.try_lock().map_err(Error::from)?;
    Ok(file)
}

impl App {
    /// Opens the Notes pane on the group the report names, its cursor on the first note written.
    pub(super) fn open_notes_of(&mut self, report: &runs::Report, request: &Request) {
        if let Some(first) = report
            .notes_written
            .first()
            .or_else(|| report.notes_present.first())
        {
            self.open_note_row(request, first);
        }
    }

    fn open_note_row(&mut self, request: &Request, first: &Path) {
        self.ui.panes.files = true;
        self.ui.set_pane_face(PaneFace::Notes);
        let section = request
            .notes
            .iter()
            .find(|n| same_path(&n.path, first))
            .map(|n| n.sections.clone())
            .unwrap_or_default();
        self.ui.library.unfold_to(&request.group.file, &section);
        self.library_build();
        self.ui.library.follow(RowId::note(
            key_of(&request.group.file, &section),
            first.to_owned(),
        ));
    }
}

/// `stem.md` in `folder` when that name is free, or the one there with exactly these bytes
/// ("already there", 3.9); `stem 2.md` and on when the name is taken by other bytes.
pub(super) fn free_or_same(
    folder: &Path,
    stem: &str,
    text: &str,
    taken: &[PathBuf],
) -> Result<(PathBuf, bool), String> {
    for n in 1..=1_000 {
        let name = if n == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} {n}.md")
        };
        let path = folder.join(name);
        if taken.iter().any(|p| same_path(p, &path)) {
            continue;
        }
        // Read no further than the text it is compared with. Only a name with nothing at it
        // is free: one that cannot be read (a folder, a file with no access, one too large to
        // be this text) is taken, not written over (release review 1.8.0, a Low).
        match crate::library_pane::read_regular_own_path(&path, text.len()) {
            Ok(bytes) if bytes == text.as_bytes() => return Ok((path, true)),
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((path, false)),
            Err(_) => continue,
        }
    }
    Err("every name for the note of the rest is taken.".to_string())
}

// ---- undo, from the report and from "AI runs…" ------------------------------------------------

impl App {
    /// "AI runs…": the records read now, newest first, out of the one folder every run of this
    /// window is resolved against (A6).
    pub(super) fn open_runs(&mut self) {
        let Some(library) = self.library_dir() else {
            self.docs.set_toast(strings::LIBRARY_NO_FOLDER);
            return;
        };
        self.runs_generation = self.runs_generation.wrapping_add(1);
        let generation = self.runs_generation;
        self.ui.runs = Default::default();
        self.open_dialog(DialogKind::Runs);
        self.redraw();
        self.read_for_workflow(
            ReadLane::Runs,
            move |stop| read_runs_cancellable(&library, stop),
            move |app, list| {
                if app.runs_generation == generation
                    && app
                        .ui
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.kind == DialogKind::Runs)
                    && app.library_dir() == list.library
                {
                    app.show_runs(list);
                }
            },
        );
    }

    fn show_runs(&mut self, runs: crate::ui::RunsDialog) {
        self.runs_generation = self.runs_generation.wrapping_add(1);
        self.ui.runs = runs;
        self.open_dialog(DialogKind::Runs);
        self.redraw();
    }

    /// "Finish" on a run that stopped before its links were written.
    pub(super) fn run_finish(&mut self, path: PathBuf) {
        if self.disk_busy() {
            return;
        }
        let Some(library) = self.library_dir() else {
            return;
        };
        let listed = self
            .ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::Runs);
        let expected = self
            .ui
            .runs
            .list
            .iter()
            .find(|run| run.path == path)
            .map(|run| run.record.clone());
        let unsaved: Vec<_> = self
            .docs
            .tabs
            .iter()
            .filter(|doc| doc.modified())
            .filter_map(|doc| doc.path.clone())
            .collect();
        let revision = self.library_read_revision;
        let work = move || finish_run(path, library, expected, &unsaved, listed, revision);
        if self.split_runs_inline() {
            self.run_finished(work(), true);
        } else {
            if self.start_split_work(move || SplitWork::Finished(Box::new(work()))) {
                self.docs.set_toast("Finishing the run…");
            }
            self.redraw();
        }
    }

    pub(super) fn run_finished(&mut self, result: FinishedRun, present: bool) {
        let FinishedRun {
            path,
            library,
            report,
            recovery,
            read,
            list,
            revision,
        } = result;
        let present = present && self.library_dir().as_ref() == Some(&library);
        self.library_after_disk_change(read.filter(|_| present), revision);
        self.workflow_refresh_tabs();
        if let Some(recovery) = recovery {
            if present {
                self.show_approved_undo_recovery(path, recovery);
            } else {
                self.docs
                    .fail_toast("An interrupted Undo needs recovery. Open AI runs to review it.");
            }
            return;
        }
        if let Some(why) = report.error {
            self.docs.set_toast(&why);
        } else if let Some(failure) = report.failures.first() {
            self.docs
                .fail_toast(&format!("The links could not be written: {}", failure.why));
        } else if !report.left_out.is_empty() {
            // A note that is not there as the run wrote it is not linked: the toast names it.
            let names: Vec<String> = report
                .left_out
                .iter()
                .map(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .collect();
            self.docs.set_toast(&format!(
                "The run is finished: {} linked. Not there as the run wrote it, so left out: {}.",
                report.added,
                names.join(", ")
            ));
        } else if report.added > 0 {
            self.docs
                .set_toast(&format!("The run is finished: {} linked.", report.added));
        }
        if present
            && let Some(list) = list
            && self
                .ui
                .dialog
                .as_ref()
                .is_some_and(|d| d.kind == DialogKind::Runs)
        {
            self.show_runs(list);
        }
        self.redraw();
    }

    /// `--dialog runs|run-undo|run-undo-recycled`: "AI runs…" with the runs the shot shows. The
    /// records are made in memory, never on disk, and name the folders a real run would.
    pub(super) fn runs_demo(&mut self, which: Option<crate::args::ShotDialog>) {
        use crate::args::ShotDialog;
        use mdedit_core::runs::{Group, NoteRec, Record, Run, Sent, Source, State};
        // The records are in memory and name folders a real run would; a shot has no library
        // folder, so they sit in a made-up absolute one, and `prepare` reads the disk as it is.
        let root = self
            .library_dir()
            .filter(|d| d.is_absolute())
            .unwrap_or_else(|| {
                std::env::temp_dir()
                    .join("mdedit-runs-demo")
                    .join("library")
            });
        let make =
            |started: &str, secs: u64, state: State, group: &str, notes: usize, recycled: bool| {
                let home = root.join(group);
                let source = PathBuf::from(format!("C:/notes/{}.md", group));
                let items: Vec<NoteRec> = (0..notes)
                    .map(|i| NoteRec {
                        path: home.join(format!("Note {}.md", i + 1)),
                        created: true,
                        sha256: String::new(),
                        ranges: vec![(1 + i * 8, 7 + i * 8)],
                        heading_shift: 1,
                        title_added: false,
                        sections: vec!["Part one".to_string()],
                        line: format!("- [Note {}](Note {}.md)", i + 1, i + 1),
                    })
                    .collect();
                Run {
                    record: Record {
                        version: 1,
                        kind: mdedit_core::runs::Kind::Split,
                        started: started.to_string(),
                        started_secs: secs,
                        state,
                        instruction: String::new(),
                        sent: Some(Sent {
                            connection: "Claude".to_string(),
                            model: "claude-sonnet-4-5".to_string(),
                            bytes: 18_204,
                            requests: 1,
                        }),
                        source: Source {
                            path: source,
                            len: 18_204,
                            sha256: String::new(),
                            recycled,
                        },
                        group: Group {
                            name: group.to_string(),
                            file: root.join(format!("{group}.md")),
                            created: true,
                            home,
                        },
                        folders: Vec::new(),
                        notes: items,
                        pictures: Vec::new(),
                        sections_added: vec![vec!["Part one".to_string()]],
                        moved: None,
                        originals: Vec::new(),
                        added: Vec::new(),
                        copied: Vec::new(),
                        removed: Vec::new(),
                    },
                    path: root.join(".runs").join(format!("{started}-split.json")),
                    library: root.clone(),
                }
            };
        let now = mdedit_core::runs::now_utc();
        let earlier = now.0.saturating_sub(3 * 86_400);
        self.ui.runs.list = vec![
            make(
                &mdedit_core::runs::utc(earlier - 7200),
                earlier - 7200,
                State::Done,
                "Japan 2025",
                23,
                false,
            ),
            make(
                &mdedit_core::runs::utc(earlier),
                earlier,
                State::Undone,
                "Recipes",
                6,
                false,
            ),
            make(&now.1, now.0, State::Done, "Work notes", 3, true),
        ];
        // A run of links (File them, a folder added): files linked where they are, no source.
        // Second in the list, so the shots that take the last run are as they were.
        let mut links = make(
            &mdedit_core::runs::utc(earlier - 3600),
            earlier - 3600,
            State::Done,
            "Travel",
            4,
            false,
        );
        links.record.kind = mdedit_core::runs::Kind::Links;
        links.record.sent = None;
        links.record.source = Source {
            path: PathBuf::new(),
            len: 0,
            sha256: String::new(),
            recycled: false,
        };
        links.record.group.created = false;
        for (i, note) in links.record.notes.iter_mut().enumerate() {
            note.created = false;
            note.path = PathBuf::from(format!("D:/Docs/Trips/trip-{}.md", i + 1));
        }
        self.ui.runs.list.insert(1, links);
        self.ui.runs.sel = 0;
        self.ui.runs.unread = Vec::new();
        match which {
            Some(
                ShotDialog::RunsParts | ShotDialog::RunUndoParts | ShotDialog::RunUndoPartsKept,
            ) => {
                let src = PathBuf::from("D:/Notes/Recipes/uncategorized.md");
                let mut run = make(&now.1, now.0, State::Done, "Recipes", 2, false);
                run.record.kind = runs::Kind::Parts;
                run.record.source.path = src.clone();
                for (note, name) in run.record.notes.iter_mut().zip(["pasta.md", "bread.md"]) {
                    note.path = PathBuf::from(format!("D:/Notes/Recipes/{name}"));
                    note.ranges.push((40, 42));
                }
                // As a real record of parts has: the source's original, then each note's. Since
                // toolkit `2fe67cb` a note with no original is counted as one the run made.
                let original = |path: &Path| runs::Original {
                    path: path.to_path_buf(),
                    sha256: String::new(),
                    written: String::new(),
                    len: 0,
                    bom: false,
                    text: String::new(),
                };
                run.record.originals = std::iter::once(src.as_path())
                    .chain(run.record.notes.iter().map(|n| n.path.as_path()))
                    .map(original)
                    .collect();
                if which == Some(ShotDialog::RunsParts) {
                    let mut rewrite = make(&now.1, now.0, State::Done, "Recipes", 0, false);
                    rewrite.record.kind = runs::Kind::Rewrite;
                    rewrite.record.source.path = PathBuf::from("D:/Notes/Recipes/pasta.md");
                    rewrite.record.originals.push(runs::Original {
                        path: rewrite.record.source.path.clone(),
                        sha256: String::new(),
                        written: String::new(),
                        len: 0,
                        bom: false,
                        text: String::new(),
                    });
                    self.ui.runs.list = vec![run, rewrite];
                    self.open_dialog(DialogKind::Runs);
                } else {
                    let plan = if which == Some(ShotDialog::RunUndoPartsKept) {
                        runs::UndoPlan {
                            refusal: Some("uncategorized.md was changed since this run, so nothing is put back: the notes would lose the lines it gave them.".into()),
                            ..Default::default()
                        }
                    } else {
                        runs::UndoPlan {
                            restore: std::iter::once(src)
                                .chain(run.record.notes.iter().map(|n| n.path.clone()))
                                .collect(),
                            ..Default::default()
                        }
                    };
                    self.ui.runs.undo = Some((
                        run.path,
                        parts_undo_sentence(
                            &run.record,
                            &plan,
                            &parts_undo_gone(&run.record, &plan, &Default::default()),
                        ),
                        plan.acts(),
                    ));
                    self.open_dialog(DialogKind::RunUndo);
                }
            }
            Some(ShotDialog::RunsStanding) => {
                use crate::run_standing::Mark;
                // Japan 2025: signed by another account. Travel: unsigned, and it would write
                // outside the library. Work notes: unsigned, inside it. Recipes is undone.
                let marks = [
                    (0, Mark::Refused),
                    (
                        1,
                        Mark::UnsignedOutside(PathBuf::from("D:/Docs/Trips/Travel.md")),
                    ),
                    (3, Mark::Unsigned),
                ];
                for (i, mark) in marks {
                    let path = self.ui.runs.list[i].path.clone();
                    self.ui.runs.marks.insert(path, mark);
                }
                self.open_dialog(DialogKind::Runs);
            }
            Some(ShotDialog::RunsNewer) => {
                // One run of this version, so that the files after it are in the window.
                self.ui.runs.list.truncate(1);
                let dir = root.join(".runs");
                self.ui.runs.unread = vec![
                    mdedit_core::runs::Unread {
                        path: dir.join("2026-11-21T09-12-40Z-import.json"),
                        newer: true,
                        started: "2026-11-21T09:12:40Z".to_string(),
                    },
                    mdedit_core::runs::Unread {
                        path: dir.join("notes.json"),
                        newer: false,
                        started: String::new(),
                    },
                ];
                self.open_dialog(DialogKind::Runs);
            }
            Some(
                ShotDialog::RunUndo
                | ShotDialog::RunUndoRecycled
                | ShotDialog::RunUndoOriginal
                | ShotDialog::RunUndoLater,
            ) => {
                let last = self.ui.runs.list.len().saturating_sub(1);
                let pick = if which == Some(ShotDialog::RunUndoRecycled) {
                    last
                } else {
                    0
                };
                self.ui.runs.sel = pick;
                let run = &self.ui.runs.list[pick];
                let (sentence, can) = if matches!(
                    which,
                    Some(ShotDialog::RunUndoRecycled | ShotDialog::RunUndoOriginal)
                ) {
                    // The source is not on disk (the record says it went to the Recycle Bin, or
                    // the owner deleted it): `prepare` reads the disk and refuses, as it would
                    // for a real run.
                    let plan = mdedit_core::runs::prepare(&run.record, &root);
                    (
                        self.undo_sentence(&plan, &run.record.group_name()),
                        plan.refusal.is_none(),
                    )
                } else {
                    // A run whose notes are all still there, as `prepare` would find them.
                    let notes: Vec<PathBuf> = (0..run.record.notes.len())
                        .map(|i| run.record.group.home.join(format!("Note {}.md", i + 1)))
                        .collect();
                    let links: Vec<mdedit_core::runs::LinkRemoval> = run
                        .record
                        .notes
                        .iter()
                        .map(|n| mdedit_core::runs::LinkRemoval {
                            path: n.path.clone(),
                            sections: n.sections.clone(),
                            line: n.line.clone(),
                        })
                        .collect();
                    let mut plan = mdedit_core::runs::UndoPlan {
                        notes: notes.clone(),
                        links: vec![(run.record.group.file.clone(), links)],
                        folders: vec![
                            run.record.group.home.clone(),
                            run.record.group.home.join("Part one"),
                        ],
                        ..Default::default()
                    };
                    // A run that died before its notes: a later run of the same plan wrote the
                    // last two, and they stay (S2).
                    if which == Some(ShotDialog::RunUndoLater) {
                        let at = plan.notes.len().saturating_sub(2);
                        plan.later = plan.notes.split_off(at);
                        if let Some((_, lines)) = plan.links.first_mut() {
                            lines.truncate(at);
                        }
                    }
                    (self.undo_sentence(&plan, &run.record.group_name()), true)
                };
                self.ui.runs.bin = which == Some(ShotDialog::RunUndoRecycled)
                    && run.record.source.recycled
                    && self.recycle.can_open();
                self.ui.runs.undo = Some((run.path.clone(), sentence, can));
                self.open_dialog(DialogKind::RunUndo);
            }
            Some(ShotDialog::RunUndoManyPermanent) => {
                let path = self.ui.runs.list[0].path.clone();
                let notes = (1..=16)
                    .flat_map(|n| {
                        ["D:/Notes/Recipes", "D:/Notes/Travel"]
                            .into_iter()
                            .map(move |folder| PathBuf::from(folder).join(format!("Note {n}.md")))
                    })
                    .collect::<Vec<_>>();
                self.ui.runs.undo = Some((path, permanent_warning(&notes), true));
                self.open_dialog(DialogKind::RunUndo);
            }
            Some(ShotDialog::RunUndoMoved) => {
                // A "Move them in" run (D-210): its copy and its picture go, and each original
                // and the note it rewrote are put back, named (Fable's review of C2, 4).
                let run = &self.ui.runs.list[0];
                let home = run.record.group.home.clone();
                let plan = mdedit_core::runs::UndoPlan {
                    notes: vec![home.join("trip.md")],
                    pictures: vec![home.join("img").join("beach.png")],
                    links: vec![(
                        run.record.group.file.clone(),
                        vec![mdedit_core::runs::LinkRemoval {
                            path: home.join("trip.md"),
                            sections: Vec::new(),
                            line: "- [Trip](Trips/trip.md)".to_string(),
                        }],
                    )],
                    put_back: vec![
                        PathBuf::from(r"D:\Desk\trips\trip.md"),
                        PathBuf::from(r"D:\Desk\trips\img\beach.png"),
                        PathBuf::from(r"D:\Notes\Refs\ref.md"),
                    ],
                    ..Default::default()
                };
                let sentence = self.undo_sentence(&plan, &run.record.group_name());
                self.ui.runs.undo = Some((run.path.clone(), sentence, true));
                self.open_dialog(DialogKind::RunUndo);
            }
            Some(ShotDialog::RunUndoGroup) => {
                let run = &self.ui.runs.list[0];
                let plan = runs::UndoPlan {
                    group_file: Some(PathBuf::from("C:/Workspace/Notes/Trip.md")),
                    ..Default::default()
                };
                self.ui.runs.undo = Some((
                    run.path.clone(),
                    undo_question_sentence(&run.record, &plan),
                    true,
                ));
                self.open_dialog(DialogKind::RunUndo);
            }
            Some(ShotDialog::RunUndoPictures) => self.notes_undo_demo(&root),
            Some(ShotDialog::RunUndonePictures) => self.notes_undone_demo(&root),
            Some(ShotDialog::RunUndoneMoved) => {
                // Its report: two originals back, a note kept as the move wrote it, and the copy
                // that note leads to kept with it.
                let home = self.ui.runs.list[0].record.group.home.clone();
                let copy = home.join("trip.md");
                let note = root.join("Refs").join("ref.md");
                // `root` is the library the demo shows; the note is named relative to it.
                let report = mdedit_core::runs::UndoReport {
                    removed_pictures: vec![home.join("img").join("beach.png")],
                    removed_links: 1,
                    restored: vec![
                        PathBuf::from(r"D:\Desk\trips\trip.md"),
                        PathBuf::from(r"D:\Desk\trips\img\beach.png"),
                    ],
                    restore_kept: vec![note.clone()],
                    kept: vec![copy.clone(), note],
                    led_to: vec![copy],
                    ..Default::default()
                };
                self.show_workflow_outcome(Outcome::undone(&report, &root));
                // Scrolled to its end, where the rows kept and why are; the draw clamps it.
                self.ui.results.scroll = f32::MAX;
            }
            Some(ShotDialog::RunUndoneLater) => {
                // The report of that undo: two notes and their lines went, and the two a later
                // run wrote are listed as kept, with why (S2).
                let home = self.ui.runs.list[0].record.group.home.clone();
                let report = mdedit_core::runs::UndoReport {
                    removed_notes: (1..=2).map(|i| home.join(format!("Note {i}.md"))).collect(),
                    removed_links: 2,
                    later: vec![home.join("Note 5.md"), home.join("Note 6.md")],
                    ..Default::default()
                };
                self.show_workflow_outcome(Outcome::undone(&report, &root));
            }
            _ => self.open_dialog(DialogKind::Runs),
        }
        self.redraw();
    }

    /// "Undo this run" on the report: the question first, then the undo.
    pub(super) fn run_undo_ask(&mut self, path: PathBuf) {
        if self.disk_busy() {
            return;
        }
        self.ui.runs.asked = None;
        self.ui.runs.recovery = None;
        let Some(library) = self.library_dir() else {
            self.refuse_undo_question(path, strings::LIBRARY_NO_FOLDER);
            return;
        };
        self.dismiss_undo_check();
        let unsaved = self.undo_unsaved_paths();
        if self.split_runs_inline() || self.args.shot.is_some() {
            let question = prepare_undo(
                &path,
                &library,
                &*self.recycle,
                &unsaved,
                &Default::default(),
            );
            self.undo_prepared(path, &library, question);
        } else {
            let origin = super::disk_scan::WindowOrigin::of(self, ReadLane::UndoPrepare);
            let dialog = self.ui.dialog.as_ref().map(|d| d.kind);
            let wake = self.docs.waker();
            match self.undo_check_worker.start(
                "check-undo",
                move || wake(Wake::UndoChecked),
                move |stop| {
                    #[cfg(not(test))]
                    let bin = crate::recycle::SystemBin;
                    #[cfg(test)]
                    let bin = crate::recycle::NoBin;
                    let question = prepare_undo(&path, &library, &bin, &unsaved, stop);
                    PreparedUndo {
                        origin,
                        path,
                        library,
                        dialog,
                        question,
                    }
                },
            ) {
                Ok(check) => {
                    self.undo_check = Some(check);
                    self.docs.set_toast("Checking what Undo can remove…");
                }
                Err(e) => self
                    .docs
                    .fail_toast(&format!("Undo could not be checked: {e}")),
            }
            self.redraw();
        }
    }

    pub(super) fn dismiss_undo_check(&mut self) -> bool {
        if self.undo_check.take().is_none() {
            return false;
        }
        // A kernel call can outlast cancellation. The old worker exits after
        // that call returns, and the next question gets a fresh worker now.
        self.undo_check_worker = Default::default();
        if self
            .docs
            .toast_line()
            .is_some_and(|line| line.text == "Checking what Undo can remove…")
        {
            self.docs.clear_toast();
        }
        true
    }

    pub(super) fn take_undo_check(&mut self) {
        if let Some(prepared) = self
            .undo_check
            .as_ref()
            .and_then(super::disk_scan::Scan::take)
        {
            self.deliver_undo_check(prepared);
        }
    }

    pub(super) fn deliver_undo_check(&mut self, prepared: PreparedUndo) {
        let PreparedUndo {
            origin,
            path,
            library,
            dialog,
            question,
        } = prepared;
        self.dismiss_undo_check();
        if origin.current(self, ReadLane::UndoPrepare)
            && self.ui.settings.is_none()
            && self.ui.dialog.as_ref().map(|d| d.kind) == dialog
        {
            self.undo_prepared(path, &library, question);
        }
    }

    fn undo_prepared(&mut self, path: PathBuf, library: &Path, question: UndoQuestion) {
        if self.library_dir().as_deref() != Some(library) {
            return;
        }
        self.ui.runs.bin = false;
        let (approval, recycled, can_open_bin, gone) = match question {
            UndoQuestion::Refused(why) => return self.refuse_undo_question(path, &why),
            UndoQuestion::Recovery(recovery) => {
                return self.show_approved_undo_recovery(path, *recovery);
            }
            UndoQuestion::Move(record) => return self.move_undo_ask(path, &record, library),
            UndoQuestion::Ready(approval, recycled, can_open_bin, gone) => {
                (*approval, recycled, can_open_bin, gone)
            }
        };
        let parts = approval.record.kind == runs::Kind::Parts;
        let plan = &approval.plan;
        let record = &approval.record;
        if !parts && let Some(why) = &plan.refusal {
            self.docs.set_toast(why);
        } else if self
            .docs
            .toast_line()
            .is_some_and(|line| line.text == "Checking what Undo can remove…")
        {
            self.docs.clear_toast();
        }
        let mut sentence = if parts {
            parts_undo_sentence(record, plan, &gone)
        } else {
            undo_question_sentence(record, plan)
        };
        if plan.refusal.is_none() {
            let count = plan.notes.len() + plan.pictures.len();
            if recycled > 0 {
                sentence.push_str(if parts && recycled == count {
                    "\nThe new notes go to the Recycle Bin."
                } else if parts {
                    "\nNew notes on drives with a Recycle Bin go there."
                } else if recycled != count {
                    " Files on drives with a Recycle Bin go there."
                } else if plan.pictures.is_empty() {
                    " The notes go to the Recycle Bin."
                } else {
                    " The notes and pictures go to the Recycle Bin."
                });
            }
            if !approval.permanent.is_empty() {
                sentence.insert_str(0, &permanent_warning(&approval.permanent));
            }
        }
        let can = if parts {
            plan.acts()
        } else {
            plan.refusal.is_none()
        };
        // A run that put its original in the Recycle Bin waits for it to be back: the question
        // offers to open the bin, where the system can (5.4).
        self.ui.runs.bin = record.source.recycled && plan.refusal.is_some() && can_open_bin;
        self.ui.runs.asked = Some(approval);
        self.ui.runs.undo = Some((path, sentence, can));
        self.open_dialog(DialogKind::RunUndo);
        self.redraw();
    }

    /// The undo question's sentence: what goes and what stays, and where the files go when the
    /// drive has a Recycle Bin (4.5, rule 3).
    pub(super) fn undo_sentence(&self, plan: &runs::UndoPlan, group: &str) -> String {
        let mut sentence = plan.sentence(group);
        let first = plan.notes.first().or(plan.pictures.first());
        if plan.refusal.is_none() && first.is_some_and(|p| self.recycle.refusal(p).is_none()) {
            sentence.push_str(if plan.pictures.is_empty() {
                " The notes go to the Recycle Bin."
            } else {
                " The notes and pictures go to the Recycle Bin."
            });
        }
        sentence
    }

    /// "Open the Recycle Bin" on the undo question.
    pub(super) fn open_bin(&mut self) {
        if self.split_runs_inline() || self.args.shot.is_some() {
            if !self.recycle.open() {
                self.docs
                    .fail_toast("The Recycle Bin could not be opened here.");
            }
        } else {
            self.read_for_workflow(
                ReadLane::RecycleBin,
                |_| crate::recycle::RecycleBin::open(&crate::recycle::SystemBin),
                |app, opened| {
                    if !opened {
                        app.docs
                            .fail_toast("The Recycle Bin could not be opened here.");
                        app.redraw();
                    }
                },
            );
        }
    }

    pub(super) fn confirm_run_undo(&mut self) {
        if !self
            .ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::RunUndo && d.presented)
        {
            return;
        }
        if let Some((path, _, true)) = &self.ui.runs.undo {
            let path = path.clone();
            if self.ui.runs.recovery.is_some() {
                self.clear_undo_recovery(&path);
            } else if self.run_undo(path) {
                self.open_runs();
            }
        } else {
            self.close_dialog();
        }
    }

    fn show_undo_recovery(&mut self, path: PathBuf, recovery: runs::UndoRecovery) {
        let approval = recovery_approval(&path, self.library_dir().as_deref(), recovery);
        self.show_approved_undo_recovery(path, approval);
    }

    fn show_approved_undo_recovery(
        &mut self,
        path: PathBuf,
        approval: crate::ui::UndoRecoveryApproval,
    ) {
        let words = format!(
            "A previous undo stopped partway. Check the run record, the library files it names, and the Recycle Bin before continuing.\n\nClearing the recovery marker only unlocks the run. After checking, clear it and try Undo again.\n\nMarker: {}",
            approval.marker.display()
        );
        self.ui.runs.asked = None;
        self.ui.runs.bin = false;
        self.ui.runs.undo = Some((path, words, true));
        self.ui.runs.recovery = Some(approval);
        self.open_dialog(DialogKind::RunUndo);
        self.redraw();
    }

    fn clear_undo_recovery(&mut self, path: &Path) {
        if self.disk_busy() {
            return;
        }
        let (Some(library), Some(approval)) = (self.library_dir(), self.ui.runs.recovery.take())
        else {
            return;
        };
        let path = path.to_owned();
        let work = move || clear_recovery_on_disk(&path, &library, &approval);
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.recovery_cleared(work(), true);
        } else {
            self.start_split_work(move || SplitWork::RecoveryCleared(work()));
        }
    }

    fn recovery_cleared(
        &mut self,
        result: Result<Box<crate::ui::RunsDialog>, String>,
        present: bool,
    ) {
        match result {
            Ok(list) => {
                if present {
                    self.close_dialog();
                    self.show_runs(*list);
                }
                self.docs
                    .confirm_toast("Recovery marker cleared. You can try Undo again.");
            }
            Err(why) => {
                if present && let Some(question) = self.ui.runs.undo.as_mut() {
                    question.2 = false;
                }
                self.docs.fail_toast(&why);
            }
        }
        self.redraw();
    }

    pub(super) fn undo_unsaved_paths(&self) -> Vec<PathBuf> {
        self.docs
            .tabs
            .iter()
            .filter(|doc| doc.has_changes())
            .filter_map(|doc| doc.path.clone())
            .collect()
    }

    fn refuse_undo_question(&mut self, path: PathBuf, why: &str) {
        if self
            .ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::RunUndo)
        {
            self.refuse_run_undo(path, why);
        } else {
            // No question was on screen, so keep the Runs list open and show the error there.
            self.ui.runs.undo = None;
            self.ui.runs.bin = false;
            self.docs.fail_toast(why);
            self.redraw();
        }
    }

    fn refuse_run_undo(&mut self, path: PathBuf, why: &str) {
        self.ui.runs.asked = None;
        self.ui.runs.recovery = None;
        self.ui.runs.bin = false;
        self.ui.runs.undo = Some((path, why.into(), false));
        self.docs.fail_toast(why);
        self.open_dialog(DialogKind::RunUndo);
        self.redraw();
    }

    /// The question's answer: undo the run whose record it holds.
    /// Returns whether the caller should reopen the runs list. Parts have their own visible
    /// undo result instead of putting a modal list on top of it.
    pub(super) fn run_undo(&mut self, path: PathBuf) -> bool {
        if self.disk_busy() {
            return false;
        }
        let Some(library) = self.library_dir() else {
            self.refuse_run_undo(path, strings::LIBRARY_NO_FOLDER);
            return false;
        };
        let Some(approval) = self.ui.runs.asked.take().filter(|asked| asked.run == path) else {
            // Keep the read error visible if the stale question was already disabled.
            if !self
                .ui
                .runs
                .undo
                .as_ref()
                .is_some_and(|(run, _, can)| !can && same_path(run, &path))
            {
                self.refuse_run_undo(
                    path,
                    "Undo stopped. Open the run's question again to confirm.",
                );
            }
            return false;
        };
        if approval.record.kind != runs::Kind::Move {
            return self.start_split_undo(path, library, approval);
        }
        let Some(record) = runs::load(&path, &library) else {
            self.refuse_run_undo(
                path,
                "Undo stopped because the record of that run cannot be read.",
            );
            return false;
        };
        if record.kind != runs::Kind::Move {
            self.refuse_run_undo(path, "The run record changed. Open it again to confirm.");
            return false;
        }
        if record.kind == runs::Kind::Move {
            if let Some(recovery) = pending_undo_recovery(&path) {
                self.show_undo_recovery(path, recovery);
                return false;
            }
            // The answer was given to what the question said: the record as it was then, and
            // what undo would put back and leave. With either changed since, the question is
            // asked again with what undo does now, and nothing is undone on the old answer
            // (release review 1.8.0, 12). The shared `moves::undo` plans again by itself just
            // after this; it has no way to be handed the approved plan.
            if !self.move_undo_approved(&path, &approval, &record, &library) {
                self.move_undo_ask(path, &record, &library);
                self.docs.set_toast(
                    "The move or its files changed while the question was open. Check what undo does now.",
                );
                return false;
            }
            self.move_undo(path, &record, &library);
            return true;
        }

        false
    }

    fn start_split_undo(
        &mut self,
        path: PathBuf,
        library: PathBuf,
        approval: crate::ui::UndoApproval,
    ) -> bool {
        let open = (
            self.undo_unsaved_paths(),
            self.docs
                .tabs
                .iter()
                .filter_map(|tab| tab.path.clone())
                .collect(),
        );

        let revision = self.library_read_revision;
        if self.split_runs_inline() || self.args.shot.is_some() {
            let undone = undo_split(
                path,
                library,
                approval,
                &open,
                &mut *self.recycle,
                false,
                revision,
            );
            return self.run_split_undone(undone, true);
        }
        if self.start_split_work(move || {
            #[cfg(not(test))]
            let mut bin = crate::recycle::SystemBin;
            #[cfg(test)]
            let mut bin = crate::recycle::NoBin;
            SplitWork::Undone(Box::new(undo_split(
                path, library, approval, &open, &mut bin, true, revision,
            )))
        }) {
            self.docs.set_toast("Undoing the run…");
            self.redraw();
        }
        false
    }

    fn run_split_undone(&mut self, finished: FinishedUndo, present: bool) -> bool {
        let FinishedUndo {
            path,
            library,
            result,
        } = finished;
        let present = present && self.library_dir().as_ref() == Some(&library);
        if self
            .docs
            .toast_line()
            .is_some_and(|line| line.text == "Undoing the run…")
        {
            self.docs.clear_toast();
        }
        match result {
            UndoResult::Changed => {
                if !present {
                    self.docs
                        .fail_toast("Undo stopped because the run record changed.");
                    return false;
                }
                self.refuse_run_undo(
                    path,
                    "The run record changed while the question was open. Open it again to confirm.",
                );
                false
            }
            UndoResult::Unreadable => {
                if !present {
                    self.docs
                        .fail_toast("Undo stopped because the run record cannot be read.");
                    return false;
                }
                self.refuse_run_undo(
                    path,
                    "Undo stopped because the record of that run cannot be read.",
                );
                false
            }
            UndoResult::NeedsConsent(question) => {
                if !present {
                    self.docs
                        .fail_toast("Undo needs new consent because the Recycle Bin changed.");
                    return false;
                }
                self.undo_prepared(path, &library, question);
                if self.ui.runs.asked.is_some() {
                    self.docs.set_toast(
                    "The Recycle Bin changed while the question was open. Check what undo now removes permanently.",
                    );
                }
                false
            }
            UndoResult::Recovery(approval) => {
                if present {
                    self.show_approved_undo_recovery(path, *approval);
                } else {
                    self.docs.fail_toast(
                        "An interrupted Undo needs recovery. Open AI runs to review it.",
                    );
                }
                false
            }
            UndoResult::Undone(completed) => {
                let CompletedUndo {
                    parts,
                    reload,
                    report,
                    read,
                    list,
                    revision,
                } = *completed;
                if present {
                    self.close_dialog();
                    self.ui.runs.undo = None;
                    self.ui.runs.bin = false;
                }
                self.library_after_disk_change(read.filter(|_| present), revision);
                if parts {
                    if present
                        && let Some(card) = self.parts_review.as_mut()
                        && let Some(shown) = card.report.as_mut()
                        && same_path(&shown.run, &path)
                    {
                        if let Some(why) = &report.refusal {
                            shown.undo_refusal = Some(why.clone());
                            card.layout_key = None;
                            card.list.set_offset((0., 0.));
                            card.tick = card.tick.wrapping_add(1);
                        } else {
                            self.parts_drop_review();
                        }
                    }
                    self.parts_refresh_tabs(&reload);
                    self.deliver_workflow_outcome(
                        Outcome::parts_undone(&report, &library),
                        present,
                    );
                    self.redraw();
                    return false;
                }
                let complete = undo_complete(&report);
                self.deliver_workflow_outcome(Outcome::undone(&report, &library), present);
                if present && let Some(list) = list {
                    self.show_runs(list);
                }
                self.redraw();
                complete
            }
        }
    }

    #[cfg(test)]
    pub(super) fn run_undo_for_test(&mut self, path: PathBuf) -> bool {
        if !self
            .ui
            .runs
            .asked
            .as_ref()
            .is_some_and(|asked| same_path(&asked.run, &path))
        {
            self.run_undo_ask(path.clone());
        }
        self.run_undo(path)
    }

    /// "Show the notes" in "AI runs…": the first note of the run, in a tab, and the pane on it.
    pub(super) fn run_show(&mut self, record_path: &Path) {
        let Some(library) = self.library_dir() else {
            return;
        };
        if self.ui.runs.library.as_ref() != Some(&library) {
            return;
        }
        let Some(row) = self
            .ui
            .runs
            .list
            .get(self.ui.runs.sel)
            .filter(|row| row.path == record_path)
        else {
            return;
        };
        let expected = row.record.clone();
        let record = record_path.to_owned();
        let generation = self.runs_generation;
        let record_path_for_delivery = record.clone();
        let request_root = library.clone();
        self.read_for_workflow(
            ReadLane::Runs,
            move |stop| pick_run_file(record.as_path(), &request_root, &expected, stop),
            move |app, picked| {
                if app.runs_generation != generation
                    || app.library_dir().as_ref() != Some(&library)
                    || !app
                        .ui
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.kind == DialogKind::Runs)
                    || app
                        .ui
                        .runs
                        .list
                        .get(app.ui.runs.sel)
                        .is_none_or(|run| run.path != record_path_for_delivery)
                {
                    return;
                }
                let (path, row, open) = match picked {
                    Ok(picked) => picked,
                    Err(why) => {
                        app.docs.set_toast(why);
                        app.redraw();
                        return;
                    }
                };
                app.close_dialog();
                app.open_checked_note(path.clone(), open);
                if let Some((file, sections)) = row {
                    app.ui.panes.files = true;
                    app.ui.set_pane_face(PaneFace::Notes);
                    app.ui.library.unfold_to(&file, &sections);
                    app.library_build();
                    app.ui
                        .library
                        .follow(RowId::note(key_of(&file, &sections), path));
                }
                app.redraw();
            },
        );
    }
}

type RunFile = (
    PathBuf,
    Option<(PathBuf, Vec<String>)>,
    super::library::NoteOpen,
);

fn expected_library_root(library: &Path) -> std::borrow::Cow<'_, Path> {
    if library
        .components()
        .any(|part| part == std::path::Component::ParentDir)
    {
        std::borrow::Cow::Owned(mdshared_app::paths::comparable(library))
    } else {
        std::borrow::Cow::Borrowed(library)
    }
}

fn pick_run_file(
    path: &Path,
    library: &Path,
    expected: &runs::Record,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<RunFile, &'static str> {
    use super::library::NoteOpen;
    let (_, bytes) = super::split_write::record_bytes(path)
        .map_err(|_| "The record of that run cannot be read.")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "The record of that run cannot be read.")?;
    let base = expected_library_root(library);
    let record =
        runs::Record::from_json(text, &base).ok_or("The record of that run cannot be read.")?;
    if record != *expected && record.to_json(&base) != expected.to_json(&base) {
        return Err("The run record changed. Open AI runs again.");
    }
    let canonical = mdshared_app::paths::canonical_or_absolute;
    if record.kind == runs::Kind::Move {
        let undone = record.state == runs::State::Undone;
        let path = record
            .moved
            .iter()
            .flat_map(|m| &m.files)
            .filter(|f| f.done && f.kind == mdedit_core::moves::FileKind::Note)
            .map(|f| if undone { &f.from } else { &f.to })
            .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
            .find(|p| p.is_file())
            .ok_or("None of the files that move carried is there.")?;
        return Ok((canonical(path), None, NoteOpen::Tab));
    }
    if matches!(record.kind, runs::Kind::Rewrite | runs::Kind::Parts) {
        let notes = record
            .notes
            .iter()
            .filter(|_| record.kind == runs::Kind::Parts);
        let path = notes
            .map(|n| &n.path)
            .chain(record.originals.iter().map(|o| &o.path))
            .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
            .find(|p| p.is_file())
            .ok_or("None of that run's files is there.")?;
        return Ok((canonical(path), None, NoteOpen::Tab));
    }
    let note = record
        .notes
        .iter()
        .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
        .find(|n| n.path.is_file())
        .ok_or("None of that run's notes is there.")?;
    Ok((
        canonical(&note.path),
        Some((record.group.file, note.sections.clone())),
        super::library::note_opener(&note.path),
    ))
}

fn parts_undo_gone(
    record: &runs::Record,
    plan: &runs::UndoPlan,
    stop: &std::sync::atomic::AtomicBool,
) -> Vec<PathBuf> {
    if plan.restore_gone == 0 || plan.refusal.is_some() {
        return Vec::new();
    }
    record
        .originals
        .iter()
        .skip(1)
        .take_while(|_| super::disk_scan::cancelled(stop).is_ok())
        .filter(|o| {
            !plan
                .restore
                .iter()
                .chain(&plan.restore_kept)
                .chain(&plan.notes_kept)
                .any(|path| same_path(path, &o.path))
        })
        .filter(|o| {
            !usize::try_from(o.len)
                .ok()
                .and_then(|len| crate::library_pane::read_regular_own_path(&o.path, len).ok())
                .is_some_and(|bytes| {
                    mdshared_app::update::sha256_hex(&bytes).eq_ignore_ascii_case(&o.sha256)
                })
        })
        .map(|o| o.path.clone())
        .collect()
}

fn undo_unsaved(
    record: &runs::Record,
    plan: &runs::UndoPlan,
    unsaved: &[PathBuf],
) -> Option<String> {
    let group = plan.group_file.iter().chain(
        (record.kind == runs::Kind::Parts
            && record.notes.iter().any(|note| !note.line.is_empty())
            && !record.group.file.as_os_str().is_empty())
        .then_some(&record.group.file),
    );
    let files = group
        .chain(
            record
                .notes
                .iter()
                .filter(|note| record.kind == runs::Kind::Parts && note.created)
                .map(|note| &note.path),
        )
        .chain(
            record
                .originals
                .iter()
                .filter(|_| record.kind == runs::Kind::Parts)
                .map(|original| &original.path),
        );
    for path in files {
        if unsaved.iter().any(|tab| {
            crate::recycle::same_file(tab, path)
                || crate::docs::same_file_identity(tab, path).unwrap_or(false)
        }) {
            return Some(format!(
                "{} Nothing was put back.",
                strings::library_unsaved(&shown(path))
            ));
        }
    }
    None
}

fn undo_question_sentence(record: &runs::Record, plan: &runs::UndoPlan) -> String {
    let mut sentence = plan.sentence(&record.group_name());
    if plan.refusal.is_none()
        && let Some(group) = &plan.group_file
    {
        let warning = format!("Permanently removes the group file {}.", group.display());
        if sentence == "Nothing of this run is left to remove." {
            return warning;
        }
        sentence.insert_str(0, &format!("{warning}\n"));
    }
    sentence
}

fn parts_undo_sentence(record: &runs::Record, plan: &runs::UndoPlan, gone: &[PathBuf]) -> String {
    if let Some(why) = &plan.refusal {
        return why.clone();
    }
    let paths = |files: &[PathBuf]| {
        files
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut words = Vec::new();
    // The new notes the run made (toolkit `start_parts_new`): each goes only with the bytes
    // the run wrote, and only once the source is back. Said first: they are
    // what this undo deletes.
    if !plan.notes.is_empty() {
        words.push(format!(
            "Removes the {} this run made: {}.",
            if plan.notes.len() == 1 {
                "new note"
            } else {
                "new notes"
            },
            paths(&plan.notes)
        ));
    }
    if !plan.restore.is_empty() {
        words.push(format!(
            "Puts back the originals of: {}.",
            paths(&plan.restore)
        ));
    } else {
        words.push("Nothing needs putting back.".into());
    }
    let source_original = plan.restore_already_original > 0
        && !plan
            .restore
            .iter()
            .any(|path| same_path(path, &record.source.path));
    if source_original {
        words.push(format!(
            "{} still holds its original text.",
            record.source.path.display()
        ));
    }
    match plan
        .restore_already_original
        .saturating_sub(usize::from(source_original))
    {
        0 => {}
        1 => words.push("1 other file already holds its original text.".into()),
        n => words.push(format!("{n} other files already hold their original text.")),
    }
    if plan.restore_gone > 0 {
        if gone.len() == plan.restore_gone {
            words.push(format!("Gone or unreadable: {}.", paths(gone)));
        } else {
            words.push(format!(
                "{} gone or unreadable; check the files again.",
                crate::import_ui::count(plan.restore_gone, "file is", "files are")
            ));
        }
    }
    if !plan.restore_kept.is_empty() {
        words.push(format!(
            "Changed since, kept with any lines filed into them: {}.",
            paths(&plan.restore_kept)
        ));
    }
    if !plan.notes_kept.is_empty() {
        words.push(format!(
            "Kept because the saved originals could not be read: {}.",
            paths(&plan.notes_kept)
        ));
    }
    let lines: usize = plan.links.iter().map(|(_, l)| l.len()).sum();
    if lines > 0 {
        let files: Vec<String> = plan
            .links
            .iter()
            .filter_map(|(f, _)| f.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        words.push(format!(
            "Takes {} out of {}.",
            crate::import_ui::count(lines, "link line", "link lines"),
            files.join(", ")
        ));
    }
    if !plan.kept.is_empty() {
        words.push(format!(
            "New notes changed since, kept with their lines: {}.",
            paths(&plan.kept)
        ));
    }
    if !plan.held.is_empty() {
        words.push(format!(
            "New notes kept because a line in the library lists them: {}.",
            paths(&plan.held)
        ));
    }
    if !plan.later.is_empty() {
        let reason = if plan.later_unread.is_empty() {
            "New notes a later run made again, kept with their lines"
        } else {
            "New notes a later run may own, kept with their lines"
        };
        words.push(format!("{reason}: {}.", paths(&plan.later)));
    }
    if !plan.restore_later.is_empty() {
        let reason = if plan.later_unread.is_empty() {
            "Notes a later run wrote again, not put back"
        } else {
            "Notes a later run may have written again, not put back"
        };
        words.push(format!("{reason}: {}.", paths(&plan.restore_later)));
    }
    if !plan.later_unread.is_empty() {
        // Its own words, after the toolkit's (`unread_sentence`): a record that cannot be read
        // may be a later run's, which may own what this one made (toolkit #371, finding 3).
        let names: Vec<String> = plan
            .later_unread
            .iter()
            .map(|p| {
                p.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            })
            .collect();
        words.insert(0, format!(
            "These records cannot be read and may belong to later runs ({}). Files they may claim are kept.",
            names.join(", ")
        ));
    }
    words.join("\n")
}

fn permanent_warning(files: &[PathBuf]) -> String {
    format!(
        "Permanently removes {}. No Recycle Bin is available for these files.\n",
        permanent_names(files).join(", ")
    )
}

/// Give matching base names their full paths so every proposed removal can be identified.
fn permanent_names(files: &[PathBuf]) -> Vec<std::borrow::Cow<'_, str>> {
    let basename = |path: &PathBuf| path.file_name().unwrap_or(path.as_os_str()).to_os_string();
    let mut seen = std::collections::HashSet::new();
    let duplicates: std::collections::HashSet<_> = files
        .iter()
        .map(basename)
        .filter(|name| !seen.insert(name.clone()))
        .collect();
    files
        .iter()
        .map(|path| {
            if duplicates.contains(&basename(path)) {
                path.to_string_lossy()
            } else {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
            }
        })
        .collect()
}

fn clear_recovery_on_disk(
    path: &Path,
    library: &Path,
    approval: &crate::ui::UndoRecoveryApproval,
) -> Result<Box<crate::ui::RunsDialog>, String> {
    {
        let _lock = lock_undo_recovery(path)
            .map_err(|why| format!("The recovery marker could not be cleared: {why}"))?;
        #[cfg(test)]
        super::library_write::between::run();
        if approval.snapshot.is_none()
            || approval.snapshot != undo_recovery_snapshot(path, &approval.marker, library)
        {
            return Err(
                "The recovery marker or run record changed. Open AI runs and review it again."
                    .into(),
            );
        }
        std::fs::remove_file(&approval.marker)
            .map_err(|why| format!("The recovery marker could not be cleared: {why}"))?;
    }
    Ok(Box::new(read_runs(library)))
}

fn recovery_approval(
    path: &Path,
    library: Option<&Path>,
    recovery: runs::UndoRecovery,
) -> crate::ui::UndoRecoveryApproval {
    let marker = recovery.marker;
    let snapshot = library.and_then(|library| undo_recovery_snapshot(path, &marker, library));
    crate::ui::UndoRecoveryApproval { marker, snapshot }
}

fn undo_recovery_snapshot(
    path: &Path,
    marker: &Path,
    library: &Path,
) -> Option<(
    crate::docs::FileIdentity,
    mdshared_app::files::FileStamp,
    Vec<u8>,
    crate::ui::RunRevision,
)> {
    let (_, revision) = read_run(path, library)?;
    let stamp = mdshared_app::files::stamp(marker);
    let (file, meta) = crate::library_pane::open_regular_own(marker).ok()?;
    let identity = crate::docs::file_identity(&file).ok()?;
    let bytes = crate::library_pane::read_open_regular(&file, &meta, 4096).ok()?;
    (stamp == mdshared_app::files::stamp(marker)).then_some((identity, stamp, bytes, revision))
}

fn pending_undo_recovery(path: &Path) -> Option<runs::UndoRecovery> {
    let marker = path.with_extension("undo-intent");
    (!marker
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound))
    .then_some(runs::UndoRecovery { marker })
}

/// The files an undo plan removes: its notes and its pictures.
fn removals(plan: &runs::UndoPlan) -> Vec<PathBuf> {
    plan.notes.iter().chain(&plan.pictures).cloned().collect()
}

#[test]
fn finish_requests_a_fresh_library_read_when_the_worker_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::library_write_tests::app_in(dir.path());
    let library = app.library_dir().unwrap();
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("Trip.md"), "# Trip\n").unwrap();
    app.command(crate::commands::CommandId::ToggleLibraryPane);
    app.library_read_abandon();
    let revision = app.library_read_revision;
    app.run_finished(
        FinishedRun {
            path: library.join(".runs/trip.json"),
            library,
            recovery: None,
            report: runs::FinishReport {
                added: 1,
                ..Default::default()
            },
            read: None,
            list: None,
            revision,
        },
        true,
    );
    assert!(app.library_job.is_some() && app.library_read_revision != revision);
}
