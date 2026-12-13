//! "Add a folder to the library…" (`docs/ai-library-plan.md` 5.7, phase 4a) as the window hosts it:
//! `mdedit_core::import` is the walk and the plan, `import_ui.rs` is the card, `import_draw.rs`
//! draws it. The card is drawn over everything, as the split's plan card and the move card are,
//! and takes every key, pointer and wheel event while it is open; the plan card's routes in
//! `app/plan.rs` hand them here.
//!
//! What "Add the files" writes is one library file: the group's. When the library has no group of
//! that name the file is made whole, its heading, its `home:` line and its links, by one
//! exclusive create; into a group it has, the links go in in one atomic write through the
//! window's own gate ([`App::library_attempt_at`]), which refuses a library file that is open with
//! unsaved changes, reads it again, checks the result and writes it at once. Nothing of the
//! owner's is copied, moved, renamed or deleted, and no record is written: an import creates no
//! file of its own (D-111).

use super::library_write::{Wrote, file_stem_for};
use super::*;
use crate::commands::strings;
use crate::import_ui::{Act as IAct, ImportCard};
use crate::library_pane::{RowId, key_of};
use crate::ui::PaneFace;
use mdedit_core::import;
use mdedit_core::runs;
use mdshared_app::library;

pub(super) struct PreparedImport {
    plan: import::Plan,
    unlinkable: Vec<PathBuf>,
    library_left_out: bool,
}

impl App {
    pub(super) fn import_is_open(&self) -> bool {
        self.importer.is_some()
    }

    /// Opens `card` over the window.
    pub(super) fn import_open(&mut self, mut card: ImportCard) {
        if self.palette_open() {
            self.close_palette();
        }
        self.ui.popup = None;
        self.ui.hide_tip();
        self.ui.hover = None;
        self.ui.find_focused = false;
        let (w, h) = self.logical();
        card.resize(w, h);
        self.importer = Some(card);
        if self.importer.as_ref().is_some_and(|c| !c.demo) {
            self.import_ai_refresh();
        }
        self.caret_reset();
        self.redraw();
    }

    /// "Add a folder to the library…": a folder picker, then the folder is read on its own thread
    /// and the plan opens when it is. While a folder is being read, the command stops that read
    /// instead, which is how a folder far larger than it looked is given up on (audit 4, C8).
    pub(super) fn import_choose_folder(&mut self) {
        if let Some(job) = self.import_job.take() {
            job.cancel();
            self.import_origin = None;
            let dir = self.import_dir.take();
            self.docs.fail_toast(&format!(
                "Stopped: {} is not added to the library.",
                dir.as_deref()
                    .map(import::shown)
                    .unwrap_or_else(|| "the folder".to_string())
            ));
            return;
        }
        let start = self.start_dir();
        #[cfg(windows)]
        if let Some(dir) = platform::pick_folder(start.as_deref()) {
            self.import_folder_picked(dir);
        }
        #[cfg(not(windows))]
        if !self.dialog_busy {
            self.dialog_busy = true;
            let wake = self.docs.waker();
            platform::pick_folder_async(start.as_deref(), move |dir| {
                wake(Wake::Dialog(Picked::ImportFolder(dir)));
            });
        }
    }

    /// The folder picker answered: the folder is walked on a thread of its own, because a folder
    /// of thousands of files is seconds of reading.
    pub(super) fn import_folder_picked(&mut self, dir: PathBuf) {
        let Some(library) = self
            .library_dir()
            .filter(|d| !d.as_os_str().is_empty() && d.is_absolute())
        else {
            self.docs.fail_toast(strings::LIBRARY_NO_FOLDER);
            return;
        };
        if dir == library {
            self.docs.fail_toast(strings::LIBRARY_HOME_IS_LIBRARY);
            return;
        }
        let origin = super::disk_scan::WindowOrigin::of(self, super::disk_scan::ReadLane::Import);
        self.docs.set_toast(&format!(
            "Reading the files in {}\u{2026} \u{201c}Add a folder to the library\u{2026}\u{201d} again stops it.",
            import::shown(&dir)
        ));
        let wake = self.docs.waker();
        let reading = dir.clone();
        let into = library.clone();
        let job = mdshared_app::job::Job::start(
            move || wake(Wake::Import),
            move |cancel, _progress| prepare_import(&reading, &into, &|| cancel.cancelled()),
        );
        match job {
            Ok(job) => {
                self.import_job = Some(job);
                self.import_dir = Some(dir);
                self.import_origin = Some(origin);
            }
            Err(why) => self
                .docs
                .fail_toast(&format!("Could not check the folder: {why}")),
        }
    }

