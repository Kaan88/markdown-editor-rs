//! The plan screen as the window hosts it (the screen and its drawing are `mdshared_ui::plan`):
//! it is drawn over everything, as the palette and the AI panels are, and while it is open it
//! takes every key, pointer and wheel event. It writes nothing: "Write the notes" records that it
//! was pressed.
//!
//! Escape on a plan the owner has changed does not lose it: the screen is parked, and
//! [`App::plan_show`] brings the same plan back.

use super::*;
use crate::keys::Key as PlanKey;
use crate::plan_ui::{Act, Dest, Init, PlanScreen, headings_of, split_reader};
use mdedit_core::encoding::Encoding;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) type Found = HashMap<PathBuf, Option<crate::plan_ui::Found>>;
pub(super) type SplitFound = Rc<RefCell<Found>>;
pub(super) type SplitFoundRef = std::rc::Weak<RefCell<Found>>;
pub(super) const SPLIT_CHECKING: &str = "Checking note names and the destination…";

#[derive(PartialEq, Eq)]
pub(super) struct PlanEdit {
    dest: Dest,
    level: u8,
    notes: Vec<NoteEdit>,
    rest: bool,
}

#[derive(PartialEq, Eq)]
struct NoteEdit {
    title: String,
    sections: Vec<String>,
    first: usize,
    last: usize,
    shift: u8,
    title_added: bool,
    ticked: bool,
}

impl PlanEdit {
    pub(super) fn of(screen: &PlanScreen) -> Self {
        Self {
            dest: screen.dest.clone(),
            level: screen.plan.level(),
            notes: screen
                .plan
                .notes()
                .iter()
                .map(|note| NoteEdit {
                    title: note.title().to_owned(),
                    sections: note.sections().to_vec(),
                    first: note.first_line(),
                    last: note.last_line(),
                    shift: note.heading_shift(),
                    title_added: note.title_added(),
                    ticked: note.ticked(),
                })
                .collect(),
            rest: screen.plan.rest_ticked(),
        }
    }
}

pub(super) fn collect_split_names<T>(
    check: impl FnOnce(crate::plan_ui::Reader) -> T,
) -> (T, Found) {
    let found = Rc::new(RefCell::new(HashMap::new()));
    let cache = found.clone();
    let disk = split_reader();
    let result = check(Box::new(move |path| {
        let result = disk(path);
        cache.borrow_mut().insert(path.to_owned(), result);
        result
    }));
    let found = std::mem::take(&mut *found.borrow_mut());
    (result, found)
}

pub(super) fn split_cached_reader(found: &SplitFound) -> crate::plan_ui::Reader {
    let found = found.clone();
    Box::new(move |path| found.borrow().get(path).copied().flatten())
}

#[derive(Clone, Copy)]
pub(super) enum Relink {
    KeepTicks,
    NewPlan,
}

use mdshared_app::library::folder_name;

pub(super) enum SplitPreview {
    Open(Result<Box<PreviewInput>, String>),
    Check(Box<CheckedSplit>),
    Task(Box<super::task::TaskSplit>),
}

pub(super) struct CheckedSplit {
    edit: PlanEdit,
    plan: mdedit_core::split::Plan,
    found: Found,
    blocked: Option<String>,
}

pub(super) struct PreviewInput {
    doc: DocId,
    revision: u64,
    name: String,
    path: PathBuf,
    stamp: mdshared_app::files::FileStamp,
    buffer: mdedit_core::Buffer,
    encoding: Option<String>,
    disk_encoding: Encoding,
    root: PathBuf,
    groups: Vec<Dest>,
    library_revision: u64,
    read: Option<crate::library_pane::LibraryRead>,
    found: Found,
    len: u64,
    sha256: String,
    bin_refusal: Option<String>,
}

