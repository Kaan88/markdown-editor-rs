//! "Move the notes…" as the window hosts it (`move_ui.rs` is the card, `move_draw.rs` draws it,
//! `mdedit_core::moves` is the machine). The card is drawn over everything, as the split's plan
//! card is, and takes every key, pointer and wheel event while it is open; the plan card's routes
//! in `app/plan.rs` hand them here.
//!
//! The move itself is the core's: `preflight` refuses before the first file moves, `write` moves
//! them by a rename that never replaces, and every library file it rewrites goes through the
//! same disk writer as the window: an unsaved tab blocks the write, and the library text
//! is read again before replacement. The record it writes is
//! listed in "AI runs…", whose undo is the core's `undo` through the same gate.

use super::disk_scan::{self, Revisions, Scan};
use super::library_write::{Wrote, library_attempt_on_disk};
use super::*;
use crate::commands::strings;
use crate::move_ui::{Act as MAct, MoveCard};
use crate::replace_ui::Outcome;
use mdedit_core::moves::{
    self, Disk, Edit, Expected, Files, MoveGate, Plan, Request as MoveRequest,
};
use mdedit_core::runs::{self, Record};
use mdshared_app::paths::same_path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const CARRY_CHANGED: &str = "Open the move plan again. Picture links changed.";

const CHECKING: &str = "Checking the move…";
const MOVING: &str = "Moving files…";
const PICTURE_CHECK_LIMIT: &str =
    "Picture ownership could not be verified within the work limit. The picture was kept.";
const MOVE_CHECK_LIMIT: &str = "Verification reached the work limit.";
pub(super) const MOVE_CHECK_BUDGET: usize = 100_000;
const MOVE_PREVIEW_BUDGET: usize = 250_000;
const PLAN_CHANGED: &str = "The library changed. Reopen the plan.";

pub(super) enum MoveWork {
    Plan(
        super::disk_scan::WindowOrigin,
        PathBuf,
        Result<Box<(Plan, Revisions)>, String>,
    ),
    Apply(
        super::disk_scan::WindowOrigin,
        Result<Box<AppliedMove>, String>,
    ),
}

pub(super) struct AppliedMove {
    revision: u64,
    report: moves::Report,
    read: Option<crate::library_pane::LibraryRead>,
    destinations: Vec<(PathBuf, PathBuf)>,
}

fn checked_move_groups(
    library: &Path,
    stop: &AtomicBool,
    revisions: &mut Revisions,
    budget: &mut usize,
) -> Result<mdshared_app::library::Library, String> {
    crate::library_pane::checked_groups_with(library, stop, revisions, budget).map_err(|e| {
        if *budget == 0 {
            MOVE_CHECK_LIMIT.into()
        } else {
            format!("The library could not be checked in full: {e}.")
        }
    })
}

fn move_plan_on_disk(
    library: &Path,
    file: &Path,
    stop: &AtomicBool,
    revisions: &mut Revisions,
    budget: &mut usize,
) -> Result<Plan, String> {
    let mut snapshot = checked_move_groups(library, stop, revisions, budget)?;
    let at = snapshot
        .groups
        .iter()
        .position(|g| g.file == file)
        .or_else(|| {
            snapshot.groups.iter().position(|g| {
                disk_scan::cancelled(stop).is_ok()
                    && crate::docs::same_file_identity(&g.file, file).unwrap_or(false)
            })
        });
    let Some(group) = at.and_then(|i| snapshot.groups.get_mut(i)) else {
        return Err("The library file is no longer in the library.".into());
    };
    crate::library_pane::resolve_entries(&mut group.entries);
    let name = group.name.clone();
    let mut plan = moves::plan_group(library, group);
    if plan.rows.is_empty() {
        return Err(plan.blocked.clone().unwrap_or_else(|| {
            format!("Every note of {name} is already where it belongs: nothing to move.")
        }));
    }
    crate::move_carry::carry_checked(&mut plan, &snapshot, stop, revisions, budget);
    if *budget == 0 {
        return Err(MOVE_CHECK_LIMIT.into());
    }
    disk_scan::cancelled(stop).map_err(|e| e.to_string())?;
    Ok(plan)
}