    /// The walk on its thread has finished: its plan opens, or the reason it cannot is said.
    /// While another card or dialog is over the window the plan waits for it to close, rather
    /// than open a second card over the first (audit 4, C8); the event loop asks again after
    /// every event.
    pub(super) fn import_take(&mut self) {
        let Some(job) = self.import_job.as_ref() else {
            return;
        };
        if self.import_held() {
            return;
        }
        let Some(walked) = job.take() else {
            return;
        };
        self.import_job = None;
        self.import_dir = None;
        if !self
            .import_origin
            .take()
            .is_some_and(|origin| origin.current(self, super::disk_scan::ReadLane::Import))
        {
            self.docs
                .set_toast("The notes library or view changed. Add the folder again.");
            self.redraw();
            return;
        }
        match walked {
            Ok(prepared) => {
                let mut card = ImportCard::new(prepared.plan);
                card.unlinkable = prepared.unlinkable;
                card.library_left_out = prepared.library_left_out;
                self.import_open(card);
            }
            Err(why) => self.docs.fail_toast(&why),
        }
    }

    /// Something the import card would open over, and must not: Settings, a plan, move, import
    /// or note card, the AI's panel, the task window, a dialog.
    fn import_held(&self) -> bool {
        self.ui.settings.is_some()
            || self.plan_is_open()
            || self.ai_panel_open()
            || self.task_is_open()
            || self.ui.dialog.is_some()
    }