impl PreviewInput {
    fn prepare(mut self, bin: &dyn crate::recycle::RecycleBin) -> Result<Box<Self>, String> {
        let stale = || crate::commands::strings::split_stale(&self.name);
        if mdshared_app::files::stamp(&self.path) != self.stamp {
            return Err(stale());
        }
        let mdshared_app::files::FileStamp::Present { size, .. } = self.stamp else {
            return Err(stale());
        };
        #[cfg(test)]
        BEFORE_SOURCE_READ.with(|hook| {
            if let Some(hook) = hook.take() {
                hook();
            }
        });
        let cap = usize::try_from(size).unwrap_or(usize::MAX);
        let bytes = crate::library_pane::read_regular_own_path(&self.path, cap).map_err(|e| {
            format!(
                "{} could not be read: {e}. The notes are made from the file on disk.",
                self.name
            )
        })?;
        if bytes.len() as u64 != size {
            return Err(stale());
        }
        let mut held = String::with_capacity(self.buffer.len_bytes());
        self.buffer.text(0..self.buffer.len_bytes(), &mut held);
        let matches = match self.disk_encoding {
            Encoding::Utf8 | Encoding::Utf8Bom => {
                let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                body == held.as_bytes()
            }
            encoding => {
                let loaded = mdedit_core::load::load_bytes(
                    &bytes,
                    &mdedit_core::load::LoadOptions {
                        forced: Some(encoding),
                        ..Default::default()
                    },
                );
                !loaded.info.lossy && !loaded.info.has_nul && loaded.buffer.rope() == held.as_str()
            }
        };
        if !matches {
            return Err(stale());
        }
        self.len = size;
        self.sha256 = mdshared_app::update::sha256_hex(&bytes);
        let read = crate::library_pane::read_library_now(&self.root);
        self.groups = read
            .library
            .groups
            .iter()
            .map(|g| {
                let home = g
                    .home
                    .clone()
                    .unwrap_or_else(|| self.root.join(folder_name(&g.name)));
                Dest {
                    name: g.name.clone(),
                    file: g.file.clone(),
                    home,
                    is_new: false,
                }
            })
            .collect();
        self.found = collect_split_names(|reader| drop(self.make_screen(reader))).1;
        self.bin_refusal = bin.refusal(&self.path);
        if read.changed() {
            return Err(
                "The library changed while preparing Split. Open the split plan again.".into(),
            );
        }
        self.read = Some(read);
        Ok(Box::new(self))
    }

    fn make_screen(&self, reader: crate::plan_ui::Reader) -> PlanScreen {
        let stem = std::path::Path::new(&self.name)
            .file_stem()
            .map_or_else(|| self.name.clone(), |s| s.to_string_lossy().into_owned());
        let dest = self
            .groups
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case(&stem))
            .cloned()
            .unwrap_or_else(|| Dest::new(&self.root, &stem, true));
        let mut screen = PlanScreen::new(Init {
            doc: mdedit_core::split::document(&self.buffer),
            name: &self.name,
            path: Some(&self.path),
            headings: &headings_of(&self.buffer),
            level: None,
            encoding: self.encoding.clone(),
            dest,
            groups: self.groups.clone(),
            root: self.root.clone(),
            reader,
        });
        crate::plan_ui::relink_new_group(&mut screen);
        screen.source.len = self.len;
        screen.source.sha256 = self.sha256.clone();
        screen
    }
}

impl App {
    /// The plan screen, the move card, the import card or the Markdown note card is open and in
    /// front: any of them is over everything and takes every event, and each route below hands
    /// the cards' to `app/moving.rs`, `app/importing.rs` and `app/note.rs`. Settings opened over
    /// one (the import card's "Settings", or the menu) hides it until Settings closes: the card
    /// keeps its state, but neither draws nor takes a key or a click meanwhile.
    pub(super) fn plan_is_open(&self) -> bool {
        self.ui.settings.is_none() && self.plan_card_held()
    }

    /// A plan screen or one of the cards is there, in front or behind Settings.
    pub(super) fn plan_card_held(&self) -> bool {
        self.plan.is_some() || self.move_is_open() || self.import_is_open() || self.note_is_open()
    }