pub(super) fn revalidate_move(
    req: &MoveRequest,
    stop: &AtomicBool,
    budget: &mut usize,
) -> Result<Revisions, String> {
    let mut revisions = Revisions::default();
    if let Some(group) = &req.group {
        let current = move_plan_on_disk(&req.library, &group.file, stop, &mut revisions, budget)?;
        if current.group != req.group || current.start != req.start {
            return Err(PLAN_CHANGED.into());
        }
        for row in &req.rows {
            let Some(now) = current.rows.iter().find(|r| {
                r.from == row.from
                    && r.to == row.to
                    && r.sections == row.sections
                    && r.title == row.title
                    && r.sha256 == row.sha256
                    && r.len == row.len
                    && !r.verdict.blocked()
            }) else {
                return Err(PLAN_CHANGED.into());
            };
            if now.carry != row.carry {
                return Err(CARRY_CHANGED.into());
            }
        }
    } else {
        checked_move_groups(&req.library, stop, &mut revisions, budget)?;
    }
    Ok(revisions)
}

/// The window's half of [`MoveGate`]: the library writer every other command uses.
struct MovesGate {
    dirty: Vec<(PathBuf, String)>,
}

impl MovesGate {
    fn from_window(app: &App) -> Self {
        Self {
            dirty: app
                .docs
                .tabs
                .iter()
                .filter_map(|tab| {
                    let path = tab.path.as_ref().filter(|_| tab.modified())?;
                    Some((path.clone(), tab.name()))
                })
                .collect(),
        }
    }
}

impl MoveGate for MovesGate {
    fn free(&mut self, file: &Path) -> Result<(), String> {
        match self.dirty.iter().find(|(path, _)| {
            path == file || crate::docs::same_file_identity(path, file).unwrap_or(false)
        }) {
            Some((_, name)) => Err(strings::library_unsaved(name)),
            None => Ok(()),
        }
    }

    fn edit(
        &mut self,
        file: &Path,
        base: &Path,
        edits: &[Edit],
        expect: &Expected,
    ) -> Result<(), String> {
        let mut why: Option<String> = None;
        self.free(file)?;
        let wrote = library_attempt_on_disk(
            file,
            base,
            |text| match moves::apply_edits(text, edits, expect, base) {
                Ok(new) => Some(new),
                Err(e) => {
                    why = Some(e);
                    None
                }
            },
            // `apply_edits` has read the new text back against what it must say.
            |_, _| true,
            || Ok(()),
        );
        match wrote {
            Wrote::Done => Ok(()),
            Wrote::Nothing => Err(why.unwrap_or_else(|| "the file was not changed".to_string())),
            Wrote::Refused(why) => Err(why),
        }
    }

    /// A moved note whose links change (D-091): refused while a tab holds unsaved changes to
    /// it, then written whole, only while it says what the move read.
    fn rewrite(&mut self, file: &Path, before: &str, after: &str) -> Result<(), String> {
        self.free(file)?;
        let current = crate::library_pane::read_regular_own_path(file, before.len())
            .map_err(|e| e.to_string())?;
        if current != before.as_bytes() {
            return Err(format!(
                "{} changed while its links were rewritten",
                file.display()
            ));
        }
        mdshared_app::files::replace(file, after.as_bytes()).map_err(|e| e.to_string())
    }
}

/// A rename that never replaces a file at `to`: the one "Rename file" uses (`MoveFileExW`
/// without `MOVEFILE_REPLACE_EXISTING` on Windows, a hard link and an unlink elsewhere), with a
/// move across volumes said as `CrossesDevices`, which the core answers with a copy.
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    crate::docs::move_no_replace(from, to).map_err(|e| {
        // ERROR_NOT_SAME_DEVICE: MoveFileExW without MOVEFILE_COPY_ALLOWED does not cross.
        if cfg!(windows) && e.raw_os_error() == Some(17) {
            return std::io::Error::new(std::io::ErrorKind::CrossesDevices, e);
        }
        e
    })
}

/// The real disk, with the rename that asks the system not to replace.
pub(super) fn disk() -> Disk {
    Disk {
        rename: rename_no_replace,
    }
}

/// Recheck the worker's proof at the first disk mutation and at every carried file. Update the
/// revisions of paths the disk operation itself changes so that they remain usable for later rows.
struct CheckedDisk {
    inner: Disk,
    revisions: Revisions,
    carried: std::collections::HashSet<PathBuf>,
    copying: Option<PathBuf>,
    checked: bool,
    stale: bool,
    pictures_verified: bool,
    picture_budget: usize,
}