    pub(super) fn import_close(&mut self) {
        self.ai.cancel_sort();
        self.docs.ai_status = None;
        self.importer = None;
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    fn import_act(&mut self, act: IAct) {
        match act {
            IAct::Close => self.import_close(),
            IAct::Write => self.import_write(),
            IAct::SortAsk => self.import_sort_ask(),
            IAct::SortStart => self.import_sort_start(),
            IAct::SortStop => self.import_sort_stop(),
            IAct::SortBack => self.import_sort_back(),
            IAct::Settings => self.ai_open_settings(),
            IAct::Nothing => {}
        }
        self.redraw();
    }

    pub(super) fn import_key(&mut self, key: crate::keys::Key, typed: Option<&str>) {
        let mods = self.mods;
        let Some(card) = self.importer.as_mut() else {
            return;
        };
        let act = card.key(&key, mods, typed);
        self.caret_reset();
        self.import_act(act);
    }

    pub(super) fn import_pointer(&mut self, x: f32, y: f32) {
        if let Some(card) = self.importer.as_mut() {
            card.pointer(x, y);
        }
        self.redraw();
    }

    pub(super) fn import_press(&mut self) {
        let (x, y) = self.ui.mouse;
        if let Some(card) = self.importer.as_mut() {
            card.press(x, y);
        }
        self.redraw();
    }

    pub(super) fn import_release(&mut self) {
        let (x, y) = self.ui.mouse;
        let Some(card) = self.importer.as_mut() else {
            return;
        };
        let act = card.release(x, y);
        self.import_act(act);
    }

    pub(super) fn import_wheel(&mut self, dy: f32) {
        if let Some(card) = self.importer.as_mut() {
            card.wheel(dy);
        }
        self.redraw();
    }

    /// "Add the files": everything that can be refused is refused first, and the card stays open
    /// with the reason; then the links are written in one go and the pane opens on the group.
    pub(super) fn import_write(&mut self) {
        if self.disk_busy() {
            return;
        }
        if !self.split_runs_inline()
            && self.args.shot.is_none()
            && let Err(why) = self.split_worker.ensure("write-split")
        {
            self.docs
                .fail_toast(&format!("Could not start adding the folder: {why}"));
            return;
        }
        let Some(mut card) = self.importer.take() else {
            return;
        };
        let refusal = if card.demo {
            Some("A demonstration of the import card: it writes nothing.")
        } else if self.library_dir().as_ref() != Some(&card.plan.library) {
            Some("The notes library changed. Add the folder again.")
        } else {
            None
        };
        if let Some(why) = refusal {
            card.refusal = Some(why.into());
            card.tick += 1;
            self.importer = Some(card);
            self.redraw();
            return;
        }
        let unsaved = self.undo_unsaved_paths();
        let revision = self.library_read_revision;
        let work = move || {
            let result = import_links(&card.plan, &unsaved);
            let read = crate::library_pane::read_library_for_commit(&card.plan.library);
            super::plan_write::SplitWork::ListingEdited(Box::new(move |app, present| {
                app.library_after_disk_change(read.filter(|_| present), revision);
                app.workflow_refresh_tabs();
                match result {
                    Ok((added, warning)) => {
                        if present && let Some(first) = card.plan.notes.iter().find(|n| n.ticked) {
                            app.open_imported(&card.plan.group_file, &first.sections, &first.path);
                        }
                        if let Some(warning) = warning {
                            app.docs.fail_toast(&warning);
                        } else {
                            let count = if added == 1 {
                                "1 file is".into()
                            } else {
                                format!("{added} files are")
                            };
                            app.docs.set_toast(&format!(
                                "{count} in the library under “{}”.",
                                card.plan.group_name
                            ));
                        }
                    }
                    Err(why) => {
                        app.docs.fail_toast(&why);
                        if present {
                            card.refusal = Some(why);
                            card.tick += 1;
                            app.importer = Some(card);
                        }
                    }
                }
                app.redraw();
            }))
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            if let super::plan_write::SplitWork::ListingEdited(deliver) = work() {
                deliver(self, true);
            }
        } else if self.start_split_work(work) {
            self.docs.set_toast("Adding the folder's files…");
        }
        self.redraw();
    }

    /// The pane opens on the group the import wrote into, its cursor on the first note added.
    fn open_imported(&mut self, file: &Path, sections: &[String], note: &Path) {
        self.ui.panes.files = true;
        self.ui.set_pane_face(PaneFace::Notes);
        self.ui.library.unfold_to(file, sections);
        self.library_build();
        self.ui
            .library
            .follow(RowId::note(key_of(file, sections), note.to_path_buf()));
    }

    /// A scheme name being typed takes the input method's composing text, like the plan's.
    pub(super) fn import_preedit(&mut self, pre: Option<mdshared_ui::textfield::Preedit>) -> bool {
        let Some(card) = self.importer.as_mut() else {
            return false;
        };
        card.tick += 1;
        card.edit.as_mut().is_some_and(|f| f.set_preedit(pre))
    }

    /// `--plan-demo folder…`: the card over a plan made in the program. Nothing is read or
    /// written, and the card refuses to add.
    pub(super) fn import_demo(&mut self, name: &str) -> bool {
        match crate::import_ui::demo(name) {
            Some(card) => {
                self.import_open(card);
                true
            }
            None => false,
        }
    }
}

/// Whether the folder `folder` is the group's folder `home` or inside it, as the disk has them.
fn import_links(
    plan: &import::Plan,
    unsaved: &[PathBuf],
) -> Result<(usize, Option<String>), String> {
    if let Some(why) = plan.problem() {
        return Err(why);
    }
    let library = plan.library.clone();
    if library.as_os_str().is_empty() || !library.is_absolute() {
        return Err(strings::LIBRARY_NO_FOLDER.to_string());
    }
    if let Some(file) = unsaved
        .iter()
        .find(|path| crate::recycle::same_file(path, &plan.group_file))
    {
        return Err(strings::library_unsaved(&file.display().to_string()));
    }
    let links = plan.links();
    let group_text = if plan.group_new {
        if plan.group_file.exists() {
            return Err(format!(
                "{} is in the library folder already.",
                import::shown(&plan.group_file)
            ));
        }
        let group_count = super::plan_write::library_files(&library)
            .map_err(|e| format!("The library could not be checked in full: {e}."))?;
        if group_count >= library::MAX_FILES {
            return Err(format!(
                "The library already holds its {} files.",
                library::MAX_FILES
            ));
        }
        let text = plan
            .group_text()
            .ok_or_else(|| "The group's name cannot be a heading.".to_string())?;
        let read = library::parse(&text, &library);
        if read.name.as_deref().map(str::trim) != Some(plan.group_name.trim())
            || read.home.is_none()
        {
            return Err(format!(
                "{} would not read back as its notes.",
                import::shown(&plan.group_file)
            ));
        }
        Some(text)
    } else {
        // As File them reads it: without a byte order mark, which the writer keeps, so the
        // run's record holds the text exactly as the links were added to it.
        match super::library_write::library_text(&plan.group_file) {
            Ok((text, _)) => Some(text),
            Err(e) => {
                return Err(format!(
                    "{} could not be read: {e}",
                    import::shown(&plan.group_file)
                ));
            }
        }
    };
    // The dry run, before the library file is made: the links exactly as the write would put
    // them, against the file as it reads now.
    let before = group_text.unwrap_or_default();
    let new = runs::with_links_added(&before, &links);
    let old = library::parse(&before, &library);
    // The group's folder as its file names it now, which may not be what it named when the
    // card opened (audit 4, C4).
    if !plan.group_new
        && let Some(home) = old.home.as_deref()
        && !home_holds(home, &plan.folder)
    {
        return Err(import::home_apart_reason(&plan.group_name, home));
    }
    if !runs::check_links_added(&old, &library::parse(&new, &library), &links, &library) {
        return Err(format!(
            "{} would not read back as its old notes plus the new ones.",
            import::shown(&plan.group_file)
        ));
    }
    if plan.group_new {
        // The whole file in one exclusive create, its heading, its `home:` line and its
        // links: no moment holds a group with no notes, and a file that took the name since
        // is left alone (audit 4, C9).
        let made = (|| {
            std::fs::create_dir_all(&library)?;
            let _lock =
                super::library_write::coordinated(|| library::LibraryLock::try_acquire(&library))?;
            mdshared_app::files::create_new(&plan.group_file, new.as_bytes())
        })();
        return match made {
            Ok(()) => Ok((links.len(), import_record(plan, &links, &before, true))),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                Err(super::library_write::library_io_notice(e))
            }
            Err(e) => Err(format!(
                "{} could not be made: {e}",
                import::shown(&plan.group_file)
            )),
        };
    }
    let wrote = super::library_write::library_attempt_on_disk(
        &plan.group_file,
        &library,
        |text| (text == before).then(|| new.clone()),
        |old, new| runs::check_links_added(old, new, &links, &library),
        || Ok(()),
    );
    match wrote {
        Wrote::Done => Ok((links.len(), import_record(plan, &links, &before, false))),
        Wrote::Nothing => Err("The library file was not changed.".to_string()),
        Wrote::Refused(why) => Err(why),
    }
}