    /// Opens `screen` over the window.
    pub(super) fn plan_open(&mut self, screen: PlanScreen) {
        self.plan_open_cached(screen, None);
    }

    pub(super) fn plan_open_cached(&mut self, mut screen: PlanScreen, names: Option<SplitFound>) {
        if self.palette_open() {
            self.close_palette();
        }
        self.ui.popup = None;
        self.ui.hide_tip();
        self.ui.hover = None;
        self.ui.find_focused = false;
        let (w, h) = self.logical();
        screen.resize(w, h);
        screen.scale = self.scale;
        self.split_preview = None;
        self.split_found = names.as_ref().map(Rc::downgrade);
        self.split_edit = None;
        self.plan = Some(screen);
        self.check_split_preview(Relink::KeepTicks);
        self.plan_parked = None;
        self.caret_reset();
        self.redraw();
    }

    /// "Split into notes…" on the document in front: the plan, cut at its headings. The document
    /// must have a file, no unsaved changes and text, because the notes are made from the file on
    /// disk; and there must be a library folder to write them into. The library is read here, so
    /// a plan opened from any menu knows the groups it already has (A6).
    pub(super) fn plan_open_active(&mut self) -> bool {
        let Some(doc) = self.docs.active_doc() else {
            return false;
        };
        let name = doc.name();
        if doc.path.is_none() || doc.modified() {
            self.docs.fail_toast(&format!(
                "Save {name} first: the notes are made from the file on disk."
            ));
            return false;
        }
        let Some(ready) = doc.ready() else {
            return false;
        };
        if ready.info.lossy {
            // Plan 3.11: a file whose bytes are not text is refused, as Save As refuses it.
            self.docs
                .set_toast(&crate::commands::strings::split_lossy(&name));
            return false;
        }
        if doc.is_loading() || doc.changed_on_disk {
            self.docs
                .set_toast(&crate::commands::strings::split_stale(&name));
            return false;
        }
        let Some(root) = self.library_dir().filter(|dir| dir.is_absolute()) else {
            self.docs
                .set_toast(crate::commands::strings::LIBRARY_NO_FOLDER);
            return false;
        };
        let input = PreviewInput {
            doc: doc.id,
            revision: doc.revision,
            name,
            path: doc.path.clone().unwrap_or_default(),
            stamp: ready.info.stamp,
            buffer: ready.buffer.clone(),
            encoding: match ready.info.encoding {
                Encoding::Utf8 | Encoding::Utf8Bom => None,
                e => Some(format!("{}, written as UTF-8", e.label())),
            },
            disk_encoding: ready.info.encoding,
            root,
            groups: Vec::new(),
            library_revision: self.library_read_revision,
            read: None,
            found: Default::default(),
            len: 0,
            sha256: String::new(),
            bin_refusal: None,
        };
        #[cfg(test)]
        if !self.split_background_in_test {
            return self.open_split_preview(input.prepare(&*self.recycle));
        }
        self.start_split_preview(move || {
            #[cfg(not(test))]
            let bin = crate::recycle::SystemBin;
            #[cfg(test)]
            let bin = crate::recycle::NoBin;
            SplitPreview::Open(input.prepare(&bin))
        })
    }

