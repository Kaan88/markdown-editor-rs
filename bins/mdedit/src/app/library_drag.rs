//! Dragging a note in the notes library (D-130): a note row dragged onto a group or a section
//! is moved there, by the same write the pane's "Move to…" makes (`library_move`), so a library
//! file open with unsaved changes refuses it and no note file is copied, moved or deleted. The
//! drag itself is [`Drag::LibraryNote`]: it starts on a press on a note and becomes a move after
//! a few px, a plain click still opening the note, `Esc` abandons it, and a hold at the pane's
//! edge scrolls the list.
//!
//! In the manual sort (phase 3 of the work plan, item 4) a note also goes between two rows, its
//! line written just above the note it is dropped above (`move_note_before`, or
//! `add_note_before` and the removal from its old file, the order `library_move` keeps), and a
//! group row is dragged between two groups, its place kept in the library's `library.ini`
//! (`Order::move_group`). Sections are never dragged ("notes only, never sections", the
//! redesign's design of record, `docs/archive/library-redesign.md` 3.4); groups only in the
//! manual sort, where their order is the one shown.

use super::*;
use crate::keys::KeyName;
use crate::library_pane::{self, Kind, RowId};
use crate::ui::{Drag, PaneFace};
use std::time::Instant;

impl App {
    /// Whether row `i` of the notes pane is a note, the only row a drag starts on.
    pub(super) fn library_note_row(&self, i: usize) -> bool {
        self.ui
            .library
            .rows
            .get(i)
            .is_some_and(|r| matches!(r.kind, Kind::Note { .. }))
    }

    /// Whether a drag may start on row `i`: a note, and in the manual sort a group too.
    pub(super) fn library_drag_row(&self, i: usize) -> bool {
        self.library_note_row(i)
            || (self.library_manual()
                && self
                    .ui
                    .library
                    .rows
                    .get(i)
                    .is_some_and(|r| r.kind == Kind::Group))
    }

    /// A press on note row `i` at `(x, y)`: the drag waits to move, and the pane holds the note
    /// by what it is, so the release acts on this note whatever the rows become meanwhile.
    pub(super) fn library_drag_press(&mut self, i: usize, x: f32, y: f32) {
        self.ui.library.hold(i);
        self.ui.drag = Some(Drag::LibraryNote {
            row: i,
            x,
            y,
            moving: false,
        });
    }

    /// The notes pane's list as the last frame painted it, its foot rows left out (F7); the
    /// pane's whole list before any frame painted it.
    pub(super) fn library_list_area(&self) -> Option<Rect> {
        let area = self.areas.files.map(library_pane::list)?;
        Some(
            self.ui
                .library
                .painted
                .filter(|p| p.x == area.x && p.y == area.y && p.w == area.w)
                .unwrap_or(area),
        )
    }

    /// The pointer moved while a note is held: the heading it would go into is marked, and a
    /// pointer at the pane's edge starts the scroll.
    pub(super) fn library_drag(&mut self, x: f32, y: f32) {
        self.library_drag_aim(x, y);
        self.library_drag_arm(x, y);
        self.set_cursor(CursorIcon::Grabbing);
        self.redraw();
    }

    /// Marks where the held note or group would go if let go at `(x, y)`.
    fn library_drag_aim(&mut self, x: f32, y: f32) {
        let manual = self.library_manual();
        match self.library_list_area() {
            Some(area) => self.ui.library.aim(x, y, area, manual),
            None => (self.ui.library.drop, self.ui.library.gap) = (None, None),
        }
    }

    /// While a note is held at the top or the bottom of the pane, a scroll step a tick, so a
    /// note can go to a heading that was out of sight when the drag began. Only over the pane:
    /// a pointer carried over the editor at that height scrolls nothing.
    fn library_drag_arm(&mut self, x: f32, y: f32) {
        let Some(area) = self.library_list_area() else {
            return;
        };
        let over = x >= area.x && x < area.right();
        let near = y < area.y + 12.0 || y > area.bottom() - 12.0;
        self.ui.autoscroll_due = (over && near).then(|| Instant::now() + AUTOSCROLL_TICK);
    }

