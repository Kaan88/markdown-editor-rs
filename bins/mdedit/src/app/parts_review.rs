//! The modal File its parts review and the routes from the app's window loop.

use super::*;
use crate::hunks_ui;
use crate::keys::{Key, KeyName};
use crate::parts_ui::{self, FileId, Files, Hit, PartAct, Review, RowId};
use mdshared_app::parts::{Plan, Target};
use mdshared_ui::gfx::Face;
use mdshared_ui::scroll::Bars;
use mdshared_ui::textfield::{FieldArea, FieldHit, FieldOutcome, Preedit};
use mdshared_ui::viewport::Viewport;

#[path = "parts_write.rs"]
mod write;
pub(super) use write::{WrittenParts, parts_reload_paths};

impl App {
    /// Phase 4 calls this when a checked answer is ready. `files` is the exact source and
    /// destination snapshots used to parse it, in the same order.
    pub(super) fn parts_open_review(&mut self, plan: Plan, files: Files) {
        let owner = self.task.as_ref().map(|s| s.id);
        let mut next = Review::new(plan, files, owner);
        // Replacing the answer while a card is on screen must invalidate its painted hits
        // even if no event has advanced the old card since it opened.
        next.tick = self.parts_review.as_ref().map_or(0, |c| c.tick);
        self.parts_review = Some(Box::new(next));
        self.parts_reopen_review();
    }

    fn parts_review_owned(&self) -> Option<&Review> {
        let owner = self.task.as_ref().map(|s| s.id);
        self.parts_review.as_deref().filter(|c| c.owner == owner)
    }

    /// The filing review is up for its window, in front or behind Settings or a dialog.
    pub(super) fn parts_review_shown(&self) -> bool {
        self.parts_review_owned().is_some_and(|c| c.shown)
    }

    pub(super) fn parts_review_open(&self) -> bool {
        self.ui.settings.is_none()
            && self.ui.dialog.is_none()
            && !self.sent_card_open()
            && self.parts_review_owned().is_some_and(|c| c.shown)
    }