/// The import's record, a run of links, so "AI runs…" can undo it (the pictures plan,
/// section 14): made after the links are in, since a run of links leaves nothing half made.
/// A record that cannot be written leaves the links, and the import is not undone by it.
fn import_record(
    plan: &import::Plan,
    links: &[runs::Link],
    before: &str,
    made: bool,
) -> Option<String> {
    let group = runs::Group {
        name: plan.group_name.clone(),
        file: plan.group_file.clone(),
        created: made,
        home: plan.folder.clone(),
    };
    runs::links_record(&plan.library, "", group, links, before)
        .err()
        .map(|e| {
            format!(
                "The folder's notes are in, but the run's record could not be written ({e}), so \
             AI runs\u{2026} cannot undo it."
            )
        })
}

fn prepare_import(
    dir: &Path,
    library: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<PreparedImport, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    if super::library_write::same_folder(dir, library) {
        return Err(strings::LIBRARY_HOME_IS_LIBRARY.to_string());
    }
    let walked = import::walk_for(dir, library, stopped);
    if stopped() {
        return Err("The folder check was stopped.".into());
    }
    let read = crate::library_pane::read_library_for_commit(library)
        .ok_or_else(|| "The notes library changed while it was read. Try again.".to_owned())?;
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.trim().is_empty() {
        return Err("That folder has no name to give the group.".to_string());
    }
    let group = read
        .library
        .groups
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(&name))
        .cloned();
    let (group_file, entries, listed) = match &group {
        Some(g) => (g.file.clone(), g.entries.len(), import::listed(&g.entries)),
        None => {
            let Some(stem) = file_stem_for(&name) else {
                return Err(format!(
                    "\u{201c}{name}\u{201d} cannot be a library file's name."
                ));
            };
            (library.join(format!("{stem}.md")), 0, Vec::new())
        }
    };
    if group.is_none() && group_file.exists() {
        return Err(format!(
            "{} is in the library folder and is not one of its files. Rename it first.",
            import::shown(&group_file)
        ));
    }
    // A group of that name that keeps its notes in another folder is not this folder's: the
    // links would sit outside the group's home (DESIGN 81; audit 4, C4).
    let group_home = group.as_ref().and_then(|g| g.home.clone());
    let home_apart = group_home
        .as_deref()
        .is_some_and(|home| !home_holds(home, dir));
    let at = import::Where {
        root: library,
        group: group.as_ref().map(|g| (g.name.as_str(), g.file.as_path())),
        group_home: group_home.as_deref(),
        home_apart,
        new_file: group_file,
        entries,
        listed: &listed,
    };
    Ok(PreparedImport {
        unlinkable: walked.unlinkable.clone(),
        library_left_out: walked.library_left_out,
        plan: import::plan(walked, dir, at),
    })
}

fn home_holds(home: &Path, folder: &Path) -> bool {
    use mdshared_app::paths::comparable;
    let home = comparable(home);
    comparable(folder)
        .ancestors()
        .any(|above| mdshared_app::paths::same_path(above, &home))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import_ui::IHit;

    #[test]
    fn focus_loss_cancels_an_import_button() {
        let mut a = super::super::files_tests::app();
        assert!(a.import_demo("folder"));
        a.compose();
        let card = a.importer.as_ref().unwrap();
        let (_, rect) = card
            .spots
            .iter()
            .find(|(hit, _)| *hit == IHit::Add)
            .unwrap();
        a.ui.mouse = (rect.cx(), rect.cy());
        a.import_press();
        assert_eq!(a.importer.as_ref().unwrap().pressed, Some(IHit::Add));

        a.on_window_event(WindowEvent::Focused(false));
        assert!(a.importer.as_ref().unwrap().pressed.is_none());
    }
}