    /// One step of that scroll, and the pointer's place looked at again.
    pub(super) fn library_drag_scroll(&mut self) {
        let Some(area) = self.library_list_area() else {
            return;
        };
        let (x, y) = self.ui.mouse;
        let over = x >= area.x && x < area.right();
        let step = if !over {
            0.0
        } else if y < area.y + 12.0 {
            -mdshared_ui::pane::ROW
        } else if y > area.bottom() - 12.0 {
            mdshared_ui::pane::ROW
        } else {
            0.0
        };
        if step != 0.0 {
            self.ui.library.scroll_by(step);
            self.library_drag_aim(x, y);
            self.redraw();
        }
        self.library_drag_arm(x, y);
    }

    /// A key while a note is held and moving: `Esc` puts it back where it was, and every other
    /// key is kept from the pane and the text, so nothing rebuilds the rows or acts on a row
    /// mid-drag (audit 4, C2). True when the key was taken here.
    /// A press that has not moved yet is let go of by `Esc` too, which then goes on to do what it
    /// does (close the palette, leave the pane): nothing showed that a note was held.
    pub(super) fn library_drag_key(&mut self, name: Option<&KeyName>) -> bool {
        let Some(Drag::LibraryNote { moving, .. }) = self.ui.drag else {
            return false;
        };
        if name == Some(&KeyName::Escape) {
            self.library_drag_cancel();
            return moving;
        }
        moving
    }

    /// Whether a screen is over the notes pane, or the pane no longer shows the notes: a note
    /// pressed there is let go of ([`App::library_drag_cancel`]).
    pub(super) fn library_press_lost(&self) -> bool {
        !(self.ui.panes.files && self.ui.library.on)
            || self.ui.settings.is_some()
            || self.plan_is_open()
            || self.ai_panel_open()
            || self.parts_review_open()
            || self.notes_plan_open()
            || self.task_is_open()
            || self.palette_open()
    }

    /// The one way a held note or group is let go of without a drop, moving or not yet: `Esc`,
    /// the pane switched or shut, the window's size changed, the palette or another screen over
    /// the pane, the library's folder changed (review of #53, F9). The release that follows does
    /// nothing.
    pub(super) fn library_drag_cancel(&mut self) {
        if self.ui.drop_library_press() {
            self.set_cursor(CursorIcon::Default);
            self.redraw();
        }
    }

    /// The button came up on a press that held a note: without a move it is the click a note row
    /// always was, with one it is a drop. Either acts on the note pressed, found by what it is,
    /// and on nothing when that note is no longer in the rows.
    pub(super) fn library_note_release(&mut self, moving: bool) {
        let held = self.ui.library.held_at;
        if moving {
            self.library_drag_release();
        } else {
            self.set_cursor(CursorIcon::Default);
            if let Some(row) = held {
                self.activate(Hit::LibraryRow(row));
            }
        }
        self.ui.library.let_go();
    }

    /// The button came up: the note goes under the heading it was dropped on. A pointer that is
    /// not on a row, or on the note's own heading, moves nothing and says nothing.
    fn library_drag_release(&mut self) {
        self.ui.autoscroll_due = None;
        self.set_cursor(CursorIcon::Default);
        let (x, y) = self.ui.mouse;
        self.library_drag_aim(x, y);
        let (target, gap) = (self.ui.library.drop, self.ui.library.gap);
        self.ui.library.drop = None;
        self.ui.library.gap = None;
        if let (Some(at), Some(source)) = (gap, self.ui.library.held_at) {
            self.library_gap_drop(source, at);
            return;
        }
        let (Some(target), Some(source)) = (target, self.ui.library.held_at) else {
            return;
        };
        let Some((file, section)) = self.ui.library.row_place(target) else {
            return;
        };
        let Some(row) = self.ui.library.rows.get(source).cloned() else {
            return;
        };
        let Kind::Note { path, line, .. } = row.kind else {
            return;
        };
        let Some(from) = self.ui.library.group_file(source) else {
            return;
        };
        if self.library_move(&from, line, &row.label, &path, &file, &section) {
            // Where it went, in sight, its cursor row following it when the pane has the
            // keyboard: the note may have left the part of the tree that was on screen.
            self.ui.library.unfold_to(&file, &section);
            self.library_rows();
            self.ui
                .library
                .follow(RowId::note(library_pane::key_of(&file, &section), path));
            self.redraw();
        }
    }