impl CheckedDisk {
    fn check(&mut self, from: Option<&Path>) -> std::io::Result<()> {
        let picture = from.is_some_and(|p| self.carried.contains(p));
        if !self.checked && !self.carried.is_empty() {
            self.pictures_verified = self.revisions.picture_inputs_within_limit();
        }
        if picture {
            if !self.pictures_verified || self.picture_budget == 0 {
                return Err(std::io::Error::other(PICTURE_CHECK_LIMIT));
            }
            if self.stale
                || !self
                    .revisions
                    .bindings_with_budget(&mut self.picture_budget)
            {
                return Err(std::io::Error::other(if self.picture_budget == 0 {
                    PICTURE_CHECK_LIMIT
                } else {
                    CARRY_CHANGED
                }));
            }
        } else if !self.checked {
            self.check_bindings()?;
        }
        self.checked = true;
        Ok(())
    }

    fn check_bindings(&mut self) -> std::io::Result<()> {
        if self.stale
            || !self
                .revisions
                .bindings_with_budget(&mut self.picture_budget)
        {
            return Err(std::io::Error::other(move_check_failure(
                self.picture_budget,
                PLAN_CHANGED,
            )));
        }
        Ok(())
    }

    fn changed(&mut self, paths: &[(&Path, bool)]) {
        if !self.carried.is_empty() && !self.stale {
            self.stale = !self.revisions.changed(paths, &mut self.picture_budget);
        }
    }
}

