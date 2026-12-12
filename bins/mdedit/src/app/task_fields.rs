//! Route modal task fields through the toolkit (including press loss and the edit-menu timer).

use super::*;
use crate::keys::KeyName;
use crate::task_ui::{Focus, TaskKind};
use mdshared_ui::gfx::{Face, Gfx};
use mdshared_ui::textfield::{FieldArea, FieldHit, FieldInput, FieldOutcome, Preedit, TextField};

/// Whether the window's text fields take events and ticks now: not during a run, and not under
/// one of the window's open lists.
fn fields_live(s: &crate::task_ui::TaskScreen) -> bool {
    !s.busy()
        && !s.add_open
        && !s.dest_open
        && !s.options_open
        && !s.history_open
        && !s.parts.picker.is_open()
}

impl App {
    fn task_field_event(
        &mut self,
        focus: Focus,
        require_area: bool,
        event: impl FnOnce(&mut FieldInput, &mut TextField, &mut Gfx, FieldArea) -> FieldOutcome,
    ) -> bool {
        let Some(s) = self.task.as_mut().filter(|s| !s.busy()) else {
            return false;
        };
        let area = match s.field_area(focus) {
            Some(area) => area,
            None if require_area => return false,
            // A key or IME commit can arrive before the first frame. Text editing itself
            // does not depend on the field's rectangle.
            None => FieldArea::text_only(FieldHit {
                area: Rect::default(),
                face: Face::Ui,
                size: 13.5,
                scale: s.scale,
            }),
        };
        let Some((input, field)) = s.field_mut(focus) else {
            return false;
        };
        let out = event(input, field, &mut self.gfx, area);
        let menu = input.menu_open();
        if out == FieldOutcome::Focus {
            s.focus = focus;
            s.parts.key_focus = false;
        }
        if out == FieldOutcome::Edited && focus == Focus::Instruction {
            s.prompt_sel = None;
            if s.task == TaskKind::Parts {
                s.blocked = None;
            }
        }
        if menu {
            self.hide_tip();
        }
        if out.redraw() {
            if let Some(s) = self.task.as_mut() {
                s.tick += 1;
            }
            self.caret_reset();
            self.redraw();
        }
        out.taken()
    }

    fn task_field_each(
        &mut self,
        mut event: impl FnMut(&mut FieldInput, &mut TextField, &mut Gfx, FieldArea) -> FieldOutcome,
    ) -> bool {
        let Some(s) = self.task.as_ref().filter(|s| fields_live(s)) else {
            return false;
        };
        // The focused field's edit menu takes the event before any field behind it.
        let first = s.focus;
        std::iter::once(first)
            .chain(Focus::TEXT.into_iter().filter(|&f| f != first))
            .any(|f| self.task_field_event(f, true, &mut event))
    }

    pub(super) fn task_field_press(&mut self, secondary: bool) -> bool {
        let at = self.ui.mouse;
        let mods = self.mods;
        let now = Instant::now();
        let taken = self.task_field_each(|i, f, gfx, a| {
            if secondary {
                i.secondary_press(f, gfx, a, at, now)
            } else {
                i.press(f, gfx, a, at, mods, now)
            }
        });
        if taken && let Some(s) = self.task.as_mut() {
            s.take_back_notice();
            s.pressed = None;
            self.redraw();
        }
        taken
    }

    pub(super) fn task_field_other_press(&mut self) {
        let at = self.ui.mouse;
        self.task_field_each(|i, _, _, _| i.other_press(at));
    }

    pub(super) fn task_field_pointer(&mut self, at: (f32, f32)) -> bool {
        if !self.task.as_ref().is_some_and(|s| {
            s.field_inputs
                .iter()
                .any(|i| i.is_dragging() || i.menu_open())
        }) {
            return false;
        }
        let now = Instant::now();
        let taken = self.task_field_each(|i, f, gfx, a| i.pointer_move(f, gfx, a, at, now));
        if taken {
            let menu = self.task_edit_menu_open();
            self.set_cursor(if menu {
                CursorIcon::Default
            } else {
                CursorIcon::Text
            });
        }
        taken
    }

    pub(super) fn task_field_release(&mut self) -> bool {
        let at = self.ui.mouse;
        let now = Instant::now();
        self.task_field_each(|i, f, gfx, a| i.release(f, gfx, a, at, now))
    }

    pub(super) fn task_field_wheel(&mut self, dy: f32) -> bool {
        let at = self.ui.mouse;
        self.task_field_each(|i, _, _, _| i.wheel(at, dy))
    }

    pub(super) fn task_edit_menu_open(&self) -> bool {
        self.task
            .as_ref()
            .is_some_and(|s| s.field_inputs.iter().any(FieldInput::menu_open))
    }

    pub(super) fn task_field_key(&mut self, key: &KeyName, typed: Option<&str>) -> bool {
        let Some(focus) = self.task.as_ref().map(|s| s.focus) else {
            return false;
        };
        let mods = self.mods;
        self.task_field_event(focus, false, |i, f, gfx, a| {
            i.key(f, gfx, a, key, mods, typed)
        })
    }

    pub(super) fn task_field_preedit(&mut self, pre: Option<Preedit>) -> bool {
        let Some(s) = self.task.as_ref().filter(|s| {
            !s.add_open && !s.dest_open && !s.options_open && !s.parts.picker.is_open()
        }) else {
            return false;
        };
        self.task_field_event(s.focus, false, |i, f, _, _| i.preedit(f, pre))
    }

    /// The fields' next deadline, only while [`App::task_field_tick`] can reach them: a
    /// deadline armed in a field that a run or an open list has since covered would never be
    /// ticked, and would wake the window again and again until the field came back (release
    /// review 1.8.0, 10).
    pub(super) fn task_field_deadline(&self) -> Option<Instant> {
        let s = self
            .task
            .as_ref()
            .filter(|s| self.task_is_open() && fields_live(s))?;
        s.field_inputs.iter().filter_map(FieldInput::deadline).min()
    }

    pub(super) fn task_field_tick(&mut self, now: Instant) {
        self.task_field_each(|i, f, gfx, a| i.tick(f, gfx, a, now));
    }
}
