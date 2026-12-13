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
use mdshared_app::library::folder_name;

pub(super) enum SplitPreview {
    Open(Result<Box<PreviewInput>, String>),
    Check(crate::plan_ui::Dest, u64, Option<String>),
}

pub(super) struct PreviewInput {
    doc: DocId,
    revision: u64,
    name: String,
    path: PathBuf,
    stamp: mdshared_app::files::FileStamp,
    buffer: mdedit_core::Buffer,
    encoding: Option<String>,
    utf8: bool,
    root: PathBuf,
    groups: Vec<Dest>,
    library_revision: u64,
    read: Option<crate::library_pane::LibraryRead>,
    found: std::collections::HashMap<PathBuf, Option<crate::plan_ui::Found>>,
    len: u64,
    sha256: String,
}

impl PreviewInput {
    fn prepare(mut self) -> Result<Box<Self>, String> {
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
        if self.utf8 {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            let mut held = String::with_capacity(self.buffer.len_bytes());
            self.buffer.text(0..self.buffer.len_bytes(), &mut held);
            if body != held.as_bytes() {
                return Err(stale());
            }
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
        self.read = (!read.changed()).then_some(read);
        let found = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
        let cache = found.clone();
        let disk = split_reader();
        drop(self.make_screen(Box::new(move |path| {
            let result = disk(path);
            cache.borrow_mut().insert(path.to_owned(), result);
            result
        })));
        self.found = std::mem::take(&mut *found.borrow_mut());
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
    pub(super) fn plan_open(&mut self, mut screen: PlanScreen) {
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
        self.plan = Some(screen);
        self.check_split_preview();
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
            utf8: matches!(ready.info.encoding, Encoding::Utf8 | Encoding::Utf8Bom),
            root,
            groups: Vec::new(),
            library_revision: self.library_read_revision,
            read: None,
            found: Default::default(),
            len: 0,
            sha256: String::new(),
        };
        #[cfg(test)]
        if !self.split_background_in_test {
            return self.open_split_preview(input.prepare());
        }
        self.start_split_preview(move || SplitPreview::Open(input.prepare()))
    }

    fn open_split_preview(&mut self, prepared: Result<Box<PreviewInput>, String>) -> bool {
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
        if prepared.library_revision == self.library_read_revision
            && let Some(read) = prepared.read.take()
        {
            self.library_read_revision = self.library_read_revision.wrapping_add(1);
            self.docs.hold_library_read(read);
        }
        let found = std::mem::take(&mut prepared.found);
        let found = std::cell::RefCell::new(found);
        let reader = split_reader();
        // The first construction uses the worker's probes. Later local plan edits
        // use the pinned card's bounded preview reader; Write always checks anew.
        let mut screen = prepared.make_screen(Box::new(move |path| {
            found
                .borrow_mut()
                .remove(path)
                .unwrap_or_else(|| reader(path))
        }));
        screen.ai_offer = self.docs.prefs.ai_connection != mdedit_core::ai::Connection::Off;
        screen.recycle = Some(crate::plan_ui::RecycleBox {
            wanted: false,
            refused: self.recycle.refusal(&prepared.path),
        });
        self.plan_open(screen);
        true
    }

    fn start_split_preview(
        &mut self,
        work: impl FnOnce() -> SplitPreview + Send + 'static,
    ) -> bool {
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

    pub(super) fn check_split_preview(&mut self) {
        let Some(screen) = self
            .plan
            .as_ref()
            .filter(|screen| screen.source.path.is_some())
        else {
            return;
        };
        let blocked = super::plan_write::plan_blocked(self, screen);
        let check = if blocked.is_none() && !(cfg!(test) && self.split_runs_inline()) {
            super::plan_write::split_check_input(screen)
                .ok()
                .map(|(request, rest)| (screen.dest.clone(), screen.source.clone(), request, rest))
        } else {
            None
        };
        if let Some(screen) = self.plan.as_mut() {
            screen.blocked = blocked;
            screen.blocked_for = Some(screen.dest.clone());
            screen.tick += 1;
        }
        self.split_preview = None;
        if let Some((dest, source, mut request, rest)) = check
            && let Some(screen) = self.plan.as_ref()
        {
            let tick = screen.tick;
            self.start_split_preview(move || {
                SplitPreview::Check(
                    dest,
                    tick,
                    super::plan_write::plan_check_on_disk(&source, &mut request, rest).err(),
                )
            });
        }
    }

    fn split_runs_inline(&self) -> bool {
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
        match result {
            SplitPreview::Open(input) if !self.plan_card_held() && !self.disk_busy() => {
                self.open_split_preview(input);
            }
            SplitPreview::Check(dest, tick, blocked) if !self.disk_busy() => {
                if let Some(screen) = self
                    .plan
                    .as_mut()
                    .filter(|screen| screen.dest == dest && screen.tick == tick)
                {
                    screen.blocked = screen.blocked.take().or(blocked);
                    screen.tick += 1;
                    self.redraw();
                }
            }
            _ => {}
        }
    }

    /// The destination or the plan changed: work the blocked reason out again, and repaint the
    /// card when it differs (C2: the check used to be made once, when the screen opened).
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
        if screen.blocked_for.as_ref() == Some(&screen.dest) {
            return;
        }
        self.check_split_preview();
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
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    /// "Show" on a plan that Escape kept: the same plan, as it was left. Everything it was
    /// blocked on is looked at again: the document may have changed since (A8), and so may the
    /// group's file or the library.
    pub(super) fn plan_show(&mut self) -> bool {
        match self.plan_parked.take() {
            Some(mut screen) => {
                screen.ai_offer = self.docs.prefs.ai_connection != mdedit_core::ai::Connection::Off;
                self.plan_open(screen);
                true
            }
            None => false,
        }
    }

    /// "Drop" on a plan that Escape kept.
    pub(super) fn plan_drop(&mut self) {
        self.plan_parked = None;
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
            "split-bin-report" | "split-bin-kept" | "split-verification-report"
        ) {
            self.plan_bin_report_demo(name);
            return true;
        }
        let sample = if name == "split-writing" {
            "split"
        } else {
            name
        };
        match crate::plan_demo::screen(sample) {
            Some(mut screen) => {
                if name == "split-writing" {
                    super::plan_write::split_writing(&mut screen);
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