impl Files for CheckedDisk {
    fn rename_new(&mut self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.check(Some(from))?;
        let result = self.inner.rename_new(from, to);
        match &result {
            Ok(()) => {
                self.revisions.note_copied(from, to);
                self.changed(&[(from, false), (to, true)]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                self.copying = Some(from.to_owned());
            }
            Err(_) => {}
        }
        result
    }

    fn create_new(&mut self, to: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let copying = self.copying.take();
        self.check(copying.as_deref())?;
        self.inner.create_new(to, bytes)?;
        if let Some(from) = copying {
            self.revisions.note_copied(&from, to);
        }
        self.changed(&[(to, true)]);
        Ok(())
    }

    fn read(&mut self, path: &Path) -> std::io::Result<Vec<u8>> {
        crate::library_pane::read_regular_own_path(
            path,
            mdedit_core::runs::DIGEST_MAX_BYTES as usize,
        )
    }

    fn remove_file(&mut self, path: &Path) -> std::io::Result<()> {
        self.inner.remove_file(path)?;
        self.changed(&[(path, false)]);
        Ok(())
    }

    fn create_dir_all(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.checked {
            self.check_bindings()?;
        }
        let missing: Vec<_> = path
            .ancestors()
            .take_while(|p| p.symlink_metadata().is_err())
            .collect();
        self.inner.create_dir_all(path)?;
        for folder in missing {
            self.changed(&[(folder, true)]);
        }
        Ok(())
    }

    fn remove_dir(&mut self, path: &Path) -> std::io::Result<()> {
        self.inner.remove_dir(path)?;
        self.changed(&[(path, false)]);
        Ok(())
    }
}

fn picture_size_notice(outcome: &mut Outcome) {
    outcome.rows.insert(
        0,
        crate::replace_ui::OutRow::Skipped {
            name: "Carrying pictures".into(),
            why: crate::move_ui::OWNERSHIP_LIMIT.into(),
        },
    );
}

fn move_check_failure(budget: usize, changed: &'static str) -> &'static str {
    if budget == 0 {
        MOVE_CHECK_LIMIT
    } else {
        changed
    }
}

pub(super) fn check_move_snapshots(
    current: &Revisions,
    original: Option<&Revisions>,
    has_pictures: bool,
    budget: &mut usize,
) -> Result<(), String> {
    if !current.move_listings_current(budget) {
        let reason = if has_pictures {
            CARRY_CHANGED
        } else {
            PLAN_CHANGED
        };
        return Err(move_check_failure(*budget, reason).into());
    }
    if original.is_some_and(|proof| !proof.move_listings_current(budget)) {
        return Err(move_check_failure(*budget, PLAN_CHANGED).into());
    }
    Ok(())
}

impl App {
    pub(super) fn move_is_open(&self) -> bool {
        self.mover.is_some()
    }

    /// Opens `card` over the window.
    pub(super) fn move_open(&mut self, mut card: MoveCard) {
        if self.palette_open() {
            self.close_palette();
        }
        self.ui.popup = None;
        self.ui.hide_tip();
        self.ui.hover = None;
        self.ui.find_focused = false;
        let (w, h) = self.logical();
        card.resize(w, h);
        self.move_revision = None;
        self.mover = Some(card);
        self.redraw();
    }

    /// "Move the notes…" on a group's row: the plan for the group whose library file is `file`.
    /// A plan with nothing to move says why in a toast and opens nothing.
    pub(super) fn move_open_group(&mut self, file: &Path) {
        if self.move_busy || self.delete_busy {
            return;
        }
        let Some(library) = self
            .library_dir()
            .filter(|d| !d.as_os_str().is_empty() && d.is_absolute())
        else {
            self.docs.set_toast(strings::LIBRARY_NO_FOLDER);
            return;
        };
        let origin =
            super::disk_scan::WindowOrigin::of(self, super::disk_scan::ReadLane::MovePreview);
        let file = file.to_owned();
        self.move_work(move |stop| {
            let mut revisions = Revisions::default();
            let mut budget = MOVE_PREVIEW_BUDGET;
            let result = move_plan_on_disk(&library, &file, stop, &mut revisions, &mut budget)
                .map(|plan| Box::new((plan, revisions)));
            MoveWork::Plan(origin, library, result)
        });
    }

    fn move_work(&mut self, work: impl FnOnce(&AtomicBool) -> MoveWork + Send + 'static) {
        self.move_job = None;
        let wake = self.docs.waker();
        match self
            .move_worker
            .start("move-notes", move || wake(Wake::MoveNotes), work)
        {
            Ok(job) => self.move_job = Some(job),
            Err(e) => self
                .docs
                .fail_toast(&format!("Could not check the move: {e}")),
        }
        #[cfg(test)]
        if self.move_wait_in_test
            && let Some(answer) = self.move_job.take().and_then(|job| job.wait())
        {
            self.move_answer(answer);
        }
    }

    pub(super) fn move_take(&mut self) {
        if let Some(answer) = self.move_job.as_ref().and_then(Scan::take) {
            self.move_job = None;
            self.move_answer(answer);
        } else if self
            .move_progress
            .as_ref()
            .is_some_and(|p| p.load(Ordering::Acquire))
            && let Some(card) = self.mover.as_mut()
        {
            card.progress = Some(MOVING);
            card.tick += 1;
            self.redraw();
        }
    }

    fn move_answer(&mut self, answer: MoveWork) {
        match answer {
            MoveWork::Plan(origin, library, result) => {
                if !origin.current(self, super::disk_scan::ReadLane::MovePreview)
                    || self.library_dir().as_ref() != Some(&library)
                    || self.ui.settings.is_some()
                    || self.ui.dialog.is_some()
                    || self.plan_card_held()
                    || self.task_is_open()
                    || self.ai_panel_open()
                {
                    return;
                }
                match result {
                    Ok(checked) => {
                        let (plan, revisions) = *checked;
                        let mut card = MoveCard::new(plan);
                        card.ownership_limit_hit = revisions.ownership_limit_hit;
                        self.move_open(card);
                        self.move_revision = Some(Arc::new(revisions));
                    }
                    Err(why) => self.docs.fail_toast(&why),
                }
            }
            MoveWork::Apply(origin, result) => {
                self.move_busy = false;
                self.move_progress = None;
                if !origin.current(self, super::disk_scan::ReadLane::WorkflowWrite) {
                    self.move_close();
                    self.library_after_disk_change(None, u64::MAX);
                    self.workflow_refresh_tabs();
                    self.docs
                        .set_toast("The move finished for the previous view.");
                    self.resume_disk_exit();
                    return;
                }
                self.move_finish(result.map(|result| *result));
                self.resume_disk_exit();
            }
        }
        self.redraw();
    }

    pub(super) fn move_close(&mut self) {
        if self.move_busy {
            return;
        }
        self.move_job = None;
        self.move_revision = None;
        self.mover = None;
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    fn move_act(&mut self, act: MAct) {
        match act {
            MAct::Close => self.move_close(),
            MAct::Move => self.move_write(),
            MAct::Nothing => {}
        }
        self.redraw();
    }

    pub(super) fn move_key(&mut self, key: crate::keys::Key) {
        if self.move_busy {
            return;
        }
        let mods = self.mods;
        let Some(card) = self.mover.as_mut() else {
            return;
        };
        let act = card.key(&key, mods);
        self.move_act(act);
    }

    pub(super) fn move_pointer(&mut self, x: f32, y: f32) {
        if let Some(card) = self.mover.as_mut() {
            card.pointer(x, y);
        }
        self.redraw();
    }

    pub(super) fn move_press(&mut self) {
        if self.move_busy {
            return;
        }
        let (x, y) = self.ui.mouse;
        if let Some(card) = self.mover.as_mut() {
            card.press(x, y);
        }
        self.redraw();
    }

    pub(super) fn move_release(&mut self) {
        if self.move_busy {
            return;
        }
        let (x, y) = self.ui.mouse;
        let Some(card) = self.mover.as_mut() else {
            return;
        };
        let act = card.release(x, y);
        self.move_act(act);
    }

    pub(super) fn move_wheel(&mut self, dy: f32) {
        if let Some(card) = self.mover.as_mut() {
            card.wheel(dy);
        }
        self.redraw();
    }

    /// Move: everything that can be refused is refused first, and the card stays open with the
    /// reason; then the files move, the card closes, the library is read again and the report
    /// takes the results panel.
    pub(super) fn move_write(&mut self) {
        self.move_commit(revalidate_move);
    }

    #[cfg(test)]
    pub(super) fn move_write_checked(&mut self, checked: Result<Revisions, String>) {
        self.move_commit(move |_, _, _| checked);
    }

    pub(super) fn move_commit(
        &mut self,
        validate: impl FnOnce(&MoveRequest, &AtomicBool, &mut usize) -> Result<Revisions, String>
        + Send
        + 'static,
    ) {
        if self.move_job.is_some() || self.disk_busy() {
            return;
        }
        let Some(card) = self.mover.as_mut() else {
            return;
        };
        if card.demo {
            card.refusal = Some("A demonstration of the move card: it moves nothing.".into());
            card.tick += 1;
            return;
        }
        let req = card.plan.request();
        card.progress = Some(CHECKING);
        card.pressed = None;
        card.drag = None;
        card.tick += 1;
        let original = self.move_revision.clone();
        let revision = self.library_read_revision;
        let mut gate = MovesGate::from_window(self);
        let progress = Arc::new(AtomicBool::new(false));
        let started = progress.clone();
        let wake = self.docs.waker();
        self.move_busy = true;
        self.move_progress = Some(progress);
        let origin =
            super::disk_scan::WindowOrigin::of(self, super::disk_scan::ReadLane::WorkflowWrite);
        self.move_work(move |stop| {
            let result = (|| {
                let mut picture_budget = MOVE_CHECK_BUDGET;
                let revisions = validate(&req, stop, &mut picture_budget)?;
                check_move_snapshots(
                    &revisions,
                    original.as_deref(),
                    req.rows.iter().any(|row| row.carry.is_some()),
                    &mut picture_budget,
                )?;
                // The pinned writer repeats preflight. The next toolkit can consume the proof here.
                started.store(true, Ordering::Release);
                wake(Wake::MoveNotes);
                let carried = req
                    .rows
                    .iter()
                    .flat_map(|row| row.carry.iter())
                    .flat_map(|carry| &carry.files)
                    .map(|file| file.from.clone())
                    .collect();
                let mut files = CheckedDisk {
                    inner: disk(),
                    revisions,
                    carried,
                    copying: None,
                    checked: false,
                    stale: false,
                    pictures_verified: false,
                    picture_budget,
                };
                let report = moves::write(&req, &mut gate, &mut files);
                if let Some(why) = &report.start_error {
                    return Err(why
                        .strip_prefix("The run could not start: ")
                        .unwrap_or(why)
                        .to_owned());
                }
                let destinations = report
                    .moved
                    .iter()
                    .chain(&report.carried)
                    .map(|(from, to)| {
                        (from.clone(), mdshared_app::paths::canonical_or_absolute(to))
                    })
                    .collect();
                Ok(Box::new(AppliedMove {
                    report,
                    revision,
                    read: crate::library_pane::read_library_for_commit(&req.library),
                    destinations,
                }))
            })()
            .map_err(|why: String| format!("The move could not start: {why}"));
            MoveWork::Apply(origin, result)
        });
        if self.move_busy && self.move_job.is_none() {
            self.move_busy = false;
            self.move_progress = None;
            if let Some(card) = self.mover.as_mut() {
                card.progress = None;
                card.tick += 1;
            }
        }
        self.redraw();
    }

    fn move_finish(&mut self, report: Result<AppliedMove, String>) {
        let Some(mut card) = self.mover.take() else {
            return;
        };
        card.progress = None;
        let AppliedMove {
            report,
            read,
            destinations,
            revision,
        } = match report {
            Ok(result) => result,
            Err(why) => {
                // Nothing moved: the card stays, with every tick, and the reason.
                self.docs.set_toast(&why);
                card.refusal = Some(why);
                card.tick += 1;
                self.mover = Some(card);
                return;
            }
        };
        let kept: Vec<(PathBuf, String)> = card
            .plan
            .rows
            .iter()
            .filter(|r| !r.ticked)
            .map(|r| {
                (
                    r.from.clone(),
                    if r.verdict.blocked() {
                        r.verdict.text()
                    } else {
                        "not ticked".to_string()
                    },
                )
            })
            .collect();
        self.move_revision = None;
        for (from, to) in destinations {
            self.docs.follow_resolved_move(&from, &to);
        }
        self.library_after_disk_change(read, revision);
        let bases = crate::move_ui::bases(&card.plan);
        let mut outcome = Outcome::moved(&report, &bases, &kept);
        if card.ownership_limit_hit {
            picture_size_notice(&mut outcome);
        }
        self.show_workflow_outcome(outcome);
        self.redraw();
    }

    /// Tabs open on a file that moved follow it, so they do not show it as gone.
    fn follow_moves(&mut self, moved: &[(PathBuf, PathBuf)]) {
        for (from, to) in moved {
            self.docs
                .follow_resolved_move(from, &mdshared_app::paths::canonical_or_absolute(to));
        }
    }

    // ---- undo, from "AI runs…" ----

    /// The question before undoing a move: what goes back and what stays.
    pub(super) fn move_undo_ask(&mut self, path: PathBuf, record: &Record, library: &Path) {
        let plan = moves::prepare(record, library);
        if let Some(why) = &plan.refusal {
            self.docs.set_toast(why);
        }
        self.ui.runs.asked = Some(crate::ui::UndoApproval {
            run: path.clone(),
            record: record.clone(),
            plan: mdedit_core::runs::UndoPlan::default(),
            permanent: Vec::new(),
            revision: None,
        });
        self.ui.runs.undo = Some((path, plan.sentence(), plan.acts()));
        self.open_dialog(DialogKind::RunUndo);
    }

    /// Whether the answer still holds: the record is the one the question was asked of, and
    /// undo would do now exactly what the question said then.
    pub(super) fn move_undo_approved(
        &self,
        path: &Path,
        approval: &crate::ui::UndoApproval,
        record: &Record,
        library: &Path,
    ) -> bool {
        let now = moves::prepare(record, library);
        approval.record == *record
            && self.ui.runs.undo.as_ref().is_some_and(|(run, said, can)| {
                same_path(run, path) && *can == now.acts() && *said == now.sentence()
            })
    }

    /// The answer: the move run the other way, through the same gate.
    pub(super) fn move_undo(&mut self, path: PathBuf, record: &Record, library: &Path) {
        let report = {
            let mut gate = MovesGate::from_window(self);
            moves::undo(&path, record, library, &mut gate, &mut disk())
        };
        self.ui.dialog = None;
        self.ui.runs.undo = None;
        if let Some(why) = &report.start_error {
            self.docs.set_toast(why);
        }
        self.follow_moves(&report.moved);
        self.follow_moves(&report.carried);
        self.library_changed();
        let from = record.moved.as_ref().and_then(|m| m.library_from.clone());
        let mut bases: Vec<&Path> = vec![&record.group.home];
        if let Some(from) = &from {
            bases.push(from);
        }
        bases.push(library);
        self.show_outcome(Outcome::move_undone(&report, &bases));
        self.redraw();
    }

    /// `--move-demo NAME`: the card over a plan made in the program, or the results panel after
    /// a move. Nothing is read or written: the folders are made up, and the card refuses to move.
    pub(super) fn move_demo(&mut self, name: &str) -> bool {
        if matches!(name, "checking" | "moving")
            && let Some(mut card) = crate::move_ui::demo("move")
        {
            card.progress = Some(if name == "checking" { CHECKING } else { MOVING });
            self.move_open(card);
            return true;
        }
        if matches!(
            name,
            "ownership-changed" | "listing-changed" | "apply-check-limit"
        ) {
            if let Some(mut card) = crate::move_ui::demo("move") {
                let why = match name {
                    "ownership-changed" => CARRY_CHANGED,
                    "apply-check-limit" => MOVE_CHECK_LIMIT,
                    _ => PLAN_CHANGED,
                };
                card.refusal = Some(format!("The move could not start: {why}"));
                self.move_open(card);
                return true;
            }
            return false;
        }
        if matches!(
            name,
            "results" | "picture-check-limit" | "picture-size-report"
        ) {
            let plan = if name == "picture-size-report" {
                crate::move_ui::demo_picture_size_limit()
            } else {
                crate::move_ui::demo_plan()
            };
            let library = plan.library.clone();
            let ticked: Vec<&moves::Row> = plan.rows.iter().filter(|r| r.ticked).collect();
            let mut report = moves::Report {
                record_path: Some(
                    library
                        .join(runs::RUNS_DIR)
                        .join("2026-11-22T09-30-00Z-move.json"),
                ),
                moved: ticked
                    .iter()
                    .map(|r| (r.from.clone(), r.to.clone()))
                    .collect(),
                edited: vec![library.join("Work.md")],
                lines: ticked.len(),
                carried: ticked
                    .iter()
                    .flat_map(|r| r.carry.iter().flat_map(|c| &c.files))
                    .map(|c| (c.from.clone(), c.to.clone()))
                    .collect(),
                rewritten: ticked
                    .iter()
                    .filter(|r| r.carry.as_ref().is_some_and(|c| c.rewrites > 0))
                    .map(|r| r.to.clone())
                    .collect(),
                links: ticked
                    .iter()
                    .filter_map(|r| r.carry.as_ref())
                    .map(|c| c.rewrites)
                    .sum(),
                emptied: plan
                    .group
                    .as_ref()
                    .map(|g| vec![g.home.join("Inbox"), g.home.join("Misc")])
                    .unwrap_or_default(),
                closed: true,
                ..Default::default()
            };
            if name == "picture-check-limit" {
                let path = report
                    .carried
                    .pop()
                    .map_or_else(|| library.join("Work/Inbox/diagram.png"), |(path, _)| path);
                report.moved.truncate(1);
                report.lines = 1;
                report.carried.clear();
                report.rewritten.clear();
                report.links = 0;
                report.emptied.clear();
                report.failed.push(runs::Failure {
                    path,
                    why: PICTURE_CHECK_LIMIT.into(),
                });
            }
            let kept: Vec<(PathBuf, String)> = plan
                .rows
                .iter()
                .filter(|r| !r.ticked)
                .map(|r| {
                    (
                        r.from.clone(),
                        if r.verdict.blocked() {
                            r.verdict.text()
                        } else {
                            "not ticked".to_string()
                        },
                    )
                })
                .collect();
            let bases = crate::move_ui::bases(&plan);
            let mut outcome = Outcome::moved(&report, &bases, &kept);
            if name == "picture-size-report" {
                picture_size_notice(&mut outcome);
            }
            self.show_outcome(outcome);
            self.redraw();
            return true;
        }
        match crate::move_ui::demo(name) {
            Some(card) => {
                self.move_open(card);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod picture_checks {
    use super::*;

    #[test]
    fn apply_checks_later_pictures_without_rereading_note_contents_and_bounds_stats() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("note.md");
        let first = dir.path().join("first.png");
        let second = dir.path().join("second.png");
        let text = b"![first](first.png) ![second](second.png)";
        std::fs::write(&note, text).unwrap();
        let mut revisions = Revisions::default();
        revisions.watch(&note).unwrap();
        revisions.note_bytes(&note, text);
        let picture_budget = 2;
        let mut files = CheckedDisk {
            inner: disk(),
            revisions,
            carried: [first.clone(), second.clone()].into_iter().collect(),
            copying: None,
            checked: false,
            stale: false,
            pictures_verified: false,
            picture_budget,
        };
        assert!(files.check(Some(&first)).is_ok());
        disk_scan::DURING_HASH.set(Some(Box::new(|| {
            panic!("Apply reread the ownership notes")
        })));
        assert!(files.check(Some(&second)).is_ok());
        assert!(
            files
                .check(Some(&second))
                .unwrap_err()
                .to_string()
                .contains("work limit")
        );
        assert!(disk_scan::DURING_HASH.take().is_some());
    }
    #[test]
    fn the_move_ownership_scan_charges_each_carried_picture_comparison() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let home = dir.path().join("Work");
        let inbox = home.join("Inbox");
        std::fs::create_dir(&library).unwrap();
        std::fs::create_dir_all(&inbox).unwrap();
        let group = library.join("Work.md");
        let note = inbox.join("note.md");
        std::fs::write(inbox.join("a.png"), b"a").unwrap();
        std::fs::write(inbox.join("b.png"), b"b").unwrap();
        std::fs::write(
            &group,
            format!(
                "# Work\nhome: {}\n\n## Projects\n\n- [Note](<{}>)\n",
                super::super::library_write_tests::slash(&home),
                super::super::library_write_tests::slash(&note)
            ),
        )
        .unwrap();

        let remaining = |order: [&str; 3]| {
            let text = order
                .map(|name| format!("![Picture]({name}.png)\n"))
                .concat();
            std::fs::write(&note, text).unwrap();
            let mut budget = 100;
            let plan = move_plan_on_disk(
                &library,
                &group,
                &AtomicBool::new(false),
                &mut Revisions::default(),
                &mut budget,
            )
            .unwrap();
            assert_eq!(plan.rows[0].carry.as_ref().unwrap().files.len(), 2);
            budget
        };
        // The second order puts the repeatedly linked picture second in the carry list.
        // Finding it takes one extra comparison in each of the two searches.
        assert_eq!(remaining(["a", "b", "a"]) - remaining(["b", "a", "a"]), 2);
    }

    #[test]
    fn picture_checks_charge_non_markdown_entries_on_each_scan() {
        let dir = tempfile::tempdir().unwrap();
        let picture = dir.path().join("first.png");
        for i in 0..20 {
            std::fs::write(dir.path().join(format!("{i}.png")), b"").unwrap();
        }
        let mut revisions = Revisions::default();
        let mut setup_budget = usize::MAX;
        assert!(
            revisions
                .watch_directory(dir.path(), &mut setup_budget)
                .unwrap()
                .is_empty()
        );
        let mut files = CheckedDisk {
            inner: disk(),
            revisions,
            carried: [picture.clone()].into_iter().collect(),
            copying: None,
            checked: false,
            stale: false,
            pictures_verified: false,
            picture_budget: 23,
        };
        assert!(files.check(Some(&picture)).is_ok());
        assert_eq!(files.picture_budget, 2);
        assert_eq!(
            files.check(Some(&picture)).unwrap_err().to_string(),
            PICTURE_CHECK_LIMIT
        );
    }
    #[test]
    fn move_apply_charges_both_snapshots_and_the_first_directory_check() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("picture.png"), b"").unwrap();
        let mut revisions = Revisions::default();
        let mut setup_budget = usize::MAX;
        revisions
            .watch_directory(dir.path(), &mut setup_budget)
            .unwrap();
        let original = revisions.clone();
        let mut too_small_for_the_second_scan = 3;
        assert_eq!(
            check_move_snapshots(
                &revisions,
                Some(&original),
                true,
                &mut too_small_for_the_second_scan
            ),
            Err(MOVE_CHECK_LIMIT.into())
        );
        let mut budget = 5;
        check_move_snapshots(&revisions, Some(&original), true, &mut budget).unwrap();
        assert_eq!(budget, 1);
        let folder = dir.path().join("new");
        let mut files = CheckedDisk {
            inner: disk(),
            revisions,
            carried: Default::default(),
            copying: None,
            checked: false,
            stale: false,
            pictures_verified: false,
            picture_budget: budget,
        };
        assert_eq!(
            files.create_dir_all(&folder).unwrap_err().to_string(),
            MOVE_CHECK_LIMIT
        );
        assert!(!folder.exists());
    }
}