    /// A drop between two rows in the manual sort: the held group goes above the group on row
    /// `at` (after the last when there is none), the held note just above the note on row `at`
    /// or at the end of the place above it. Nothing is said when nothing moved.
    fn library_gap_drop(&mut self, source: usize, at: usize) {
        let Some(row) = self.ui.library.rows.get(source).cloned() else {
            return;
        };
        match row.kind {
            Kind::Group => {
                let held = PathBuf::from(&row.key);
                let before = library_pane::group_drop(&self.ui.library.rows, at)
                    .and_then(|i| self.ui.library.rows.get(i))
                    .map(|r| PathBuf::from(&r.key));
                self.library_move_group(&held, before.as_deref());
            }
            Kind::Note { path, line, .. } => {
                let Some(place) = library_pane::note_drop(&self.ui.library.rows, at) else {
                    return;
                };
                let (Some(file), Some(from)) = (
                    self.ui.library.group_file(place.group),
                    self.ui.library.group_file(source),
                ) else {
                    return;
                };
                // The note the drop is above, as the rows have it, for the write to find again.
                let above = match self.ui.library.rows.get(at).map(|r| &r.kind) {
                    Some(Kind::Note { path, .. }) => Some(path.clone()),
                    _ => None,
                };
                let before = match (place.before, above.as_deref()) {
                    (Some(line), Some(note)) => Some(super::library_write::Before {
                        line,
                        note,
                        section: &place.section,
                    }),
                    (Some(_), None) => return,
                    (None, _) => None,
                };
                if self.library_move_before(
                    &from,
                    line,
                    &row.label,
                    &path,
                    &file,
                    &place.section,
                    before,
                ) {
                    self.ui.library.unfold_to(&file, &place.section);
                    self.library_rows();
                    self.ui.library.follow(RowId::note(
                        library_pane::key_of(&file, &place.section),
                        path,
                    ));
                    self.redraw();
                }
            }
            _ => {}
        }
    }

    /// Moves the group whose file is `held` above the group whose file is `before` (to the end
    /// for `None`) in the library's manual order, and keeps the order in its `library.ini`. The
    /// move is made on the order the file holds now, not on the one read before the press:
    /// another window may have chosen a sort or moved a group since, and that is kept. A sort
    /// that is no longer the manual one moves nothing (review of #53, F3).
    pub(super) fn library_move_group(&mut self, held: &Path, before: Option<&Path>) {
        if self.disk_busy() {
            return;
        }
        let library = self.docs.library.clone();
        let held = held.to_owned();
        let before = before.map(Path::to_owned);
        let work = move || {
            let dir = &library.dir;
            let stamp = library_pane::order_stamp(dir);
            let read = library_pane::read_order(dir);
            let mut order = read.clone();
            let (order, notice) = if read.sort != mdshared_app::library::order::Sort::Manual {
                (
                    read,
                    Some(crate::commands::strings::LIBRARY_SORT_CHANGED.to_owned()),
                )
            } else if order.move_group(&library, &held, before.as_deref()) {
                super::library_write::commit_order_on_disk(dir, &read, &order)
            } else {
                (read, None)
            };
            super::plan_write::SplitWork::ListingEdited(Box::new(move |app, present| {
                let busy = notice.as_deref() == Some(crate::commands::strings::LIBRARY_WRITE_BUSY);
                if let Some(why) = notice {
                    app.docs.fail_toast(&why);
                }
                if app.docs.library.dir == library.dir && present && !busy {
                    app.library_accept_order(order, stamp);
                    app.docs.rearrange_library();
                    app.library_build();
                    app.ui
                        .library
                        .follow(RowId::Fold(held.to_string_lossy().into_owned()));
                } else {
                    app.library_after_disk_change(None, u64::MAX);
                }
                app.redraw();
            }))
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            if let super::plan_write::SplitWork::ListingEdited(deliver) = work() {
                deliver(self, true);
            }
        } else {
            self.start_split_work(work);
        }
    }