    pub(super) fn open_split_preview(
        &mut self,
        prepared: Result<Box<PreviewInput>, String>,
    ) -> bool {
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(why) => {
                self.docs.fail_toast(&why);
                self.redraw();
                return false;
            }
        };
        if !self.docs.active_doc().is_some_and(|doc| {
            doc.id == prepared.doc
                && doc.revision == prepared.revision
                && !doc.modified()
                && !doc.changed_on_disk
        }) || self.library_dir().as_ref() != Some(&prepared.root)
        {
            return false;
        }
        if prepared.library_revision != self.library_read_revision {
            self.docs.fail_toast(
                "The library changed while preparing Split. Open the split plan again.",
            );
            self.redraw();
            return false;
        }
        if let Some(read) = prepared.read.take() {
            self.library_hold_read(read);
        }
        let names = Rc::new(RefCell::new(std::mem::take(&mut prepared.found)));
        let reader = if self.split_runs_inline() {
            split_reader()
        } else {
            split_cached_reader(&names)
        };
        let mut screen = prepared.make_screen(reader);
        screen.ai_offer = self.docs.prefs.ai_connection != mdedit_core::ai::Connection::Off;
        screen.recycle = Some(crate::plan_ui::RecycleBox {
            wanted: false,
            refused: prepared.bin_refusal.take(),
        });
        self.plan_open_cached(screen, Some(names));
        true
    }

    pub(super) fn start_split_preview(
        &mut self,
        work: impl FnOnce() -> SplitPreview + Send + 'static,
    ) -> bool {
        use super::disk_scan::{ReadLane, WindowOrigin};
        self.split_preview_origin = Some(WindowOrigin::of(self, ReadLane::SplitPreview));
        let wake = self.docs.waker();
        self.split_preview = None;
        match self.split_preview_worker.start(
            "check-split",
            move || wake(Wake::SplitPrepared),
            move |_| work(),
        ) {
            Ok(job) => {
                self.split_preview = Some(job);
                true
            }
            Err(e) => {
                self.docs
                    .fail_toast(&format!("Could not check the Split plan: {e}"));
                self.redraw();
                false
            }
        }
    }

    pub(super) fn check_split_preview(&mut self, relink: Relink) {
        let Some(screen) = self
            .plan
            .as_ref()
            .filter(|screen| screen.source.path.is_some())
        else {
            return;
        };
        let mut blocked = super::plan_write::plan_blocked(self, screen);
        let work = if self.split_runs_inline() {
            None
        } else {
            let edit = PlanEdit::of(screen);
            let plan = screen.plan.clone();
            let source = screen.source.clone();
            let dest = screen.dest.clone();
            let root = screen.root().to_owned();
            // The provisional names on the card are made by a cache-only reader.
            // Resolve names again on the worker before checking the resulting request.
            Some(move || {
                let ((plan, blocked), found) = collect_split_names(|reader| {
                    let mut checked = PlanScreen::new(Init {
                        doc: plan.document().clone(),
                        name: &source.name,
                        path: source.path.as_deref(),
                        headings: &[],
                        level: Some(plan.level()),
                        encoding: None,
                        dest,
                        groups: Vec::new(),
                        root,
                        reader,
                    });
                    checked.source = source;
                    checked.plan = plan;
                    checked.rest = checked.plan.rest();
                    checked.retarget();
                    if matches!(relink, Relink::NewPlan) {
                        if checked.dest.is_new {
                            crate::plan_ui::relink_new_group(&mut checked);
                        } else {
                            for (index, target) in checked.targets.iter().enumerate() {
                                if target.already {
                                    checked.plan.set_ticked(index, false);
                                }
                            }
                            checked.retarget();
                        }
                    }
                    let blocked = super::plan_write::split_check_input(&checked)
                        .and_then(|(mut request, rest)| {
                            super::plan_write::plan_check_on_disk(
                                &checked.source,
                                &mut request,
                                rest,
                            )
                        })
                        .err();
                    (checked.plan, blocked)
                });
                SplitPreview::Check(Box::new(CheckedSplit {
                    edit,
                    plan,
                    found,
                    blocked,
                }))
            })
        };
        self.split_preview = None;
        self.split_relink = relink;
        self.split_edit = self.plan.as_ref().map(PlanEdit::of);
        if work.is_some() && blocked.is_none() {
            blocked = Some(SPLIT_CHECKING.into());
        }
        if let Some(screen) = self.plan.as_mut() {
            screen.blocked = blocked;
            screen.blocked_for = Some(screen.dest.clone());
            screen.tick += 1;
        }
        if let Some(work) = work
            && !self.start_split_preview(work)
            && let Some(screen) = self.plan.as_mut()
        {
            screen.blocked = Some("The Split destination could not be checked.".into());
        }
    }

    pub(super) fn split_runs_inline(&self) -> bool {
        #[cfg(test)]
        return !self.split_background_in_test;
        #[cfg(not(test))]
        false
    }

    pub(super) fn take_split_preview(&mut self) {
        let Some(result) = self
            .split_preview
            .as_ref()
            .and_then(super::disk_scan::Scan::take)
        else {
            return;
        };
        self.split_preview = None;
        if self
            .split_preview_origin
            .take()
            .is_some_and(|origin| !origin.current(self, super::disk_scan::ReadLane::SplitPreview))
        {
            if matches!(result, SplitPreview::Check(_)) {
                self.split_edit = None;
                self.resume_split_check();
            }
            return;
        }
        match result {
            SplitPreview::Open(input) if !self.plan_card_held() && !self.disk_busy() => {
                self.open_split_preview(input);
            }
            SplitPreview::Check(result) => {
                let CheckedSplit {
                    edit,
                    plan,
                    found,
                    blocked,
                } = *result;
                if self
                    .plan
                    .as_ref()
                    .is_some_and(|screen| PlanEdit::of(screen) != edit)
                {
                    self.check_split_preview(Relink::KeepTicks);
                    return;
                }
                if let Some(screen) = self.plan.as_mut() {
                    if let Some(names) = self.split_found.as_ref().and_then(std::rc::Weak::upgrade)
                    {
                        *names.borrow_mut() = found;
                    }
                    screen.plan = plan;
                    let edited = screen.edited;
                    screen.set_dest(screen.dest.clone());
                    screen.edited = edited;
                    crate::plan_ui::relink_notice(screen);
                }
                if let Some(screen) = self.plan.as_ref() {
                    let blocked = super::plan_write::plan_blocked(self, screen).or(blocked);
                    self.split_edit = Some(PlanEdit::of(screen));
                    if let Some(screen) = self.plan.as_mut() {
                        screen.blocked = blocked;
                        screen.tick += 1;
                    }
                    self.redraw();
                }
            }
            SplitPreview::Task(task) if !self.plan_card_held() && !self.disk_busy() => {
                self.task_split_prepared(*task);
            }
            _ => {}
        }
    }

    /// The destination or the plan changed: work the blocked reason out again, and repaint the
    /// card when it differs (C2: the check used to be made once, when the screen opened).
    pub(super) fn resume_split_check(&mut self) {
        if self.ui.settings.is_none()
            && self.split_edit.is_none()
            && self
                .plan
                .as_ref()
                .is_some_and(|screen| screen.blocked.as_deref() == Some(SPLIT_CHECKING))
        {
            self.check_split_preview(self.split_relink);
        }
    }

    fn plan_recheck(&mut self) {
        if let Some(screen) = self.plan.as_mut() {
            crate::plan_ui::relink_notice(screen);
        }
        let Some(screen) = self.plan.as_ref() else {
            return;
        };
        // A demonstration writes nothing, and says so: it is never rechecked.
        if screen.source.path.is_none() {
            return;
        }
        let edit = PlanEdit::of(screen);
        if self.split_edit.as_ref() == Some(&edit) {
            return;
        }
        let relink = if self
            .split_edit
            .as_ref()
            .is_some_and(|old| old.level != edit.level)
        {
            Relink::NewPlan
        } else {
            Relink::KeepTicks
        };
        self.check_split_preview(relink);
    }

    /// Closes the screen; a plan that was changed is kept to be shown again.
    pub(super) fn plan_close(&mut self) {
        self.split_preview = None;
        // A split still out is for this screen: it stops with it.
        if self.ai.split.is_some() {
            self.ai.cancel_split();
            self.docs.ai_status = None;
        }
        if let Some(screen) = self.plan.take()
            && screen.edited
        {
            self.plan_parked = Some(screen);
        }
        if self.task_plan.is_some() {
            // A plan opened from the task window is a step of that run, not a plan of its own:
            // Escape leaves the file as it was and the window comes back.
            self.plan_parked = None;
            self.task_plan_done(false);
        }
        self.plan_clear_cache();
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    pub(super) fn plan_clear_cache(&mut self) {
        self.split_edit = None;
        if self.plan_parked.is_none() {
            self.split_found = None;
        }
    }

    /// "Show" on a plan that Escape kept: the same plan, as it was left. Everything it was
    /// blocked on is looked at again: the document may have changed since (A8), and so may the
    /// group's file or the library.
    pub(super) fn plan_show(&mut self) -> bool {
        match self.plan_parked.take() {
            Some(mut screen) => {
                screen.ai_offer = self.docs.prefs.ai_connection != mdedit_core::ai::Connection::Off;
                self.plan_resume(screen);
                true
            }
            None => false,
        }
    }

    pub(super) fn plan_resume(&mut self, screen: PlanScreen) {
        let names = self.split_found.as_ref().and_then(std::rc::Weak::upgrade);
        self.plan_open_cached(screen, names);
    }

    /// "Drop" on a plan that Escape kept.
    pub(super) fn plan_drop(&mut self) {
        self.plan_parked = None;
        self.plan_clear_cache();
        self.redraw();
    }

    fn plan_act(&mut self, act: Act) {
        match act {
            Act::Close => self.plan_close(),
            Act::Write => self.plan_write(),
            Act::Ai(a) => self.plan_ai(a),
            Act::Nothing => {}
        }
        self.plan_recheck();
        self.redraw();
    }

    pub(super) fn plan_key(&mut self, key: PlanKey, typed: Option<&str>) {
        if self.import_is_open() {
            return self.import_key(key, typed);
        }
        if self.note_is_open() {
            return self.note_key(key);
        }
        if self.move_is_open() {
            return self.move_key(key);
        }
        let mods = self.mods;
        // Escape while the AI is asked stops the request and leaves the screen open.
        if self.ai.split.is_some()
            && matches!(&key, PlanKey::Name(crate::keys::KeyName::Escape))
            && self
                .plan
                .as_ref()
                .is_some_and(|s| s.edit.is_none() && s.menu.is_none())
        {
            self.split_stop();
            return;
        }
        let Some(screen) = self.plan.as_mut() else {
            return;
        };
        let (name, menu_key) = match &key {
            PlanKey::Name(n) => (Some(n), false),
            PlanKey::Insert => (None, false),
            PlanKey::Menu => (None, true),
        };
        // On the pointer route a rename's edit menu takes the keys first, and Shift+F10 or the
        // Menu key opens it at the caret.
        let level = screen.plan.level();
        let act = screen.key_with_menu(name, menu_key, mods, typed, &mut self.gfx);
        if screen.plan.level() != level {
            crate::plan_ui::relink_new_group(screen);
        }
        self.caret_reset();
        self.plan_act(act);
    }

    pub(super) fn plan_pointer(&mut self, x: f32, y: f32) {
        if self.import_is_open() {
            return self.import_pointer(x, y);
        }
        if self.note_is_open() {
            return self.note_pointer(x, y);
        }
        if self.move_is_open() {
            return self.move_pointer(x, y);
        }
        let now = Instant::now();
        let cursor = match self.plan.as_mut() {
            Some(screen) => {
                // A rename's drag goes on (its text scrolls past an end) and its edit menu
                // lights a row; otherwise the screen follows the pointer.
                screen.pointer_motion((x, y), now, &mut self.gfx);
                screen.cursor_at((x, y)).map(|c| c.icon())
            }
            None => None,
        };
        let edge = self.edge_at(x, y).map(CursorIcon::from);
        self.set_cursor(cursor.or(edge).unwrap_or(CursorIcon::Default));
        self.redraw();
    }

    pub(super) fn plan_press(&mut self) {
        if self.import_is_open() {
            return self.import_press();
        }
        if self.note_is_open() {
            return self.note_press();
        }
        if self.move_is_open() {
            return self.move_press();
        }
        let (x, y) = self.ui.mouse;
        if let Some(screen) = self.plan.as_mut() {
            // A rename counts its own clicks (a word, then all of it) and extends with Shift.
            screen.pointer_press((x, y), self.mods, Instant::now(), &mut self.gfx);
        }
        // A press outside a name being typed commits it, and a new group is a new destination.
        self.plan_recheck();
        self.caret_reset();
        self.redraw();
    }

    pub(super) fn plan_release(&mut self) {
        if self.import_is_open() {
            return self.import_release();
        }
        if self.note_is_open() {
            return self.note_release();
        }
        if self.move_is_open() {
            return self.move_release();
        }
        let (x, y) = self.ui.mouse;
        let Some(screen) = self.plan.as_mut() else {
            return;
        };
        let level = screen.plan.level();
        let act = screen.pointer_release((x, y), Instant::now(), &mut self.gfx);
        if screen.plan.level() != level {
            crate::plan_ui::relink_new_group(screen);
        }
        self.plan_act(act);
    }

    pub(super) fn plan_right_press(&mut self) {
        if self.import_is_open() {
            return;
        }
        let (x, y) = self.ui.mouse;
        if let Some(screen) = self.plan.as_mut() {
            // On a rename the field's edit menu; elsewhere the screen's own menu.
            if !screen.secondary_press((x, y), Instant::now(), &mut self.gfx) {
                screen.right_press(x, y);
            }
        }
        self.caret_reset();
        self.redraw();
    }

    /// A rename's drag held past one of its ends scrolls its text on, and its edit menu's
    /// submenu delay ends: when that is due.
    pub(super) fn plan_text_deadline(&self) -> Option<Instant> {
        self.plan.as_ref()?.text_deadline()
    }

    pub(super) fn plan_text_tick(&mut self, now: Instant) {
        let moved = self
            .plan
            .as_mut()
            .is_some_and(|s| s.tick_text(now, &mut self.gfx));
        if moved {
            self.caret_reset();
            self.wants_frame = true;
        }
    }

    /// `dy` in logical px, positive towards the end.
    pub(super) fn plan_wheel(&mut self, dy: f32) {
        if self.import_is_open() {
            return self.import_wheel(dy);
        }
        if self.note_is_open() {
            return self.note_wheel(dy);
        }
        if self.move_is_open() {
            return self.move_wheel(dy);
        }
        let (x, y) = self.ui.mouse;
        if let Some(screen) = self.plan.as_mut() {
            screen.wheel(x, y, dy);
        }
        self.redraw();
    }

    /// What an input method composes goes to the name being typed.
    pub(super) fn plan_preedit(&mut self, pre: Option<mdshared_ui::textfield::Preedit>) -> bool {
        if self.import_is_open() {
            return self.import_preedit(pre);
        }
        let Some(screen) = self.plan.as_mut() else {
            return false;
        };
        screen.tick += 1;
        screen
            .edit
            .as_mut()
            .is_some_and(|e| e.field.set_preedit(pre))
    }

    /// `--plan-demo NAME`: a plan for a shot, made from a document built in the program. A
    /// demonstration writes nothing: its library folder is a name in the working folder, which is
    /// not where the program writes.
    pub(super) fn plan_demo(&mut self, name: &str) -> bool {
        // "Add a folder to the library…" (5.7): the import card's shots answer to `--plan-demo
        // folder…`, the name 5.7 gives them.
        if name.starts_with("folder") {
            return self.import_demo(name);
        }
        if matches!(
            name,
            "split-bin-report"
                | "split-bin-kept"
                | "split-verification-report"
                | "split-open-skipped"
        ) {
            self.plan_bin_report_demo(name);
            return true;
        }
        let sample = if matches!(name, "split-writing" | "split-checking") {
            "split"
        } else {
            name
        };
        match crate::plan_demo::screen(sample) {
            Some(mut screen) => {
                if name == "split-writing" {
                    super::plan_write::split_writing(&mut screen);
                } else if name == "split-checking" {
                    screen.blocked = Some(SPLIT_CHECKING.into());
                } else if name == "split-group-limit" {
                    screen.blocked = Some(super::plan_write::split_group_limit(6));
                } else if name != "split-relink" {
                    screen.blocked =
                        Some("A demonstration of the plan screen: it writes nothing.".to_string());
                }
                self.plan_open(screen);
                self.split_demo(name);
                true
            }
            None => false,
        }
    }

    /// `--plan-demo split-bin-report|split-bin-kept`: the report of a split whose original was
    /// put in the Recycle Bin, and is still listed in a group of the library; or whose original
    /// stayed, with the reason. Made in memory: nothing is read or written.
    fn plan_bin_report_demo(&mut self, name: &str) {
        let recycled = name == "split-bin-report";
        use mdedit_core::runs::{Group, Kind, NoteRec, Record, Report, Source, State};
        let library = std::env::temp_dir()
            .join("mdedit-runs-demo")
            .join("library");
        let home = library.join("Japan 2025");
        let docs = if cfg!(windows) {
            r"D:\Docs"
        } else {
            "/home/me/Docs"
        };
        let source = PathBuf::from(docs).join("Japan trip journal.md");
        let titles = [
            ("Tokyo", "asakusa-and-the-river"),
            ("Kyoto", "the-temples-in-the-rain"),
            ("", "japan-trip-journal-the-rest"),
        ];
        let notes: Vec<PathBuf> = titles
            .iter()
            .map(|(section, name)| {
                let folder = if section.is_empty() {
                    home.clone()
                } else {
                    home.join(section)
                };
                folder.join(format!("{name}.md"))
            })
            .collect();
        let record = Record {
            version: 1,
            kind: Kind::Split,
            started: "2026-11-22T09:30:00Z".to_string(),
            started_secs: 0,
            state: State::Done,
            instruction: String::new(),
            sent: None,
            source: Source {
                path: source.clone(),
                len: 18_204,
                sha256: String::new(),
                recycled,
            },
            group: Group {
                name: "Japan 2025".to_string(),
                file: library.join("Japan 2025.md"),
                created: true,
                home: home.clone(),
            },
            folders: Vec::new(),
            notes: notes
                .iter()
                .map(|p| NoteRec {
                    path: p.clone(),
                    created: true,
                    sha256: String::new(),
                    ranges: Vec::new(),
                    heading_shift: 0,
                    title_added: false,
                    sections: Vec::new(),
                    line: String::new(),
                })
                .collect(),
            pictures: Vec::new(),
            sections_added: Vec::new(),
            moved: None,
            originals: Vec::new(),
            added: Vec::new(),
            copied: Vec::new(),
            removed: Vec::new(),
        };
        let report = Report {
            record: Some(record),
            record_path: Some(
                library
                    .join(mdedit_core::runs::RUNS_DIR)
                    .join("2026-11-22T09-30-00Z-split.json"),
            ),
            notes_written: notes,
            linked: vec![library.join("Japan 2025.md")],
            closed: true,
            ..Default::default()
        };
        let mut outcome = crate::replace_ui::Outcome::run(&report, &library);
        if recycled {
            outcome.recycled(&source, &Ok(()), &["Trips".to_string()]);
        } else if name == "split-open-skipped" {
            super::plan_write::split_open_skipped(
                &mut outcome,
                "Split skipped opening asakusa-and-the-river.md because its file identity changed after verification.".into(),
            );
        } else {
            let why = if name == "split-verification-report" {
                super::plan_write::split_log_skipped(
                    &mut outcome,
                    "The activity log is not a regular file. It was left in place.".into(),
                );
                "the notes or their listing changed before recycling"
            } else {
                "it has changed since the notes were cut from it"
            };
            outcome.recycled(&source, &Err(why.into()), &[]);
        }
        self.show_outcome(outcome);
        self.redraw();
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_SOURCE_READ: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}