    /// A parked result takes "Review the plan" on its owning task's primary button.
    pub(super) fn parts_review_label(&self) -> Option<&'static str> {
        self.parts_review_owned()
            .filter(|c| !c.shown)
            .map(|_| "Review the plan")
    }

    /// Called by the task's "Review the plan" button. Does not recreate the plan or its ticks.
    pub(super) fn parts_reopen_review(&mut self) -> bool {
        if self.parts_review_owned().is_none() {
            return false;
        }
        if let Some(c) = self.parts_review.as_mut() {
            if let Some(s) = self.task.as_ref().filter(|s| s.parts_ready_for_setup()) {
                c.set_take(s.parts.take);
            }
            c.shown = true;
            c.let_go();
        }
        self.full = true;
        self.ui.popup = None;
        self.hide_tip();
        self.set_cursor(CursorIcon::Default);
        self.caret_reset();
        self.redraw();
        true
    }

    pub(super) fn parts_back(&mut self) {
        if let Some(c) = self.parts_review.as_mut() {
            c.shown = false;
            c.cancel_rename();
            c.let_go();
            if let Some(s) = self.task.as_mut().filter(|s| Some(s.id) == c.owner)
                && let Some(ready) = s.parts.ready.as_mut()
            {
                **ready = crate::task_ui::parts_state::Ready::new(&c.plan, &c.files);
            }
        }
        if let Some(label) = self.parts_review_label() {
            self.task_say(&format!("The plan is kept: {label} opens it again."));
        }
        self.set_cursor(CursorIcon::Default);
        self.redraw();
    }

    pub(super) fn parts_drop_review(&mut self) {
        if self.parts_review.take().is_some() {
            if let Some(s) = self.task.as_mut() {
                s.parts.ready = None;
                s.tick += 1;
            }
            self.set_cursor(CursorIcon::Default);
            self.redraw();
        }
    }

    fn parts_bump(&mut self) {
        if let Some(c) = self.parts_review.as_mut() {
            c.tick = c.tick.wrapping_add(1);
        }
        self.redraw();
    }

    fn parts_field_changed(&mut self, outcome: FieldOutcome) -> bool {
        if outcome.redraw() {
            if outcome == FieldOutcome::Edited
                && let Some(c) = self.parts_review.as_mut()
            {
                c.notice = None;
            }
            self.caret_reset();
            self.parts_bump();
        }
        outcome.taken()
    }

    /// The rename box's next deadline, only while [`App::parts_rename_tick`] can reach it: a box
    /// not drawn has no area, its tick does nothing, and a deadline it kept would wake the
    /// window again and again (release review 1.8.0, 10).
    pub(super) fn parts_rename_deadline(&self) -> Option<Instant> {
        let edit = self
            .parts_review_owned()
            .filter(|c| c.shown)?
            .rename
            .as_ref()
            .filter(|edit| edit.area.is_some())?;
        edit.input.deadline()
    }

    pub(super) fn parts_rename_tick(&mut self, now: Instant) {
        if let Some(edit) = self.parts_review.as_mut().and_then(|c| c.rename.as_mut())
            && let Some(area) = edit.area
        {
            let out = edit.input.tick(&mut edit.field, &mut self.gfx, area, now);
            self.parts_field_changed(out);
        }
    }

    pub(super) fn parts_rename_area(&self) -> Option<Rect> {
        self.parts_review_owned()
            .filter(|c| c.shown)?
            .rename
            .as_ref()?
            .area
            .map(|a| a.text().area)
    }

    pub(super) fn parts_preedit(&mut self, p: Option<Preedit>) -> bool {
        let out = self
            .parts_review
            .as_mut()
            .and_then(|c| c.rename.as_mut())
            .map_or(FieldOutcome::Unused, |e| e.input.preedit(&mut e.field, p));
        self.parts_field_changed(out);
        out.redraw()
    }

    pub(super) fn parts_text(&mut self, text: &str) {
        if let Some(e) = self.parts_review.as_mut().and_then(|c| c.rename.as_mut()) {
            let out = e.input.text(&mut e.field, text);
            self.parts_field_changed(out);
        }
    }

    /// The keys of a part's row menu or its list of places: Up and Down light a line, Enter
    /// and Space choose it, and any other key (Escape, the menu key) closes it.
    fn parts_menu_key(&mut self, key: &Key) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        let Some(m) = c.menu.as_mut() else {
            return;
        };
        let mut field = false;
        match key {
            Key::Name(KeyName::Up) => m.menu.step(false),
            Key::Name(KeyName::Down) => m.menu.step(true),
            Key::Name(KeyName::Enter | KeyName::Space) => {
                if let Some(act) = m.menu.chosen() {
                    field = c.choose(act, true);
                    // A destination can change the card header before any menu is painted.
                    self.full |= matches!(act, PartAct::Note(_) | PartAct::New(_));
                }
            }
            _ => c.menu = None,
        }
        if field {
            self.caret_reset();
        }
        self.parts_bump();
    }

    /// The menu key or Shift+F10 on a part's row: its row menu, under the row, its first line
    /// lit.
    fn parts_menu_from_keys(&mut self) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        if let RowId::Part(i) = c.selected
            && (!c.narrow || !c.changes)
            && let Some((x, y)) = c.row_menu_at(c.selected)
        {
            c.open_part_menu(i, x, y, true);
            self.parts_bump();
        }
    }

    pub(super) fn parts_key(&mut self, key: Key, typed: Option<&str>) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        if self.key_repeat {
            let navigation = matches!(key, Key::Name(KeyName::Up | KeyName::Down));
            let editing = c.rename.as_ref().is_some_and(|e| !e.input.menu_open());
            let field_action = matches!(
                key,
                Key::Menu | Key::Name(KeyName::Enter | KeyName::Escape | KeyName::F(10))
            );
            if !(navigation || editing && !field_action) {
                return;
            }
        }
        if c.menu.is_some() {
            self.parts_menu_key(&key);
            return;
        }
        let name = match key {
            Key::Name(name) => name,
            Key::Menu if c.rename.is_some() => {
                if let Some(e) = c.rename.as_mut()
                    && let Some(area) = e.area
                    && !e.input.menu_open()
                {
                    let out = e.input.key(
                        &mut e.field,
                        &mut self.gfx,
                        area,
                        &KeyName::F(10),
                        Mods {
                            shift: true,
                            ..Mods::default()
                        },
                        None,
                    );
                    self.parts_field_changed(out);
                }
                return;
            }
            Key::Menu if c.report.is_none() => {
                self.parts_menu_from_keys();
                return;
            }
            _ => return,
        };
        if let Some(e) = c.rename.as_mut() {
            if e.area.is_none() && name == KeyName::F(10) {
                return;
            }
            // Text and editing keys also work before paint or when the row is clipped.
            // Only opening the edit menu requires the caret's on-screen geometry.
            let area = e.area.unwrap_or_else(|| {
                FieldArea::text_only(FieldHit {
                    area: Rect::default(),
                    face: Face::Ui,
                    size: 0.0,
                    scale: self.scale,
                })
            });
            let out = e
                .input
                .key(&mut e.field, &mut self.gfx, area, &name, self.mods, typed);
            if out.taken() {
                self.parts_field_changed(out);
                return;
            }
            match name {
                KeyName::Enter => {
                    c.commit_rename();
                    self.full |= c.rename.is_none();
                }
                KeyName::Escape => c.cancel_rename(),
                _ => return,
            }
            self.parts_bump();
            return;
        }
        if self.mods.ctrl || self.mods.alt || self.mods.control {
            return;
        }
        if let Some(report) = &c.report {
            match name {
                KeyName::Escape | KeyName::Enter => self.parts_drop_review(),
                KeyName::Up | KeyName::Down => {
                    c.list
                        .scroll_by((0., if name == KeyName::Up { -38. } else { 38. }));
                    self.parts_bump();
                }
                KeyName::Char('u' | 'U') => {
                    let path = report.run.clone();
                    self.run_undo_ask(path);
                }
                _ => {}
            }
            return;
        }
        match name {
            KeyName::Escape => self.parts_back(),
            KeyName::Enter if c.apply_label().is_some() => self.parts_apply(),
            KeyName::Up | KeyName::Down if !c.narrow || !c.changes => {
                c.move_row(name == KeyName::Up)
            }
            KeyName::Space if !c.narrow || !c.changes => c.toggle(c.selected),
            KeyName::Char('k' | 'K') if !c.narrow || !c.changes => c.toggle_keep(c.selected),
            KeyName::F(2) if !c.narrow || !c.changes => {
                match c.selected {
                    RowId::Heading(i) => c.start_rename(i),
                    RowId::NewNote(k) => c.start_rename_new(k),
                    _ => return,
                }
                self.caret_reset();
            }
            KeyName::F(10) if self.mods.shift => {
                self.parts_menu_from_keys();
                return;
            }
            KeyName::F(7) => c.step(self.mods.shift),
            KeyName::Left | KeyName::Backspace if c.narrow && c.changes => c.changes = false,
            KeyName::Right if c.narrow => c.changes = true,
            _ => return,
        }
        self.parts_bump();
    }

    pub(super) fn parts_pointer(&mut self, x: f32, y: f32) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        let at = (x, y);
        if let Some(m) = c.menu.as_mut() {
            if m.menu.pointer(x, y) {
                self.parts_bump();
            }
            self.set_cursor(CursorIcon::Default);
            return;
        }
        let mut cursor = CursorIcon::Default;
        if let Some(e) = &mut c.rename
            && let Some(area) = e.area
        {
            let out = e
                .input
                .pointer_move(&mut e.field, &mut self.gfx, area, at, Instant::now());
            if let Some(next) = e.input.cursor_at(area, at) {
                cursor = next.icon();
            }
            if out.taken() {
                self.set_cursor(cursor);
                self.parts_field_changed(out);
                return;
            }
        }
        let hit = c.hit(at);
        // A held bar keeps the move (the thumb follows it, or a held track's repeat learns
        // where the pointer is), and the bump it asks for every frame, as the grab did.
        let held = c.list.held().is_some() || c.diff.bar.held().is_some();
        let changed = hit != c.hover || held;
        c.hover = hit;
        if c.list.held().is_some() {
            let area = c.list_area;
            let _ = c.list.pointer_move(area, at.0, at.1);
        }
        if c.diff.bar.held().is_some() {
            let bars = diff_bars(c);
            let mut vp = diff_vp(c);
            let out = c.diff.bar.pointer_move(&mut vp, bars, at.0, at.1);
            if out.scrolled {
                c.diff.scroll = vp.at().1 as f32;
            }
        }
        if !held
            && matches!(
                hit,
                Some(
                    Hit::UntickHeadings
                        | Hit::UntickNewNotes
                        | Hit::Changes
                        | Hit::Parts
                        | Hit::Rename(_)
                        | Hit::RenameNote(_)
                )
            )
        {
            cursor = CursorIcon::Pointer;
        }
        self.set_cursor(cursor);
        if changed {
            self.parts_bump();
        }
    }

    pub(super) fn parts_press(&mut self, button: MouseButton) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        let at = self.ui.mouse;
        // An open menu: a press on it is chosen at the release; one elsewhere closes it, and
        // only a right press goes on, to open a part's menu where it is.
        if let Some(m) = c.menu.as_mut() {
            if m.menu.contains(at.0, at.1) {
                if button == MouseButton::Left {
                    m.pressed.cancel();
                    m.menu.pointer(at.0, at.1);
                    if let Some(act) = m.menu.chosen() {
                        m.pressed.press(act);
                    }
                    self.parts_bump();
                }
                return;
            }
            c.menu = None;
            if button != MouseButton::Right {
                self.parts_bump();
                return;
            }
        }
        if let Some(e) = &mut c.rename {
            let now = Instant::now();
            let out = match (button, e.area) {
                (MouseButton::Left, Some(area)) => {
                    e.input
                        .press(&mut e.field, &mut self.gfx, area, at, self.mods, now)
                }
                (MouseButton::Right, Some(area)) => {
                    e.input
                        .secondary_press(&mut e.field, &mut self.gfx, area, at, now)
                }
                _ => e.input.other_press(at),
            };
            if out.taken() {
                self.parts_field_changed(out);
                return;
            }
        }
        if button == MouseButton::Right {
            // A part's row, or its tick: the row is selected and its menu opens at the pointer.
            if let Some(Hit::Row(RowId::Part(i)) | Hit::Tick(RowId::Part(i))) = c.hit(at)
                && c.report.is_none()
            {
                c.pick(RowId::Part(i));
                c.open_part_menu(i, at.0, at.1, false);
            }
            self.parts_bump();
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        let hit = c.hit(at);
        c.pressed = hit;
        // A scroll bar: a press on the thumb takes it, one on the track pages towards it and
        // holds it.
        match hit {
            Some(Hit::ListBar) => {
                let area = c.list_area;
                let out = c.list.pointer_press(area, at.0, at.1, Instant::now());
                if out.taken() {
                    c.pressed = None;
                }
            }
            Some(Hit::Diff(hunks_ui::Hit::Track)) => {
                // A page keeps a tenth of the view, as the main window's other scrollers; the
                // list keeps the ScrollArea's own page, a line less.
                c.diff.bar = c.diff.bar.overlap(f64::from(c.diff.area.h) * 0.1);
                let (bars, mut vp) = (diff_bars(c), diff_vp(c));
                let out = c.diff.bar.press(&mut vp, bars, at.0, at.1, Instant::now());
                if out.scrolled {
                    c.diff.scroll = vp.at().1 as f32;
                }
                if out.taken() {
                    c.pressed = None;
                }
            }
            _ => {}
        }
        self.parts_bump();
    }

    pub(super) fn parts_release(&mut self) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        let at = self.ui.mouse;
        if let Some(m) = c.menu.as_mut() {
            m.menu.pointer(at.0, at.1);
            if let Some(act) = m.pressed.release(m.menu.chosen().as_ref())
                && c.choose(act, false)
            {
                self.caret_reset();
            }
            self.parts_bump();
            return;
        }
        if let Some(e) = &mut c.rename
            && let Some(area) = e.area
        {
            let out = e
                .input
                .release(&mut e.field, &mut self.gfx, area, at, Instant::now());
            if out.taken() {
                self.parts_field_changed(out);
                return;
            }
        }
        let hit = c.pressed.take().filter(|h| Some(*h) == c.hit(at));
        // Each release is forwarded even when the bar did not take the press, so its hover
        // works.
        let area = c.list_area;
        let _ = c.list.pointer_release(area, at.0, at.1);
        let _ = c.diff.bar.release(diff_bars(c), at.0, at.1);
        match hit {
            Some(Hit::Row(row)) => {
                c.cancel_rename();
                c.pick(row);
                if c.narrow && matches!(row, RowId::File(_) | RowId::Stays) {
                    c.changes = true;
                }
            }
            Some(Hit::Tick(row)) => {
                c.cancel_rename();
                c.pick_and_toggle(row);
            }
            Some(Hit::Rename(i)) => {
                c.start_rename(i);
                self.caret_reset();
            }
            Some(Hit::RenameNote(k)) => {
                c.start_rename_new(k);
                self.caret_reset();
            }
            Some(Hit::UntickHeadings) => {
                c.cancel_rename();
                c.untick_headings();
            }
            Some(Hit::UntickNewNotes) => {
                c.cancel_rename();
                c.untick_new_notes();
            }
            Some(Hit::Diff(hunks_ui::Hit::Change(i))) => c.diff.current = i,
            Some(Hit::Step(back)) => c.step(back),
            Some(Hit::Changes) => {
                c.cancel_rename();
                c.changes = true;
            }
            Some(Hit::Parts) => c.changes = false,
            Some(Hit::Back) => self.parts_back(),
            Some(Hit::Discard) => self.parts_drop_review(),
            Some(Hit::CloseReport) => self.parts_drop_review(),
            Some(Hit::Undo) => {
                if let Some(report) = &c.report {
                    let path = report.run.clone();
                    self.run_undo_ask(path);
                }
            }
            Some(Hit::Apply) if c.rename.is_none() && c.apply_label().is_some() => {
                self.parts_apply()
            }
            _ => {}
        }
        self.parts_bump();
    }

    /// The repeat of a held track on either of the card's bars, when it is due; the deadline to
    /// wake for next.
    pub(super) fn parts_bar_tick(&mut self, now: Instant) -> Option<Instant> {
        let mut paged = false;
        let next = {
            let c = self.parts_review.as_mut()?;
            let mut next = None;
            // The rows list: the ScrollArea keeps its own viewport, its tick moves it itself.
            if let Some(due) = c.list.deadline() {
                if now < due {
                    next = Some(due);
                } else {
                    let area = c.list_area;
                    let out = c.list.tick(area, now);
                    paged |= out.scrolled;
                    next = c.list.deadline();
                }
            }
            // The comparison, on the state the diff was drawn with.
            if let Some(due) = c.diff.bar.deadline() {
                if now < due {
                    next = Some(next.map_or(due, |n: Instant| n.min(due)));
                } else {
                    let (bars, mut vp) = (diff_bars(c), diff_vp(c));
                    let out = c.diff.bar.tick(&mut vp, bars, now);
                    if out.scrolled {
                        c.diff.scroll = vp.at().1 as f32;
                        paged = true;
                    }
                    if let Some(after) = c.diff.bar.deadline() {
                        next = Some(next.map_or(after, |n: Instant| n.min(after)));
                    }
                }
            }
            next
        };
        if paged {
            self.parts_bump();
        }
        next
    }

    pub(super) fn parts_wheel(&mut self, dy: f32) {
        let Some(c) = self.parts_review.as_mut() else {
            return;
        };
        let (x, y) = self.ui.mouse;
        if let Some(m) = c.menu.as_mut() {
            if m.menu.scroll_by(dy) {
                self.parts_bump();
            }
            return;
        }
        if let Some(e) = &mut c.rename {
            let out = e.input.wheel((x, y), dy);
            if out.taken() {
                self.parts_field_changed(out);
                return;
            }
            if e.input.is_dragging() {
                return;
            }
        }
        if c.list_area.contains(x, y) {
            c.list.scroll_by((0., f64::from(dy)));
        } else if (!c.narrow || c.changes) && c.diff.area.contains(x, y) {
            c.diff.scroll_by(dy);
        } else {
            return;
        }
        self.parts_bump();
    }

    pub(super) fn parts_demo(&mut self, name: &str) -> bool {
        if matches!(
            name,
            "parts-report"
                | "parts-report-failed"
                | "parts-report-none"
                | "parts-report-record-failed"
                | "parts-report-copy-source-changed"
                | "parts-review-whitespace-match"
                | "parts-undone"
                | "parts-undo-refused"
                | "parts-report-new"
                | "parts-report-keep-new"
                | "parts-report-link-record-failed-new"
                | "parts-undo-new"
                | "parts-undo-permanent-new"
                | "parts-undo-bin-changed-new"
                | "parts-undo-unread-later-new"
                | "parts-undo-dirty-held-new"
                | "parts-undo-lost-record-new"
                | "parts-undo-recovery-new"
                | "parts-undo-unverified-new"
                | "parts-undone-new"
                | "parts-undone-record-failed-new"
        ) {
            return self.parts_report_demo(name);
        }
        if !matches!(
            name,
            "parts-review"
                | "parts-review-520"
                | "parts-review-520-changes"
                | "parts-review-min"
                | "parts-review-source"
                | "parts-review-heading-off"
                | "parts-review-rename"
                | "parts-review-rename-menu"
                | "parts-review-headings"
                | "parts-review-nothing"
                | "parts-review-changed"
                | "parts-review-bench"
                | "parts-review-keep-bench"
                | "parts-review-keep"
                | "parts-review-keep-menu"
                | "parts-review-keep-menu-off"
                | "parts-review-new"
                | "parts-review-new-clash"
                | "parts-review-new-off"
                | "parts-review-new-rename"
                | "parts-review-new-taken"
                | "parts-review-new-520"
                | "parts-review-new-put-menu"
                | "parts-review-new-put-list"
                | "parts-review-new-put-list-520"
                | "parts-review-new-put-list-duplicates"
                | "parts-review-new-put-limit"
                | "parts-review-new-put-field"
                | "parts-review-new-put-taken"
                | "parts-review-new-put-moved"
                | "parts-review-new-put-moved-520"
                | "parts-review-put-named"
        ) {
            return false;
        }
        let Some((plan, files)) = parts_ui::demo(name) else {
            return false;
        };
        self.parts_open_review(plan, files);
        if let Some(c) = self.parts_review.as_mut() {
            let heading = c.selected;
            match name {
                "parts-review-source" => c.pick(RowId::File(FileId::Source)),
                "parts-review-keep" | "parts-review-keep-menu" | "parts-review-keep-menu-off" => {
                    c.pick(RowId::Part(0));
                }
                "parts-review-changed" => {
                    c.write_error = Some(
                        "pasta.md changed since it was read. Nothing was written. Ask again."
                            .into(),
                    );
                }
                "parts-review-520-changes" => c.changes = true,
                "parts-review-new" | "parts-review-new-520" => {
                    if let Some(k) = demo_new_row(c, "quick-dinners.md") {
                        c.pick(RowId::NewNote(k));
                    }
                }
                "parts-review-new-clash" => {
                    if let Some(k) = demo_new_row(c, "shopping.md") {
                        c.pick(RowId::NewNote(k));
                    }
                }
                "parts-review-new-off" => {
                    if let Some(k) = demo_new_row(c, "quick-dinners.md") {
                        c.toggle(RowId::NewNote(k));
                        c.pick(RowId::NewNote(k));
                    }
                }
                "parts-review-new-rename" | "parts-review-new-taken" => {
                    if let Some(k) = demo_new_row(c, "shopping.md") {
                        c.start_rename_new(k);
                        if let Some(e) = c.rename.as_mut() {
                            e.field.set_text(if name == "parts-review-new-taken" {
                                "Shopping"
                            } else {
                                "Shopping list"
                            });
                        }
                        if name == "parts-review-new-taken" {
                            c.commit_rename();
                        }
                    }
                }
                // "Put in…" on line 3–4 (pasta.md): its row menu and list are opened by the
                // keys below, once the list is laid out.
                "parts-review-new-put-menu"
                | "parts-review-new-put-list"
                | "parts-review-new-put-list-520"
                | "parts-review-new-put-list-duplicates" => c.pick(RowId::Part(0)),
                "parts-review-new-put-limit" => {
                    let _ = c.put(mdshared_app::parts::MAX_NEW_NOTES, Target::Note(0));
                }
                "parts-review-new-put-field" | "parts-review-new-put-taken" => {
                    c.start_put_named(0);
                    if let Some(e) = c.rename.as_mut() {
                        e.field.set_text(if name == "parts-review-new-put-taken" {
                            "Shopping"
                        } else {
                            "Tomato sauces"
                        });
                    }
                    if name == "parts-review-new-put-taken" {
                        c.commit_rename();
                    }
                }
                "parts-review-new-put-moved" | "parts-review-new-put-moved-520" => {
                    let _ = c.put(0, Target::Note(1));
                }
                "parts-review-put-named" => {
                    // The AI's uncertain cucumber part is now filed under the owner's title.
                    let _ = c.put(4, Target::Named("Cucumber and yogurt"));
                }
                "parts-review-heading-off" => c.toggle(heading),
                "parts-review-rename" | "parts-review-rename-menu" => {
                    if let RowId::Heading(i) = heading {
                        c.start_rename(i);
                    }
                }
                "parts-review-nothing" => {
                    let ticked: Vec<_> = c
                        .rows
                        .iter()
                        .filter(|r| matches!(r.id, RowId::Part(_)) && r.check == Some((true, true)))
                        .map(|r| r.id)
                        .collect();
                    for row in ticked {
                        c.toggle(row);
                    }
                }
                _ => {}
            }
            if let RowId::Heading(_) = c.selected
                && c.change_count() > 1
            {
                c.diff.go_to(1);
            }
        }
        if name.starts_with("parts-review-new-put-menu")
            || name.starts_with("parts-review-new-put-list")
        {
            // Lay the list out, then the menu key opens the row menu, Enter its "Put in…".
            self.compose();
            self.parts_key(Key::Menu, None);
            if name.starts_with("parts-review-new-put-list") {
                self.parts_key(Key::Name(KeyName::Enter), None);
            }
        }
        if matches!(name, "parts-review-keep" | "parts-review-keep-menu") {
            self.parts_key(Key::Name(KeyName::Char('k')), None);
        }
        if name.starts_with("parts-review-keep-menu") {
            self.compose();
            self.parts_key(Key::Menu, None);
        } else if name == "parts-review-keep"
            && let Some(c) = self.parts_review.as_mut()
        {
            c.pick(RowId::File(FileId::Source));
            // Keep the marked part in view while the wide card previews the source.
            c.reveal = false;
        }
        if name == "parts-review-rename-menu" {
            // Layout the field, then open precisely the menu a user gets from Shift+F10.
            self.compose();
            self.mods.shift = true;
            self.parts_key(Key::Name(KeyName::F(10)), None);
            self.mods.shift = false;
        }
        true
    }

    /// The filing demos also work in a real window. For the trace demo, time one Space
    /// after its settled frame, through paint and present.
    pub(super) fn parts_run_demo(&mut self) {
        let Some(name) = self.args.task_demo.clone() else {
            return;
        };
        if !self.parts_demo(&name) || !self.trace.on {
            return;
        }
        let (action, key) = match name.as_str() {
            "parts-review-bench" => ("tick", KeyName::Space),
            "parts-review-keep-bench" => ("keep", KeyName::Char('k')),
            _ => return,
        };
        if let Some(c) = self.parts_review.as_mut() {
            c.pick(RowId::Part(0));
        }
        self.draw();
        let start = Instant::now();
        self.key_pressed(Key::Name(key), None);
        let changes_ms = start.elapsed().as_secs_f64() * 1000.0;
        self.draw();
        self.trace.line(&format!("parts review {action} (200000-byte note): {changes_ms:.3} ms update, {:.3} ms through present",
            start.elapsed().as_secs_f64() * 1000.0));
    }
}

/// The diff list's bar pair, as it was last drawn.
fn diff_bars(c: &Review) -> Bars {
    (hunks_ui::bar(c.diff.area, &c.diff), None)
}

/// The demo's new-note row named `file`.
fn demo_new_row(c: &Review, file: &str) -> Option<usize> {
    c.plan
        .new_notes()
        .find_map(|(k, n)| (n.file_name == file).then_some(k))
}

/// The diff list as `BarPointer` sees it: the content and the view down, the scroll as the
/// offset (the view as the bar draws it, the area's height).
fn diff_vp(c: &Review) -> Viewport {
    let mut vp = Viewport::new(
        (0.0, f64::from(c.diff.content)),
        (0.0, f64::from(c.diff.area.h)),
    );
    vp.offset = (0.0, f64::from(c.diff.scroll));
    vp
}

#[cfg(test)]
#[path = "parts_review_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "parts_put_tests.rs"]
mod put_tests;