    /// `--library-demo drag`: the notes pane with a note held over another heading, for a shot;
    /// `ai-menu`: a section's menu open, the AI task at its head (pictures plan 4.2). The library
    /// is made up; nothing is read or written.
    pub(super) fn library_demo(&mut self, name: &str) -> bool {
        if name != "drag" && name != "ai-menu" && name != "group-menu" {
            return false;
        }
        use mdshared_app::files::FileStamp;
        use mdshared_app::library::{Entry, Group, Library};
        let dir = PathBuf::from("D:/notes/library");
        let entry = |title: &str, sections: &[&str], path: &str| Entry {
            title: title.to_string(),
            path: dir.join(path),
            sections: sections.iter().map(|s| (*s).to_string()).collect(),
            line: 1,
            missing: false,
        };
        let groups = vec![
            Group {
                name: "Japan 2025".to_string(),
                home: Some("Japan 2025".into()),
                file: dir.join("japan.md"),
                stamp: FileStamp::Missing,
                sections: vec![
                    vec!["Tokyo".to_string()],
                    vec!["Tokyo".to_string(), "Food".to_string()],
                ],
                entries: vec![
                    entry(
                        "Asakusa and the river",
                        &["Tokyo"],
                        "Japan 2025/Tokyo/asakusa.md",
                    ),
                    entry(
                        "Ramen",
                        &["Tokyo", "Food"],
                        "Japan 2025/Tokyo/Food/ramen.md",
                    ),
                    entry("Packing list", &[], "japan-packing.md"),
                ],
            },
            Group {
                name: "Personal".to_string(),
                home: Some("Personal".into()),
                file: dir.join("personal.md"),
                stamp: FileStamp::Missing,
                sections: vec![
                    vec!["Money".to_string()],
                    vec!["Money".to_string(), "2025".to_string()],
                ],
                entries: vec![
                    entry("Inbox", &[], "inbox.md"),
                    entry("Taxes", &["Money"], "Personal/Money/taxes.md"),
                ],
            },
        ];
        self.docs.hold_library(Library {
            dir,
            groups,
            omitted: 0,
        });
        self.ui.panes.files = true;
        self.ui.set_pane_face(PaneFace::Notes);
        self.ui.library.checked = Some(Instant::now());
        self.library_build();
        self.ui.library.focused = true;
        self.compose();
        if name == "ai-menu" || name == "group-menu" {
            // A section's menu, or a group's: each ends with its row that asks before it deletes.
            let label = if name == "ai-menu" {
                "Tokyo"
            } else {
                "Japan 2025"
            };
            let Some(tokyo) = self.ui.library.rows.iter().position(|r| r.label == label) else {
                return true;
            };
            self.ui.library.set_cur(tokyo);
            let (x, y) = self
                .hit_rect(Hit::LibraryRow(tokyo))
                .map_or((60.0, 140.0), |r| (r.x + 70.0, r.cy()));
            self.ui.mouse = (x, y);
            self.library_row_menu(tokyo, x, y, false);
            return true;
        }
        let at = |label: &str| self.ui.library.rows.iter().position(|r| r.label == label);
        let (Some(from), Some(to)) = (at("Asakusa and the river"), at("Food")) else {
            return true;
        };
        self.ui.library.set_cur(from);
        self.ui.library.hold(from);
        self.ui.library.drop = Some(to);
        if let Some(row) = self.hit_rect(Hit::LibraryRow(to)) {
            self.ui.mouse = (row.x + 96.0, row.cy());
        }
        self.ui.drag = Some(Drag::LibraryNote {
            row: from,
            x: self.ui.mouse.0,
            y: self.ui.mouse.1 - 40.0,
            moving: true,
        });
        true
    }
}
