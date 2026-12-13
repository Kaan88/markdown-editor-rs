//! Pointer, wheel and keyboard input: hover, drags, clicks, selection and keys. Adapted from the
//! viewer's `bins/mdv-app/src/app/input.rs`; the text area's selection follows DESIGN.md section 8.

use super::*;
use crate::docs::EditOp;
use crate::keys::{self, KeyName};
use crate::ui::{BarField, BarItem, Popup, SelectUnit};
use mdedit_core::selection::{self, Motion, Unit};
use mdshared_ui::gfx::Face;
use mdshared_ui::textfield::{EditKey, FieldHit};
use winit::event::{KeyEvent, MouseScrollDelta};

/// The text area's vertical and horizontal scrollbars (track, thumb) and its geometry.
type TextBars = (Option<(Rect, Rect)>, Option<(Rect, Rect)>, view::Geom);

fn unit_of(u: SelectUnit) -> Unit {
    match u {
        SelectUnit::Grapheme => Unit::Grapheme,
        SelectUnit::Word => Unit::Word,
        SelectUnit::Line => Unit::Line,
    }
}

impl App {
    // ---- pointer -----------------------------------------------------------------------------

    pub(super) fn pointer_moved(&mut self, x: f32, y: f32) {
        let was = self.ui.mouse;
        self.ui.mouse = (x, y);
        if self.picture_open() {
            return;
        }
        // A saved prompt's Modify button in the AI menu lights up under the pointer: a frame
        // when the pointer crosses its edge, though the menu's row stays the same.
        let ai_menu = self.ui.popup.as_ref().and_then(|p| {
            if p.kind == PopupKind::Ai {
                Some(p.root())
            } else {
                p.sub().filter(|_| p.sub_kind() == Some(PopupKind::Ai))
            }
        });
        if let Some(menu) = ai_menu
            && crate::ai_ui::menu_modify_at(menu, was) != crate::ai_ui::menu_modify_at(menu, (x, y))
        {
            self.wants_frame = true;
        }
        if self.plan_is_open() {
            self.plan_pointer(x, y);
            return;
        }
        if self.ai_panel_open() {
            self.ai_pointer(x, y);
            return;
        }
        if self.parts_review_open() {
            self.parts_pointer(x, y);
            return;
        }
        if self.notes_plan_open() {
            self.notes_plan_pointer(x, y);
            return;
        }
        if self.task_is_open() {
            self.task_pointer(x, y);
            return;
        }
        if self.palette_open() {
            self.palette_pointer(x, y);
            return;
        }
        if self.ui.settings.is_some() {
            self.settings_pointer(x, y);
            return;
        }
        if let Some(drag) = self.ui.drag {
            self.drag_to(drag, x, y);
            self.redraw();
            return;
        }
        let edge = self.edge_at(x, y);
        let in_menu = self.ui.popup.as_ref().is_some_and(|p| p.contains(x, y));
        if let Some(p) = self.ui.popup.as_mut()
            && p.pointer(x, y, Instant::now())
        {
            self.wants_frame = true;
        }
        let hit = if edge.is_some() || in_menu {
            None
        } else {
            self.hit_at(x, y)
        };
        if hit != self.ui.hover {
            self.ui.hover = hit;
            self.redraw();
        }
        self.update_tip(hit, (x, y), Instant::now());
        if let Some(d) = self.ui.dialog.as_ref() {
            let row = match &self.ui.results.replace.confirm {
                Some(cf) if crate::replace_ui::is_confirm(d.kind) => {
                    cf.row_at(d.list, d.scroll, x, y)
                }
                _ => overlays::dialog_row_at(d, x, y),
            };
            if row != self.ui.dlg_hover_row {
                self.ui.dlg_hover_row = row;
                self.redraw();
            }
        }
        let on_page = edge.is_none()
            && !in_menu
            && self.on_page(x, y)
            && hit != Some(Hit::ScrollBar(Scroller::Page));
        let cursor = match (edge, hit) {
            _ if on_page => self.preview_hover(x, y),
            (Some(dir), _) => CursorIcon::from(dir),
            (
                None,
                Some(
                    Hit::Text
                    | Hit::Other
                    | Hit::Find
                    | Hit::Replace
                    | Hit::ResultsReplace
                    | Hit::ResultsFolder
                    | Hit::ResultsKinds,
                ),
            ) => CursorIcon::Text,
            (None, Some(Hit::Splitter | Hit::Divider)) => CursorIcon::ColResize,
            (None, Some(Hit::ResultsEdge)) => CursorIcon::RowResize,
            (
                None,
                Some(Hit::Fold(_) | Hit::FoldBox(_) | Hit::Bookmark(_) | Hit::CopyChange { .. }),
            ) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
        self.set_cursor(cursor);
    }

    /// Points the tooltip at what is under the pointer, which is at `(x, y)` now: a control's
    /// tip counts its delay from the pointer coming to rest there (`Tooltip::hover_at`), so it
    /// is asked on every move, not only when the control changes; moving to a neighbour while a
    /// tip shows shows the neighbour's at once. A move that changes neither the control nor the
    /// pointer's place is no work at all: no text is asked for and nothing is cloned.
    pub(super) fn update_tip(&mut self, hit: Option<Hit>, at: (f32, f32), now: Instant) {
        let point = (hit, at);
        if self.ui.tip_point == Some(point) {
            return;
        }
        self.ui.tip_point = Some(point);
        let over = hit.and_then(|h| {
            let text = chrome::tooltip(h, &self.docs, self.maximized)
                .or_else(|| self.ui.results.replace.tip(h))?;
            Some(mdshared_ui::tooltip::Over {
                key: h,
                text,
                anchor: self.hit_rect(h).unwrap_or_default(),
            })
        });
        if self.ui.tip.hover_at(now, over, at) {
            self.redraw();
        }
    }

    /// The buffer offset under `(x, y)`, clamped into the text area first.
    pub(super) fn text_offset(&mut self, x: f32, y: f32) -> Option<usize> {
        let region = self.areas.text;
        let i = self.docs.active()?;
        let doc = &mut self.docs.tabs[i];
        let area = view::text_area(doc, region);
        if area.w < 1.0 || area.h < 1.0 {
            return None;
        }
        let x = x.clamp(area.x, area.right() - 1.0);
        let y = y.clamp(area.y, area.bottom() - 1.0);
        self.view.hit(doc, region, self.scale, x, y)
    }

    /// The line and visual column under the pointer for a column selection: the character's
    /// column, or past a line's end the column the pointer is over, so the rectangle keeps its
    /// width over short lines (a wrapped line counts in its own, logical, columns).
    fn column_at(&mut self, x: f32, y: f32) -> Option<(usize, usize)> {
        let offset = self.text_offset(x, y)?;
        let region = self.areas.text;
        let i = self.docs.active()?;
        let doc = &mut self.docs.tabs[i];
        let area = view::text_area(doc, region);
        let x = x.clamp(area.x, area.right() - 1.0);
        let extra = self
            .view
            .columns_past_end(doc, region, self.scale, x, offset);
        let (line, col) = doc.ready()?.line_col(offset);
        Some((line, col + extra))
    }

    pub(super) fn drag_to(&mut self, drag: Drag, x: f32, y: f32) {
        match drag {
            Drag::Preview => self.preview_drag(x, y),
            Drag::Title { x: x0, y: y0 } => {
                if title_moved((x0, y0), (x, y)) {
                    self.ui.drag = None;
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
            }
            Drag::Tab {
                index,
                x: start,
                moving,
            } => {
                let moving = moving || (x - start).abs() > 5.0;
                let mut index = index;
                if moving {
                    let target =
                        self.hits[Region::Title.index()]
                            .iter()
                            .find_map(|(h, r)| match h {
                                Hit::Tab(j) if x >= r.x && x < r.right() => Some(*j),
                                _ => None,
                            });
                    if let Some(t) = target.filter(|&t| t != index)
                        && self.docs.move_tab(index, t)
                    {
                        index = t;
                    }
                }
                self.ui.drag = Some(Drag::Tab {
                    index,
                    x: start,
                    moving,
                });
            }
            Drag::LibraryNote {
                row,
                x: start,
                y: start_y,
                moving,
            } => {
                let moving = moving || (x - start).abs() > 4.0 || (y - start_y).abs() > 4.0;
                if moving {
                    self.library_drag(x, y);
                }
                self.ui.drag = Some(Drag::LibraryNote {
                    row,
                    x: start,
                    y: start_y,
                    moving,
                });
            }
            Drag::Splitter { x: start, width } => {
                let (w, _) = self.logical();
                let max = PANE_MAX.min(w - crate::ui::PAGE_MIN).max(PANE_MIN);
                self.ui.panes.files_w = (width + (x - start)).clamp(PANE_MIN, max).round();
            }
            Drag::Divider => {
                if let Some(d) = self.areas.divider {
                    self.docs.split_ratio = d.ratio_at(x);
                }
            }
            Drag::ResultsEdge { y: start, h } => {
                // Up makes the panel taller; the text keeps what RESULTS_TEXT_MIN leaves it.
                let room = self.areas.text.h + self.areas.results.map_or(0.0, |r| r.h);
                self.ui.results.height = crate::results::dragged_height(h + (start - y), room);
            }
            // Every bar of the main window is `BarPointer`'s (`app/bars.rs`), the press it took
            // its own until the release, also when the bar has gone away under it.
            Drag::Thumb { .. } => self.bar_drag(x, y),
            Drag::Minimap { grab, doc, slot } => self.minimap_drag(doc, slot, y, grab),
            Drag::Column { line, col } => {
                let Some((to_line, to_col)) = self.column_at(x, y) else {
                    return;
                };
                if let Some(r) = self.docs.active_ready_mut() {
                    r.select_column((line, col), (to_line, to_col));
                    view::reveal_no_margin(r, r.view.sel.caret);
                }
                let area = self
                    .docs
                    .active_doc()
                    .map_or(self.areas.text, |d| view::text_area(d, self.areas.text));
                let outside = !area.contains(x, y);
                if outside && self.ui.autoscroll_due.is_none() {
                    self.ui.autoscroll_due = Some(Instant::now() + AUTOSCROLL_TICK);
                } else if !outside {
                    self.ui.autoscroll_due = None;
                }
                self.redraw();
            }
            Drag::Select { unit, origin } => {
                let Some(offset) = self.text_offset(x, y) else {
                    return;
                };
                if let Some(r) = self.docs.active_ready_mut() {
                    r.view.sel =
                        selection::drag_to(&r.buffer, origin.0..origin.1, unit_of(unit), offset);
                    // No margin: a pointer inside the text must not scroll it; outside it, the
                    // auto-scroll timer does.
                    view::reveal_no_margin(r, r.view.sel.caret);
                }
                let area = self
                    .docs
                    .active_doc()
                    .map_or(self.areas.text, |d| view::text_area(d, self.areas.text));
                let outside = !area.contains(x, y);
                if outside && self.ui.autoscroll_due.is_none() {
                    self.ui.autoscroll_due = Some(Instant::now() + AUTOSCROLL_TICK);
                } else if !outside {
                    self.ui.autoscroll_due = None;
                }
            }
            Drag::FindSelect => {
                if let Some(hit) = self.field_hit() {
                    let now = Instant::now();
                    let field = self.ui.field_mut();
                    if self
                        .field_pointer
                        .pointer_move(field, &mut self.gfx, hit, (x, y), now)
                    {
                        self.caret_reset();
                    }
                }
            }
        }
    }

    /// Scroll geometry of a list scroller: (view area, content, view, offset), logical px.
    pub(super) fn scroll_geom(&self, target: Scroller) -> Option<(Rect, f32, f32, f32)> {
        match target {
            Scroller::Files if self.ui.outline.on => {
                let out = &self.ui.outline;
                let list = crate::outline::list(self.areas.files?);
                Some((list, out.content, out.view, out.scroll))
            }
            Scroller::Files if self.ui.library.on => {
                let lib = &self.ui.library;
                let list = crate::library_pane::list(self.areas.files?);
                Some((list, lib.content, lib.view, lib.scroll))
            }
            Scroller::Files => {
                let list = panes::files_list(self.areas.files?);
                Some((
                    list,
                    self.ui.panes.files_content,
                    self.ui.panes.files_view,
                    self.ui.panes.files_scroll,
                ))
            }
            Scroller::Dialog => {
                let d = self.ui.dialog.as_ref()?;
                Some((d.list, d.content, d.view, d.scroll))
            }
            Scroller::Results => {
                let res = &self.ui.results;
                let list = res.list_area(self.areas.results?);
                Some((list, res.content, res.view, res.scroll))
            }
            Scroller::Page => {
                let (content, view, top) = self.preview.as_ref()?.extent(self.scale);
                Some((self.areas.preview?, content, view, top))
            }
            Scroller::Text | Scroller::TextH | Scroller::OtherText | Scroller::OtherTextH => None,
        }
    }

    pub(super) fn set_scroll(&mut self, target: Scroller, offset: f32) {
        match target {
            Scroller::Files if self.ui.outline.on => {
                let cur = self.ui.outline.scroll;
                self.ui.outline.scroll_by(offset - cur);
            }
            Scroller::Files if self.ui.library.on => {
                let cur = self.ui.library.scroll;
                self.ui.library.scroll_by(offset - cur);
            }
            Scroller::Files => {
                let cur = self.ui.panes.files_scroll;
                self.ui.panes.scroll_by(offset - cur);
            }
            Scroller::Dialog => {
                if let Some(d) = self.ui.dialog.as_mut() {
                    d.scroll = offset.clamp(0.0, (d.content - d.view).max(0.0)).round();
                }
            }
            Scroller::Results => {
                let cur = self.ui.results.scroll;
                self.ui.results.scroll_by(offset - cur);
            }
            Scroller::Page => {
                let scale = self.scale;
                if let Some(pane) = self.preview.as_mut() {
                    pane.scroll_to(offset * scale);
                }
            }
            Scroller::Text | Scroller::TextH | Scroller::OtherText | Scroller::OtherTextH => {}
        }
    }

    /// The text's scroll geometry: (vertical track and thumb, horizontal track and thumb, lines,
    /// view lines, extent, view width).
    pub(super) fn text_bars(&mut self, pane: usize) -> Option<TextBars> {
        let region = self.pane_region(pane)?;
        let (view, scale) = (&mut self.view, self.scale);
        self.docs
            .with_pane(pane, |doc| {
                let g = view.layout(doc, region, scale)?;
                let r = doc.ready()?;
                Some((g.vbar(), g.hbar(r.view.left), g))
            })
            .flatten()
    }

    /// The text region of pane 0 (the one with the keyboard) or 1 (the second pane).
    pub(super) fn pane_region(&self, pane: usize) -> Option<Rect> {
        match pane {
            0 => Some(self.areas.text),
            _ => self.areas.other.map(|o| {
                let minimap = self.areas.minimap_other.is_some();
                crate::ui::split_inner(o, self.docs.other_left, 1.0 / self.scale, minimap)
            }),
        }
    }

    /// Runs `f` on the ready document of pane 0 or 1, with the view that pane shows.
    pub(super) fn with_pane_ready<T>(
        &mut self,
        pane: usize,
        f: impl FnOnce(&mut crate::docs::Ready) -> T,
    ) -> Option<T> {
        self.docs
            .with_pane(pane, |doc| doc.ready_mut().map(f))
            .flatten()
    }

    /// The pane that shows view `slot` of document `doc`: 0 for the one with the keyboard.
    fn minimap_pane(&self, doc: mdedit_highlight::DocId, slot: u8) -> usize {
        let active = self.docs.active_doc();
        if active.map(|d| d.id) != Some(doc) {
            return 1;
        }
        // The active document is in pane 0, unless both panes show it and the view asked about
        // is the one in the second.
        match active.and_then(|d| d.ready()) {
            Some(r) if self.docs.same_file && r.view.slot != slot => 1,
            _ => 0,
        }
    }

    /// The column's top, the window and the view's geometry now, for the minimap of view `slot`
    /// of document `doc`. Both panes' columns have the same top and height, so a drag that
    /// outlives the roles of the panes changing still finds its column.
    fn minimap_now(
        &mut self,
        doc: mdedit_highlight::DocId,
        slot: u8,
    ) -> Option<(f32, minimap::Plan, view::Geom)> {
        let pane = self.minimap_pane(doc, slot);
        let rect = self
            .minimap_rect(pane)
            .or_else(|| self.minimap_rect(1 - pane))?;
        let region = match (pane, self.areas.other) {
            (1, Some(o)) => {
                let minimap = self.areas.minimap_other.is_some();
                crate::ui::split_inner(o, self.docs.other_left, 1.0 / self.scale, minimap)
            }
            _ => self.areas.text,
        };
        let scale = self.scale;
        let view = &mut self.view;
        let (g, plan) = self
            .docs
            .with_pane(pane, |d| {
                let g = view.layout(d, region, scale)?;
                let plan = make_plan(d.ready_mut()?, &g, rect, scale);
                Some((g, plan))
            })
            .flatten()?;
        Some((rect.y, plan, g))
    }

    fn minimap_scroll(&mut self, pane: usize, g: &view::Geom, first: f64) {
        self.with_pane_ready(pane, |r| view::map_scroll(r, g, first));
    }

    /// A press on the minimap of view `slot` of document `doc`. Inside the band it grabs the
    /// band where it was pressed; outside it centres the view on the line pressed and then holds
    /// the band as it stands after that.
    fn minimap_press(&mut self, doc: mdedit_highlight::DocId, slot: u8, y: f32) {
        let Some((top, plan, g)) = self.minimap_now(doc, slot) else {
            return;
        };
        let yd = ((y - top) * self.scale) as f64;
        let (b0, b1) = plan.band();
        let grab = if yd >= b0 as f64 && yd < b1 as f64 {
            yd - b0 as f64
        } else {
            let first = plan.first_to_centre_on(yd);
            let pane = self.minimap_pane(doc, slot);
            self.minimap_scroll(pane, &g, first);
            match self.minimap_now(doc, slot) {
                Some((_, after, _)) => yd - after.band().0 as f64,
                None => return,
            }
        };
        self.ui.drag = Some(Drag::Minimap {
            grab: grab as f32,
            doc,
            slot,
        });
    }

    /// The pointer at `y` with the band held `grab` device px below its top.
    pub(super) fn minimap_drag(
        &mut self,
        doc: mdedit_highlight::DocId,
        slot: u8,
        y: f32,
        grab: f32,
    ) {
        let Some((top, plan, g)) = self.minimap_now(doc, slot) else {
            return;
        };
        let yd = ((y - top) * self.scale) as f64;
        let first = plan.first_for_band_top(yd - grab as f64);
        let pane = self.minimap_pane(doc, slot);
        self.minimap_scroll(pane, &g, first);
    }

    /// A press on a scrollbar: grabs the thumb, or pages towards the press (`app/bars.rs`).
    fn scrollbar_press(&mut self, target: Scroller, x: f32, y: f32) {
        self.bar_press(target, x, y);
    }

    /// A left press in the text (or its gutter) of the pane that has the keyboard: puts the
    /// caret, extends the selection or starts a drag, by the number of clicks.
    fn text_press(&mut self, x: f32, y: f32, clicks: u32) {
        let Some(offset) = self.text_offset(x, y) else {
            return;
        };
        self.docs.navigation_revision = self.docs.navigation_revision.wrapping_add(1);
        self.docs.seal();
        let shift = self.mods.shift;
        let (ctrl, alt) = (self.mods.ctrl, self.mods.alt);
        // A column selection can start past a line's end.
        let pressed_past_end = if clicks == 1 && alt && !ctrl {
            self.column_at(x, y)
                .zip(self.docs.active_ready().map(|r| r.line_col(offset)))
                .map_or(0, |(at, own)| at.1.saturating_sub(own.1))
        } else {
            0
        };
        let Some(r) = self.docs.active_ready_mut() else {
            return;
        };
        // Alt and a drag select a column; Ctrl and a click add a caret.
        if clicks == 1 && alt && !ctrl {
            let (line, col) = r.line_col(offset);
            r.view.extra.clear();
            r.view.sel = mdedit_core::Selection::at(offset);
            self.ui.drag = Some(Drag::Column {
                line,
                col: col + pressed_past_end,
            });
            self.caret_reset();
            return;
        }
        if clicks == 1 && ctrl && !alt && !shift {
            // Ctrl+click on a caret that is there takes it away (when it is not the only one).
            if !r.remove_caret(offset) {
                r.add_caret(offset);
            }
            self.caret_reset();
            return;
        }
        r.view.extra.clear();
        let (unit, origin) = match clicks {
            2 => (SelectUnit::Word, selection::word_at(&r.buffer, offset)),
            3 => (SelectUnit::Line, selection::line_at(&r.buffer, offset)),
            _ if shift => {
                let a = r.view.sel.anchor;
                (SelectUnit::Grapheme, a..a)
            }
            _ => (SelectUnit::Grapheme, offset..offset),
        };
        r.view.sel = if clicks == 1 && !shift {
            mdedit_core::Selection::at(offset)
        } else if clicks == 1 {
            selection::drag_to(&r.buffer, origin.clone(), Unit::Grapheme, offset)
        } else {
            mdedit_core::Selection {
                anchor: origin.start,
                caret: origin.end,
                goal_col: None,
            }
        };
        self.ui.drag = Some(Drag::Select {
            unit,
            origin: (origin.start, origin.end),
        });
        self.caret_reset();
    }

    pub(super) fn left_press(&mut self) {
        self.ui.keyboard = false;
        self.picture_eats_left_release = false;
        if self.picture_dismiss_press(MouseButton::Left) {
            return;
        }
        if self
            .ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::RunUndo && !d.presented)
        {
            return;
        }
        let (x, y) = self.ui.mouse;
        // A bar still held: its release was lost (winit sends none when the window loses the
        // mouse), so it lets go before this press acts, as the toolkit's press elsewhere does.
        if self.ui.bar_hold.is_some() {
            self.bar_cancel();
        }
        // A press hides the tip, and the control under the pointer shows none until the
        // pointer has left it (`Tooltip::press`).
        let pressed = self.ui.hover;
        self.ui.tip.press(pressed);
        if let Some(dir) = self.edge_at(x, y) {
            if let Some(w) = &self.window {
                let _ = w.drag_resize_window(dir);
            }
            return;
        }
        if self.plan_is_open() {
            self.plan_press();
            return;
        }
        if self.ai_panel_open() {
            self.ai_press();
            return;
        }
        if self.parts_review_open() {
            self.parts_press(MouseButton::Left);
            return;
        }
        if self.notes_plan_open() {
            self.notes_plan_press();
            return;
        }
        if self.task_is_open() {
            self.task_press();
            return;
        }
        if self.palette_open() {
            let clicks = self.click_count(x, y);
            self.palette_press(clicks);
            return;
        }
        if self.ui.settings.is_some() {
            self.settings_press();
            return;
        }
        if let Some(p) = &self.ui.popup {
            if p.contains(x, y) {
                return;
            }
            self.ui.popup = None;
            self.ui.library.menu_row = None;
            self.redraw();
            return;
        }
        // Not under a dialog: its buttons come first (About's OK lay on the page and did nothing).
        // The page's scrollbar lies on the page too, and is not a press on it.
        if self.ui.dialog.is_none() && self.ui.pane_focus.focused().is_some() {
            self.ui.pane_focus.blur();
            self.redraw();
        }
        if self.on_page(x, y) && self.hit_at(x, y) == Some(Hit::ScrollBar(Scroller::Page)) {
            self.scrollbar_press(Scroller::Page, x, y);
            self.redraw();
            return;
        }
        if self.visual_on() && !self.areas.text.contains(x, y) && self.on_page(x, y) {
            self.visual_press(x, y);
            return;
        }
        if !self.visual_on() && self.on_page(x, y) {
            let previous = self.ui.last_press;
            let clicks = self.click_count(x, y);
            if !self.preview_press(x, y, clicks) {
                self.ui.last_press = previous;
            }
            return;
        }
        let hit = self.hit_at(x, y);
        // A click anywhere but in the name box over the library pane uses the name typed.
        if self.ui.library.edit.is_some() && hit != Some(Hit::LibraryField) {
            self.library_edit_commit();
            // The rows may have moved under the pointer: this click only used the name.
            if matches!(hit, Some(Hit::LibraryRow(_))) {
                self.redraw();
                return;
            }
        }
        let Some(hit) = hit else { return };
        // A press in the text, or on anything that takes the keyboard, takes it from the page.
        if matches!(
            hit,
            Hit::Text | Hit::Other | Hit::Tab(_) | Hit::Find | Hit::Replace
        ) {
            self.preview_blur();
        }
        // Clicking elsewhere takes focus from the bar's boxes, except for their own buttons.
        if !matches!(
            hit,
            Hit::Find
                | Hit::FindClear
                | Hit::Bar(BarItem::FindNext | BarItem::FindPrev)
                | Hit::Replace
                | Hit::ResultsReplace
                | Hit::ResultsFolder
                | Hit::ResultsKinds
                | Hit::LibraryField
                | Hit::ReplaceOne
                | Hit::ReplaceAll
                | Hit::InSelection
                | Hit::FindOpt(_)
        ) {
            self.ui.find_focused = false;
        }
        // A press in the results panel (or on its edge) gives it the keyboard, except in its
        // replacement box, which is a box of the bar; a press anywhere else takes it away.
        let in_panel = (hit.region() == Some(crate::ui::Region::Results)
            && !matches!(
                hit,
                Hit::ResultsReplace | Hit::ResultsFolder | Hit::ResultsKinds
            ))
            || hit == Hit::ResultsEdge;
        self.ui.results.set_focus(in_panel);
        // The notes pane keeps the keyboard through a press on its rows and its name box (a
        // click on a row settles it); a press anywhere else takes it away. A press that opens
        // the AI menu or the main menu remembers the row it was on, so "AI task…" chosen there
        // still works on it (pictures plan 4.2), while every other command of those menus, and
        // the typing after it, goes to the text (Fable's review of C1).
        self.ui.library.menu_row = if matches!(hit, Hit::Bar(BarItem::AiEdit | BarItem::More)) {
            self.library_keyboard_row()
                .and_then(|i| self.ui.library.id_at(i))
        } else {
            None
        };
        if !matches!(hit, Hit::LibraryRow(_) | Hit::LibraryField) {
            self.ui.library.focused = false;
        }
        let clicks = self.click_count(x, y);
        // A press anywhere else ends the bar's run of clicks.
        if !matches!(
            hit,
            Hit::Find
                | Hit::Replace
                | Hit::ResultsReplace
                | Hit::ResultsFolder
                | Hit::ResultsKinds
                | Hit::LibraryField
        ) {
            self.field_pointer.cancel();
        }
        self.redraw();
        match hit {
            Hit::Backdrop => self.close_dialog(),
            Hit::TitleDrag => match title_press(clicks, DEFER_TITLE_DRAG) {
                TitlePress::Maximize => self.title_double_click(),
                TitlePress::DragNow => {
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
                TitlePress::DragOnMove => self.ui.drag = Some(Drag::Title { x, y }),
            },
            Hit::Tab(i) => {
                self.docs.activate(i);
                self.ui.drag = Some(Drag::Tab {
                    index: i,
                    x,
                    moving: false,
                });
            }
            Hit::ResultsEdge => {
                let h = self.areas.results.map_or(self.ui.results.height, |r| r.h);
                self.ui.drag = Some(Drag::ResultsEdge { y, h });
            }
            Hit::Splitter => {
                let width = self.areas.files.map_or(self.ui.panes.files_w, |r| r.w);
                self.ui.drag = Some(Drag::Splitter { x, width });
            }
            Hit::ScrollBar(target) => self.scrollbar_press(target, x, y),
            Hit::Minimap => {
                if let Some((doc, _, v)) = self.docs.pane_view(0) {
                    let (id, slot) = (doc.id, v.slot);
                    self.minimap_press(id, slot, y);
                }
            }
            Hit::MinimapOther => {
                // The press acts on the second pane's document, which then has the keyboard.
                if let Some((doc, _, v)) = self.docs.pane_view(1) {
                    let (id, slot) = (doc.id, v.slot);
                    self.minimap_press(id, slot, y);
                    self.docs.seal();
                    if self.docs.focus_other() {
                        self.ui.find_focused = false;
                        self.caret_reset();
                    }
                }
            }
            Hit::Other => {
                // The first click in the other pane gives it the keyboard and puts the caret
                // where it was made: the panes change roles, so lay them out again first.
                self.docs.seal();
                if self.docs.focus_other() {
                    self.ui.find_focused = false;
                    self.caret_reset();
                    self.relayout_areas();
                    self.text_press(x, y, clicks);
                }
            }
            Hit::Divider => {
                if clicks == 2 {
                    self.docs.split_ratio = 0.5;
                } else {
                    self.ui.drag = Some(Drag::Divider);
                }
            }
            Hit::Fold(line) | Hit::FoldBox(line) => {
                self.docs.seal();
                if let Some(r) = self.docs.active_ready_mut() {
                    r.toggle_fold_at(line);
                }
                self.caret_reset();
            }
            Hit::Bookmark(line) => {
                self.docs.seal();
                if let Some(r) = self.docs.active_ready_mut() {
                    r.toggle_bookmark_at(line);
                }
                self.caret_reset();
            }
            Hit::CopyChange { other, hunk } => self.compare_copy_hunk(other, hunk),
            Hit::Text | Hit::Gutter => self.text_press(x, y, clicks),
            Hit::Find
            | Hit::Replace
            | Hit::ResultsReplace
            | Hit::ResultsFolder
            | Hit::ResultsKinds
            | Hit::LibraryField => {
                self.ui.focus_field(if hit == Hit::ResultsReplace {
                    BarField::ResultsReplace
                } else if hit == Hit::LibraryField {
                    BarField::Library
                } else if hit == Hit::ResultsFolder {
                    BarField::ResultsFolder
                } else if hit == Hit::ResultsKinds {
                    BarField::ResultsKinds
                } else if hit == Hit::Replace {
                    BarField::Replace
                } else if self.ui.going_to() {
                    BarField::Goto
                } else {
                    BarField::Find
                });
                let Some(hit) = self.field_hit() else {
                    return;
                };
                // The shared field's pointer counts the clicks (a word, then all of it) and
                // extends with Shift. A press in the box around the text, on its icon or past
                // the end, is taken at the nearest edge of the text, as before.
                let r = hit.area;
                let at = (
                    x.clamp(r.x, (r.right() - 0.5).max(r.x)),
                    y.clamp(r.y, (r.bottom() - 0.5).max(r.y)),
                );
                let mods = self.mods;
                let field = self.ui.field_mut();
                if self
                    .field_pointer
                    .press(field, &mut self.gfx, hit, at, mods, Instant::now())
                {
                    self.ui.drag = Some(Drag::FindSelect);
                }
                self.caret_reset();
            }
            Hit::DlgCard => {}
            // A pressed note may be dragged onto a heading, and in the manual sort a note or a
            // group between two rows; the press alone is still a click, taken when the button
            // comes up (see `left_release`).
            Hit::LibraryRow(i) if self.library_drag_row(i) => self.library_drag_press(i, x, y),
            h if h.is_button() => self.ui.pressed = Some(h),
            _ => {}
        }
    }

    /// The number of the click a press at `(x, y)` is: 1, then 2 and 3 for presses in quick
    /// succession on the same spot.
    fn click_count(&mut self, x: f32, y: f32) -> u32 {
        let now = Instant::now();
        let clicks = match self.ui.last_press {
            Some((t, (px, py), n))
                if now - t < platform::double_click_time()
                    && (px - x).abs() <= CLICK_SLOP
                    && (py - y).abs() <= CLICK_SLOP =>
            {
                n % 3 + 1
            }
            _ => 1,
        };
        self.ui.last_press = Some((now, (x, y), clicks));
        clicks
    }

    pub(super) fn left_release(&mut self) {
        if std::mem::take(&mut self.picture_eats_left_release) || self.picture_open() {
            return;
        }
        // A note pressed in the notes pane before a screen came over it (the palette, Settings,
        // a plan, the task window) is let go of: the release is that screen's (review of #53,
        // F9).
        if self.library_press_lost() {
            self.library_drag_cancel();
        }
        if self.ui.settings.is_some() {
            self.settings_release();
            return;
        }
        let (x, y) = self.ui.mouse;
        self.ui.autoscroll_due = None;
        self.bar_release(x, y);
        if self.plan_is_open() {
            self.plan_release();
            return;
        }
        if self.ai_panel_open() {
            self.ai_release();
            return;
        }
        if self.parts_review_open() {
            self.parts_release();
            return;
        }
        if self.notes_plan_open() {
            self.notes_plan_release();
            return;
        }
        if self.task_is_open() {
            self.task_release();
            return;
        }
        if self.palette_open() {
            self.palette_release();
            return;
        }
        if let Some(drag) = self.ui.drag.take() {
            // A note held: dropped where it is let go, or, without a move, the click a note row
            // always was. Either acts on the note pressed, not on its row's index.
            if let Drag::LibraryNote { moving, .. } = drag {
                self.library_note_release(moving);
            }
            if drag == Drag::Preview {
                self.preview_release();
            }
            if drag == Drag::FindSelect {
                self.field_pointer.release();
            }
            if matches!(drag, Drag::Splitter { .. }) {
                self.session.files_w = Some(self.ui.panes.files_w.round() as u32);
            }
            if matches!(drag, Drag::ResultsEdge { .. }) {
                self.session.results_h = Some(self.ui.results.height.round() as u32);
            }
            self.redraw();
            return;
        }
        if let Some(p) = self.ui.popup.as_mut()
            && p.contains(x, y)
        {
            // A saved AI prompt's Modify button (at the row's right) puts it in the instruction
            // panel to be changed; the rest of the row runs it.
            let on_edit = p.menu_at(x, y).is_some_and(|menu| {
                menu.hover.is_some_and(|i| {
                    crate::ai_ui::menu_modify_rect(menu.row_rect(i)).contains(x, y)
                })
            });
            if let Some(mdshared_ui::submenu::Outcome::Chosen(act)) =
                self.with_popup_transition(|p| p.click(x, y))
            {
                self.choose(
                    match act {
                        Act::AiPrompt(k) if on_edit => Act::AiEditPrompt(k),
                        a => a,
                    },
                    false,
                );
            }
            self.redraw();
            return;
        }
        if let Some(pressed) = self.ui.pressed.take() {
            if self.hit_at(x, y) == Some(pressed) {
                self.activate(pressed);
            }
            self.redraw();
        }
    }

    /// The window lost the focus: whatever the left button held is let go, and nothing acts.
    /// winit sends no release when the window loses the mouse capture (on Windows, Alt+Tab or a
    /// dialog during a drag), so without this the next plain move after coming back still
    /// dragged. The files pane and the results panel keep the size they were dragged to, as a
    /// release keeps it; a note held over the notes pane goes back, as Escape puts it; a pressed
    /// button is not clicked.
    pub(super) fn end_held(&mut self) {
        self.hide_tip();
        self.ui.autoscroll_due = None;
        self.ui.pressed = None;
        self.control_click = false;
        self.ai.pressed = None;
        self.bar_cancel();
        self.field_pointer.cancel();
        self.preview_cancel_picture();
        self.ui.last_press = None;
        // The toolkit's own screens: a press on them chooses nothing, and a drag in their text
        // fields ends with the selection kept.
        if let Some(p) = self.palette.open.as_mut()
            && p.palette.cancel()
        {
            self.palette.tick += 1;
        }
        if let Some(s) = self.plan.as_mut() {
            s.cancel();
        }
        if let Some(f) = self.ui.settings.as_mut() {
            let out = f.cancel();
            self.settings_outcome(out);
        }
        match self.ui.drag.take() {
            Some(Drag::Preview) => self.preview_release(),
            Some(Drag::LibraryNote { .. }) => {
                self.ui.library.let_go();
                self.set_cursor(CursorIcon::Default);
            }
            Some(Drag::Splitter { .. }) => {
                self.session.files_w = Some(self.ui.panes.files_w.round() as u32);
            }
            Some(Drag::ResultsEdge { .. }) => {
                self.session.results_h = Some(self.ui.results.height.round() as u32);
            }
            _ => {}
        }
        // The scrollbar thumbs, and the sent card's text selection, of the cards over the window.
        if let Some(rv) = self.ai.review() {
            rv.list.bar.cancel();
        }
        if let Some(s) = self.task.as_mut() {
            s.list.bar.cancel();
            s.pressed = None;
            s.cancel_fields();
            // The prompt history closes, as a menu does when the window loses the focus.
            s.close_history();
            if s.parts.picker.cancel() {
                s.tick += 1;
            }
            if let Some(c) = s.sent.as_mut() {
                c.bar.cancel();
                c.selecting = false;
                c.pressed = None;
            }
        }
        if let Some(c) = self.notes_plan.as_mut() {
            c.tree_bar.cancel();
            c.page_bar.cancel();
            c.pressed = None;
            c.menu = None;
            c.tick += 1;
        }
        if let Some(c) = self.parts_review.as_mut().filter(|c| c.shown) {
            c.let_go();
        }
        if let Some(c) = self.importer.as_mut() {
            c.drag = None;
            c.pressed = None;
            c.tick += 1;
        }
        if let Some(c) = self.note.as_mut() {
            c.drag = None;
            c.pressed = None;
            c.tick += 1;
        }
        if let Some(c) = self.mover.as_mut() {
            c.drag = None;
            c.pressed = None;
            c.tick += 1;
        }
    }

    pub(super) fn right_press(&mut self) {
        self.ui.keyboard = false;
        if self.picture_dismiss_press(MouseButton::Right) {
            return;
        }
        let (x, y) = self.ui.mouse;
        self.ui.hide_tip();
        if self.plan_is_open() {
            self.plan_right_press();
            return;
        }
        if self.palette_open() {
            self.palette_right_press();
            return;
        }
        if self.ui.dialog.is_some() || self.ai_panel_open() || self.ui.settings.is_some() {
            return;
        }
        if self.parts_review_open() {
            self.parts_press(MouseButton::Right);
            return;
        }
        if self.notes_plan_open() {
            self.notes_plan_right_press();
            return;
        }
        if self.task_is_open() {
            self.task_right_press();
            return;
        }
        self.ui.popup = None;
        self.ui.library.menu_row = None;
        // In visual editing the open block's box is the text: it gets the text's menu (AI and
        // the rest), not the page's.
        let in_box = self.visual_block().is_some() && self.areas.text.contains(x, y);
        if !in_box && self.preview_menu(x, y) {
            return;
        }
        // Opened by the pointer, so the access-key underlines stay hidden until a key is used.
        let cues = self.ui.keyboard;
        match self.hit_at(x, y) {
            Some(Hit::Tab(i) | Hit::TabClose(i)) => {
                // "Show in the notes library" is greyed unless the library lists the file.
                self.library_load();
                // "Preview in mdview" is checked while previewing: is the viewer still there?
                self.docs.links.check(Instant::now());
                self.show_popup(Popup::with_cues(
                    PopupKind::Tab(i),
                    overlays::tab_menu(&self.docs, i, x, y + 2.0),
                    cues,
                ));
            }
            Some(Hit::Minimap | Hit::MinimapOther) => {
                self.ui.find_focused = false;
                self.show_popup(Popup::with_cues(
                    PopupKind::Text,
                    overlays::minimap_menu(x + 2.0, y + 2.0),
                    cues,
                ));
            }
            // A row of the notes library: the pane's row moves to it, and its menu opens.
            // The name being typed is used first, and that can make the rows again (a sort by
            // name puts a renamed note elsewhere): the menu opens on the row clicked, found by
            // what it is, or not at all when it is gone (review of #53, F22).
            Some(Hit::LibraryRow(i)) => {
                let clicked = self.ui.library.id_at(i);
                self.library_edit_commit();
                if let Some(at) = clicked.and_then(|id| self.ui.library.find(&id)) {
                    self.library_row_menu(at, x, y, cues);
                }
            }
            // The pane's empty space, below the rows.
            None if self.library_pane_at(x, y) => {
                self.library_edit_commit();
                self.library_empty_menu(x + 2.0, y + 2.0, false, cues);
            }
            Some(Hit::Text | Hit::Gutter) => {
                // A right-click outside the selection moves the caret there first.
                if let Some(offset) = self.text_offset(x, y)
                    && let Some(r) = self.docs.active_ready_mut()
                {
                    let sel = r.view.sel.range();
                    if sel.is_empty() || offset < sel.start || offset > sel.end {
                        r.view.sel = mdedit_core::Selection::at(offset);
                    }
                }
                self.ui.find_focused = false;
                let popup = self.make_popup(
                    PopupKind::Text,
                    overlays::text_menu(&self.docs, x + 2.0, y + 2.0),
                );
                self.show_popup(popup);
            }
            Some(h @ (Hit::Find | Hit::FindClear | Hit::Replace)) => {
                // The box takes the focus and keeps its selection, so Cut and Copy act on it.
                self.field_pointer.cancel();
                self.ui.focus_field(if h == Hit::Replace {
                    BarField::Replace
                } else if self.ui.going_to() {
                    BarField::Goto
                } else {
                    BarField::Find
                });
                self.caret_reset();
                let field = self.ui.field();
                self.ui.popup = Some(Popup::with_cues(
                    PopupKind::Find,
                    overlays::find_menu(
                        !field.is_empty(),
                        field.has_selection(),
                        self.ui.options(),
                        x + 2.0,
                        y + 2.0,
                    ),
                    cues,
                ));
            }
            _ => {}
        }
        self.redraw();
    }

    pub(super) fn middle_press(&mut self) {
        self.ui.keyboard = false;
        if self.picture_dismiss_press(MouseButton::Middle) {
            return;
        }
        if self.ui.dialog.is_some() || self.plan_is_open() || self.ai_panel_open() {
            return;
        }
        if self.parts_review_open() {
            self.parts_press(MouseButton::Middle);
            return;
        }
        if self.task_is_open() {
            self.hide_tip();
            self.task_field_other_press();
            return;
        }
        let (x, y) = self.ui.mouse;
        if self.ui.popup.is_some() || self.palette_open() || self.ui.settings.is_some() {
            return;
        }
        if let Some(Hit::Tab(i) | Hit::TabClose(i)) = self.hit_at(x, y) {
            self.hide_tip();
            self.close_tab(i);
            self.redraw();
        }
    }

    pub(super) fn wheel(&mut self, delta: MouseScrollDelta) {
        // A scroll takes the tip away, wherever it happens (as a key does).
        self.hide_tip();
        // Nothing scrolls under an open picture.
        if self.picture_open() {
            return;
        }
        self.preview_cancel_picture();
        let (x, y) = self.ui.mouse;
        // Notches (positive = scroll up / left).
        let (nx, ny, pixels) = match delta {
            MouseScrollDelta::LineDelta(dx, dy) => (dx as f64, dy as f64, None),
            MouseScrollDelta::PixelDelta(p) => (0.0, 0.0, Some((p.x, p.y))),
        };
        if self.palette_open()
            || self.ui.settings.is_some()
            || self.ai_panel_open()
            || self.plan_is_open()
            || self.task_is_open()
            || self.parts_review_open()
        {
            let dy = match pixels {
                Some((_, py)) => -(py as f32) / self.scale,
                None => -(ny as f32) * PANE_WHEEL,
            };
            if self.plan_is_open() {
                self.plan_wheel(dy);
            } else if self.ai_panel_open() {
                self.ai_wheel(dy);
            } else if self.parts_review_open() {
                self.parts_wheel(dy);
            } else if self.notes_plan_open() {
                self.notes_plan_wheel(dy);
            } else if self.task_is_open() {
                self.task_wheel(dy);
            } else if self.palette_open() {
                // Over the palette it scrolls the list; anywhere else it does nothing (and never
                // reaches the page below).
                if self
                    .palette
                    .open
                    .as_ref()
                    .is_some_and(|p| p.palette.contains(x, y))
                {
                    self.palette_wheel(dy);
                }
            } else {
                self.settings_wheel(dy);
            }
            return;
        }
        if let Some(p) = self.ui.popup.as_mut() {
            // While a menu is open the wheel belongs to the menus: over one that is taller than
            // its room it scrolls that menu; over one that is not, or outside all of them, it
            // does nothing (a click outside closes the menus, the wheel does not).
            let dy = match pixels {
                Some((_, py)) => -(py as f32) / self.scale,
                None => -(ny as f32) * PANE_WHEEL,
            };
            if p.wheel(x, y, dy) {
                self.redraw();
            }
            return;
        }
        if self.ui.dialog.is_none()
            && self.preview_wheel(x, y, ny as f32, pixels.map(|(_, py)| py as f32))
        {
            return;
        }
        if self.ui.dialog.is_some() {
            if let Some(d) = self.ui.dialog.as_ref() {
                let dy = match pixels {
                    Some((_, py)) => py as f32 / self.scale,
                    None => ny as f32 * PANE_WHEEL,
                };
                let next = d.scroll - dy;
                self.set_scroll(Scroller::Dialog, next);
            }
            self.redraw();
            return;
        }
        if self.areas.files.is_some_and(|r| r.contains(x, y)) {
            let dy = match pixels {
                Some((_, py)) => py as f32 / self.scale,
                None => ny as f32 * PANE_WHEEL,
            };
            if self.ui.outline.on {
                self.ui.outline.scroll_by(-dy);
            } else if self.ui.library.on {
                self.ui.library.scroll_by(-dy);
            } else {
                self.ui.panes.scroll_by(-dy);
            }
            self.redraw();
            return;
        }
        if self.areas.results.is_some_and(|r| r.contains(x, y)) {
            let dy = match pixels {
                Some((_, py)) => py as f32 / self.scale,
                None => ny as f32 * PANE_WHEEL,
            };
            self.ui.results.scroll_by(-dy);
            self.redraw();
            return;
        }
        // The wheel over the minimap scrolls the text as it does over the text.
        let over_map = self.areas.minimap.is_some_and(|m| m.contains(x, y));
        // Over the second pane the wheel scrolls its text, with Shift sideways, as in the first.
        let over_other = self.areas.other.is_some_and(|r| r.contains(x, y))
            || self.areas.minimap_other.is_some_and(|r| r.contains(x, y));
        if !self.areas.text.contains(x, y) && !over_map && !over_other {
            return;
        }
        // Ctrl and the wheel change the text size, a step per notch.
        if self.mods.ctrl {
            let steps = match pixels {
                Some((_, py)) => (py / 40.0).round() as i32,
                None => ny.round() as i32,
            };
            if steps != 0 {
                self.set_zoom(metrics::zoom_stepped(self.docs.zoom, steps));
            }
            return;
        }
        let line_h = self.view.metrics(self.scale).line_h as f64;
        let scale = self.scale as f64;
        let shift = self.mods.shift;
        let pane = usize::from(over_other);
        let Some(adv) = self.docs.pane_view(pane).map(|(_, _, v)| v.advance as f64) else {
            return;
        };
        // (lines down, logical px right)
        let (down, right) = match pixels {
            Some((px, py)) => {
                self.wheel_rest.0 += -py / line_h;
                self.wheel_rest.1 += -px / scale;
                let d = std::mem::take(&mut self.wheel_rest);
                if shift {
                    (0.0, d.0 * line_h / scale + d.1)
                } else {
                    d
                }
            }
            None if shift && nx == 0.0 => (0.0, -ny * metrics::WHEEL_COLS * adv),
            None => (-ny * metrics::WHEEL_LINES, -nx * metrics::WHEEL_COLS * adv),
        };
        self.with_pane_ready(pane, |r| {
            view::scroll_rows(r, down);
            r.view.left = (r.view.left + right).max(0.0);
        });
        // The layout pass of the next frame clamps both.
        if !over_other && let Some(Drag::Select { .. } | Drag::Column { .. }) = self.ui.drag {
            let drag = self.ui.drag.unwrap();
            self.drag_to(drag, x, y);
        }
        self.redraw();
    }

    pub(super) fn toggle_maximized(&mut self) {
        if let Some(w) = &self.window {
            w.set_maximized(!w.is_maximized());
        }
    }

    /// A double click on the title row: maximize, or on a Mac what its setting says (zoom,
    /// minimise or nothing).
    pub(super) fn title_double_click(&mut self) {
        match &self.window {
            Some(w) if mdshared_ui::chrome::NATIVE_FRAME => {
                mdshared_ui::window::title_double_click(w)
            }
            _ => self.toggle_maximized(),
        }
    }

    /// Tells the input method where the caret is, so its candidate window opens beside it.
    pub(super) fn ime_area(&mut self) {
        if self.parts_takes_ime() {
            if let Some(area) = self.parts_rename_area()
                && let Some(w) = &self.window
            {
                w.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(area.x, area.y),
                    winit::dpi::LogicalSize::new(area.w, area.h),
                );
            }
            return;
        }
        if self.ui.find_focused
            && let Some(area) = self.field_area()
            && let Some(w) = &self.window
        {
            w.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(area.x, area.y),
                winit::dpi::LogicalSize::new(area.w, area.h),
            );
            return;
        }
        let Some(caret) = self.docs.active_ready().map(|r| r.view.sel.caret) else {
            return;
        };
        let region = self.areas.text;
        let (view, scale) = (&mut self.view, self.scale);
        let Some((x, y, lh)) = self
            .docs
            .with_pane(0, |doc| view.point_of(doc, region, scale, caret))
            .flatten()
        else {
            return;
        };
        if let Some(w) = &self.window {
            w.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(x, y),
                winit::dpi::LogicalSize::new(1.0, lh),
            );
        }
    }

    // ---- keyboard ----------------------------------------------------------------------------

    /// Where the focused box's text is drawn, as `chrome::draw_field` draws it: for its pointer.
    pub(super) fn field_hit(&self) -> Option<FieldHit> {
        Some(FieldHit {
            area: self.field_area()?,
            face: Face::Ui,
            size: 13.0,
            scale: self.scale,
        })
    }

    /// The selection of the bar's box is held past one of its ends: its text scrolls on while
    /// the pointer rests there. With the box gone the drag ends, so the timer stops.
    pub(super) fn field_tick(&mut self, now: Instant) {
        let Some(hit) = self.field_hit() else {
            self.field_pointer.release();
            return;
        };
        let field = self.ui.field_mut();
        if self.field_pointer.tick(field, &mut self.gfx, hit, now) {
            self.caret_reset();
            self.wants_frame = true;
        }
    }

    /// Where the focused box's text is drawn.
    pub(super) fn field_area(&self) -> Option<Rect> {
        let which = self.ui.field;
        let frame = self.hit_rect(which.hit())?;
        Some(chrome::field_parts(which, frame, !self.ui.field().is_empty()).0)
    }

    pub(super) fn caret_reset(&mut self) {
        self.ui.caret_on = true;
        self.ui.caret_due = platform::caret_blink_time().map(|d| Instant::now() + d);
    }

    pub(super) fn find_changed(&mut self) {
        let q = self.ui.find.text().to_string();
        self.docs.find_set(&q, self.ui.options());
    }

    pub(super) fn key(&mut self, event: &KeyEvent) {
        if self.disk_busy() {
            return;
        }
        if event.state != ElementState::Pressed {
            return;
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let bare = {
            use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
            event.key_without_modifiers()
        };
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let bare = event.logical_key.clone();
        let Some(key) = event_key(&bare, &event.logical_key, event.text.as_deref(), self.mods)
        else {
            return;
        };
        self.key_event(key, event.text.as_deref(), event.repeat);
    }

    /// A key's press, or with `repeat` the system's auto-repeat of a key held down.
    pub(super) fn key_event(&mut self, key: keys::Key, typed: Option<&str>, repeat: bool) {
        self.key_repeat = repeat;
        let before = self.docs.active_ready().map(|ready| ready.view.sel);
        self.key_pressed(key, typed);
        if self.docs.active_ready().map(|ready| ready.view.sel) != before {
            self.docs.navigation_revision = self.docs.navigation_revision.wrapping_add(1);
        }
        self.key_repeat = false;
    }

    /// Text an input method committed, typed as a key without modifiers would type it. winit
    /// sends a commit only for text the input method composed (a dead key, a held key's accent
    /// menu, CJK), and then no key event for it, so nothing is typed twice.
    /// What an input method is composing, drawn where it will go by whatever has the keyboard:
    /// the settings' text box, the palette's query, the bar's box, or the text.
    pub(super) fn ime_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        use mdshared_ui::textfield::Preedit;
        let pre = Preedit::new(text, cursor);
        self.view.preedit = None;
        let shown = if let Some(f) = self.ui.settings.as_mut() {
            self.ui.overlay_tick += 1;
            f.set_preedit(pre)
        } else if self.plan_is_open() {
            self.plan_preedit(pre)
        } else if self.ai_panel_open() {
            self.ai_preedit(pre)
        } else if self.parts_review_open() {
            self.parts_preedit(pre)
        } else if self.notes_plan_open() {
            self.notes_plan_preedit(pre)
        } else if self.task_is_open() {
            self.task_preedit(pre)
        } else if let Some(open) = self.palette.open.as_mut() {
            self.palette.tick += 1;
            open.palette.set_preedit(pre)
        } else if self.ui.find_focused {
            self.ui.field_mut().set_preedit(pre)
        } else if self.text_focused() {
            self.view.preedit = pre;
            true
        } else {
            false
        };
        if shown {
            self.caret_reset();
            self.redraw();
        }
        self.ime_area();
    }

    pub(super) fn ime_commit(&mut self, text: &str) {
        if self.disk_busy() {
            return;
        }
        if self.parts_takes_ime() {
            self.parts_text(text);
            return;
        }
        let Some(c) = text.chars().next() else {
            return;
        };
        let held = std::mem::take(&mut self.mods);
        let key = keys::Key::Name(KeyName::Char(c.to_lowercase().next().unwrap_or(c)));
        self.key_pressed(key, Some(text));
        self.mods = held;
    }

    /// With a plan or AI panel above the filing review, commits use the normal key route.
    fn parts_takes_ime(&self) -> bool {
        self.ui.settings.is_none()
            && !self.plan_is_open()
            && !self.ai_panel_open()
            && self.parts_review_open()
    }

    pub(super) fn key_pressed(&mut self, key: keys::Key, typed: Option<&str>) {
        let mods = self.mods;
        self.ui.hide_tip();
        self.ui.keyboard = true;
        self.redraw();
        // A menu left for a document that is gone gets no key.
        self.popup_keeps_its_doc();
        let name = match &key {
            keys::Key::Name(n) => Some(n.clone()),
            keys::Key::Insert | keys::Key::Menu => None,
        };
        if name == Some(KeyName::Escape) && self.dismiss_undo_check() {
            if self.ui.dialog.is_some() {
                self.close_dialog();
            }
            return;
        }
        // An open picture takes every key: Escape closes it, and no other reaches the window.
        if self.picture_open() {
            if name == Some(KeyName::Escape) {
                self.picture_close();
            }
            return;
        }
        // A note held in the pane: Escape puts it back where it was, and no other key reaches
        // anything until the button is up.
        if self.library_drag_key(name.as_ref()) {
            return;
        }
        if self.ui.settings.is_some() {
            if let Some(n) = &name {
                self.settings_key(n, mods, typed);
            }
            return;
        }

        if name == Some(KeyName::Escape) && self.move_job.is_some() && !self.plan_is_open() {
            self.move_close();
            return;
        }

        // The plan screen, an AI panel, then the task window, take the keyboard before the
        // rest. A review over the task window is a panel, and gets the keys first.
        if self.plan_is_open() {
            self.plan_key(key, typed);
            return;
        }
        if self.ai_panel_open() {
            self.ai_key(name, typed);
            return;
        }
        if self.parts_review_open() {
            self.parts_key(key, typed);
            return;
        }
        if self.notes_plan_open() {
            self.notes_plan_key(key, typed);
            return;
        }
        if self.task_is_open() {
            self.task_key(name, typed);
            return;
        }
        if self.palette_open() {
            self.palette_key(name, typed);
            return;
        }
        // The completion list lets typing through to the text; any other key closes it.
        if self.completion_showing() && self.completion_key(name.clone(), mods, typed) {
            return;
        }
        // A menu takes the keyboard; an open submenu has it first.
        if self.ui.popup.is_some() {
            use mdshared_ui::submenu::Outcome;
            let key = match name {
                Some(
                    KeyName::Up
                    | KeyName::Down
                    | KeyName::Tab
                    | KeyName::Enter
                    | KeyName::Space
                    | KeyName::Right
                    | KeyName::Left
                    | KeyName::Escape,
                ) => name,
                _ => access_char(&name, typed, mods).map(KeyName::Char),
            };
            match key
                .as_ref()
                .and_then(|k| self.with_popup_transition(|p| p.key(k)))
            {
                Some(Outcome::Chosen(act)) => self.choose(act, true),
                Some(Outcome::Close) => {
                    self.ui.popup = None;
                    self.ui.library.menu_row = None;
                }
                _ => {}
            }
            // The keyboard is in use: the underlines show from now on (the Windows convention).
            if let Some(p) = self.ui.popup.as_mut() {
                p.show_cues();
            }
            return;
        }
        // A dialog too.
        if let Some(d) = self.ui.dialog.as_ref() {
            let (scroll, kind) = (d.scroll, d.kind);
            if crate::replace_ui::is_confirm(kind) {
                self.replace_dialog_key(name);
                return;
            }
            if kind.is_confirm() {
                match name {
                    Some(KeyName::Enter) => self.answer(0),
                    Some(KeyName::Escape) => self.close_dialog(),
                    Some(KeyName::Char('n')) if kind == DialogKind::Unsaved => self.answer(1),
                    _ => {}
                }
                return;
            }
            match name {
                Some(KeyName::Escape) => self.close_dialog(),
                Some(KeyName::Enter) if kind == DialogKind::Runs => {
                    if let Some(run) = self.ui.runs.list.get(self.ui.runs.sel) {
                        let path = run.path.clone();
                        self.run_show(&path);
                    }
                }
                Some(KeyName::Enter) if kind == DialogKind::RunUndo => {
                    if !self.key_repeat {
                        self.confirm_run_undo();
                    }
                }
                Some(KeyName::Up | KeyName::Down | KeyName::PageUp | KeyName::PageDown)
                    if kind == DialogKind::RunUndo =>
                {
                    let delta = match name {
                        Some(KeyName::Up) => -32.0,
                        Some(KeyName::Down) => 32.0,
                        Some(KeyName::PageUp) => -d.view,
                        _ => d.view,
                    };
                    self.set_scroll(Scroller::Dialog, scroll + delta);
                }
                Some(KeyName::Up | KeyName::Down) if kind == DialogKind::Runs => {
                    let down = name == Some(KeyName::Down);
                    let last = self.ui.runs.list.len().saturating_sub(1);
                    let selected = if down {
                        (self.ui.runs.sel + 1).min(last)
                    } else {
                        self.ui.runs.sel.saturating_sub(1)
                    };
                    self.select_run(selected);
                }
                Some(KeyName::Enter) => self.close_dialog(),
                Some(KeyName::Up) => self.set_scroll(Scroller::Dialog, scroll - 40.0),
                Some(KeyName::Down) => self.set_scroll(Scroller::Dialog, scroll + 40.0),
                Some(KeyName::PageUp) => self.set_scroll(Scroller::Dialog, scroll - 300.0),
                Some(KeyName::PageDown) => self.set_scroll(Scroller::Dialog, scroll + 300.0),
                _ => {}
            }
            return;
        }
        // The Menu key or Shift+F10 while the left button holds a press (a button, a tab, a
        // selection being dragged) opens nothing: the release would still act on what was
        // pressed, under the menu opened meanwhile (the review of #49, F1).
        if keys::opens_menu(&key, mods) && (self.ui.pressed.is_some() || self.ui.drag.is_some()) {
            return;
        }
        // A key that opens a menu is left out of a macro: the menu would stop its playback,
        // and the Escape that closed it went to the menu, unrecorded (F5).
        if self.macros.recording.is_some() && !keys::opens_menu(&key, mods) {
            let command = keys::command_for(&key, mods);
            self.macros.note(&key, mods, typed, command);
        }
        if self.ui.find_focused
            && let Some(n) = &name
            && self.find_key(n, mods, typed)
        {
            return;
        }
        if self.ui.results.focused
            && !self.ui.find_focused
            && let Some(n) = &name
            && self.results_key(n, mods)
        {
            return;
        }
        // The left pane, while it has the keyboard; its keys never reach the text.
        if let Some(n) = &name
            && self.pane_key(n, mods)
        {
            return;
        }
        if self.ui.library.focused
            && !self.ui.find_focused
            && !self.ui.results.focused
            && self.library_key(&key, mods, typed)
        {
            return;
        }
        if name == Some(KeyName::Tab)
            && !mods.ctrl
            && !mods.alt
            && self.text_focused()
            && self.snippet_tab(mods.shift)
        {
            return;
        }
        if keys::opens_menu(&key, mods) && self.key_menu() {
            return;
        }
        if self.preview_key(name.as_ref(), keys::command_for(&key, mods)) {
            return;
        }
        if let Some(id) = keys::command_for(&key, mods) {
            let face = match id {
                C::ToggleFiles => Some(crate::ui::PaneFace::Files),
                C::ToggleOutline => Some(crate::ui::PaneFace::Functions),
                _ => None,
            };
            if let Some(face) = face {
                if !self.ui.pane_focus.is_focused(face) {
                    if !self.ui.panes.files || self.ui.pane_face() != face {
                        self.show_pane_face(face);
                    }
                    self.focus_pane(face);
                } else {
                    self.command(id);
                }
                return;
            }
            // Its shortcut, with the notes pane showing and the keyboard elsewhere, takes the
            // keyboard there; pressed again it closes the pane as the command does.
            if id == C::ToggleLibraryPane && self.library_focus() {
                return;
            }
            self.command(id);
            return;
        }
        let Some(name) = name else { return };
        if self.text_key(&name, mods) {
            return;
        }
        // Typed text. Ctrl alone is a shortcut and Alt alone a menu key; both together are
        // AltGr on layouts where winit reports it that way. On a Mac Option types (accents,
        // symbols) and Command or Control makes a shortcut.
        let types = if mdshared_ui::keys::MAC {
            mdshared_ui::keys::types_text(mods)
        } else {
            mods.ctrl == mods.alt
        };
        if self.text_focused()
            && types
            && let Some(text) = typed.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
        {
            self.edit(EditOp::Insert(text));
            self.completion_typed(text);
        }
    }

    /// The Menu key or Shift+F10, where no pane, box or page took it: the text's menu at the
    /// caret while the text has the keyboard, or else (visual editing with no block open, a
    /// tab not read yet) the active tab's menu under its tab. The window has no keyboard place
    /// on the tab strip, so the tab's menu is the one left when the text has none. True when a
    /// menu opened.
    fn key_menu(&mut self) -> bool {
        if self.ui.find_focused
            || self.ui.results.focused
            || self.ui.library.focused
            || self.ui.pane_focus.focused().is_some()
            || self.preview_focused()
        {
            return false;
        }
        if self.text_focused() && self.docs.active_ready().is_some() {
            let area = self.areas.text;
            let caret = self.docs.active_ready().map(|r| r.view.sel.caret);
            let (view, scale) = (&mut self.view, self.scale);
            let at = caret.and_then(|caret| {
                self.docs
                    .with_pane(0, |doc| view.point_of(doc, area, scale, caret))
                    .flatten()
            });
            // What of the text shows: in visual editing the open block's box can lie partly or
            // wholly above or below the page it is on (F4).
            let page = self
                .areas
                .preview
                .filter(|_| self.visual_on())
                .unwrap_or(area);
            let seen = clipped(area, page).unwrap_or(page);
            // Under the caret's line; a caret out of sight puts it at the corner of what shows.
            let (x, y) = at
                .filter(|&(x, y, _)| seen.contains(x, y))
                .map_or((seen.x + 8.0, seen.y + 8.0), |(x, y, lh)| (x, y + lh + 2.0));
            let popup = self.make_popup(PopupKind::Text, overlays::text_menu(&self.docs, x, y));
            self.show_popup(popup);
            self.ui.hide_tip();
            return true;
        }
        let Some(i) = self.docs.active() else {
            return false;
        };
        // Its place from the title row's layout: a tab opened since the last frame has no hit
        // yet, and the layout of a frame lays none (F11).
        if self.areas.title.w <= 0.0 {
            self.compose_layout_only();
        }
        let title = self.areas.title;
        let tab = {
            let mut p = Painter::new(&mut self.screen, &mut self.gfx, self.scale);
            crate::chrome::tab_rect(&mut p, &self.docs, title, i)
        };
        let Some(tab) = tab else {
            return false;
        };
        self.library_load();
        self.docs.links.check(Instant::now());
        self.show_popup(Popup::with_cues(
            PopupKind::Tab(i),
            overlays::tab_menu(&self.docs, i, tab.x, tab.bottom() + 2.0),
            true,
        ));
        self.ui.hide_tip();
        true
    }

    /// Editing and caret keys for the text area. True when the key was used.
    fn text_key(&mut self, name: &KeyName, mods: Mods) -> bool {
        // The Mac's text keys (Command+arrows to the ends, Option+arrows by word). Option+Shift+
        // Left and Right select by word there, so a column takes Command+Option+Shift+arrows.
        let arrow = matches!(
            name,
            KeyName::Up | KeyName::Down | KeyName::Left | KeyName::Right
        );
        let (name, mods) = if mdshared_ui::keys::MAC && arrow && mods.ctrl && mods.alt && mods.shift
        {
            (
                name.clone(),
                Mods {
                    ctrl: false,
                    ..mods
                },
            )
        } else {
            mdshared_ui::keys::text_key(name.clone(), mods)
        };
        let name = &name;
        let op = match (name, mods.ctrl, mods.shift) {
            (KeyName::Enter, false, _) => Some(EditOp::Newline),
            (KeyName::Backspace, false, _) => Some(EditOp::Backspace),
            (KeyName::Backspace, true, _) => Some(EditOp::WordLeft),
            (KeyName::Delete, false, false) => Some(EditOp::Delete),
            (KeyName::Delete, true, _) => Some(EditOp::WordRight),
            (KeyName::Tab, false, false) => Some(EditOp::Indent),
            (KeyName::Tab, false, true) => Some(EditOp::Outdent),
            _ => None,
        };
        if let Some(op) = op {
            if self.text_focused() && !mods.alt {
                self.edit(op);
            }
            return true;
        }
        let Some(r) = self.docs.active_ready_mut() else {
            return false;
        };
        // Escape leaves one caret of several.
        if *name == KeyName::Escape && !r.view.extra.is_empty() {
            r.view.extra.clear();
            self.caret_reset();
            self.redraw();
            return true;
        }
        // Alt+Shift and an arrow make or extend a column selection.
        if mods.alt && mods.shift && !mods.ctrl {
            let (lines, cols) = match name {
                KeyName::Up => (-1, 0),
                KeyName::Down => (1, 0),
                KeyName::Left => (0, -1),
                KeyName::Right => (0, 1),
                _ => return false,
            };
            r.history.seal();
            r.extend_column(lines, cols);
            view::reveal(r, r.view.sel.caret, false);
            self.caret_reset();
            self.redraw();
            return true;
        }
        let page = ((r.view.view_lines.floor() as usize).saturating_sub(1)).max(1);
        let motion = match (name, mods.ctrl) {
            (KeyName::Left, false) => Motion::Left,
            (KeyName::Right, false) => Motion::Right,
            (KeyName::Left, true) => Motion::WordLeft,
            (KeyName::Right, true) => Motion::WordRight,
            (KeyName::Home, false) => Motion::Home,
            (KeyName::End, false) => Motion::End,
            (KeyName::Home, true) => Motion::DocStart,
            (KeyName::End, true) => Motion::DocEnd,
            (KeyName::Up, false) => Motion::Up(1),
            (KeyName::Down, false) => Motion::Down(1),
            (KeyName::PageUp, false) => Motion::Up(page),
            (KeyName::PageDown, false) => Motion::Down(page),
            (KeyName::Up, true) => {
                view::scroll_rows(r, -1.0);
                return true;
            }
            (KeyName::Down, true) => {
                view::scroll_rows(r, 1.0);
                return true;
            }
            _ => return false,
        };
        // A caret move ends the run of typing that one Undo takes back.
        r.history.seal();
        // The page keys leave one caret; any other motion moves every caret.
        if matches!(motion, Motion::Up(n) | Motion::Down(n) if n > 1) {
            r.view.extra.clear();
        }
        match motion {
            _ if !r.view.extra.is_empty() => {
                let (list, primary) = r.all_sels();
                let (list, primary) = mdedit_core::multi::move_all(
                    &r.buffer,
                    &list,
                    primary,
                    motion,
                    mods.shift,
                    crate::live::tab_width(),
                );
                r.set_sels(list, primary);
            }
            // With word wrap Up and Down go by rows.
            Motion::Up(n) | Motion::Down(n) if r.wrapped() => {
                let n = n as isize
                    * if matches!(motion, Motion::Up(_)) {
                        -1
                    } else {
                        1
                    };
                let (caret, goal) =
                    view::wrap::vertical(r, r.view.sel.caret, r.view.sel.goal_col, n);
                r.view.sel = mdedit_core::Selection {
                    anchor: if mods.shift { r.view.sel.anchor } else { caret },
                    caret,
                    goal_col: Some(goal),
                };
            }
            // Up and Down go over folded lines: the motion is made as long as the lines
            // between are many. At the document's ends it is left as it is.
            Motion::Up(n) | Motion::Down(n) if !r.view.folds.is_empty() => {
                let up = matches!(motion, Motion::Up(_));
                let line = r.buffer.line_of(r.view.sel.caret);
                let row = r.view.folds.row_of(line);
                let last = r.view.folds.row_of(r.buffer.len_lines().saturating_sub(1));
                let to = r.view.folds.line_at_row(if up {
                    row.saturating_sub(n)
                } else {
                    (row + n).min(last)
                });
                let motion = match to.cmp(&line) {
                    std::cmp::Ordering::Less => Motion::Up(line - to),
                    std::cmp::Ordering::Greater => Motion::Down(to - line),
                    std::cmp::Ordering::Equal => motion,
                };
                r.view.sel = selection::apply(
                    &r.buffer,
                    r.view.sel,
                    motion,
                    mods.shift,
                    crate::live::tab_width(),
                );
            }
            _ => {
                r.view.sel = selection::apply(
                    &r.buffer,
                    r.view.sel,
                    motion,
                    mods.shift,
                    crate::live::tab_width(),
                )
            }
        }
        if matches!(motion, Motion::Up(n) | Motion::Down(n) if n > 1) {
            // Page keys move the view with the caret.
            let d = page as f64
                * if matches!(motion, Motion::Up(_)) {
                    -1.0
                } else {
                    1.0
                };
            view::scroll_rows(r, d);
        }
        view::reveal(r, r.view.sel.caret, false);
        self.caret_reset();
        true
    }

    /// Keys for the focused box of the bar. True when the key was used.
    pub(super) fn find_key(&mut self, name: &KeyName, mods: Mods, typed: Option<&str>) -> bool {
        use crate::commands::CommandId as C;
        // The Mac's text keys (Command+arrows to the ends, Option+arrows by word).
        let (name, mods) = mdshared_ui::keys::text_key(name.clone(), mods);
        let name = &name;
        let (which, replace_open) = (self.ui.field, self.ui.replace_open);
        let naming = self.ui.naming;
        let has_history = matches!(which, BarField::Find | BarField::Replace)
            && !self.ui.recall(which).is_empty();
        let f = self.ui.field_mut();
        let (word, extend) = (mods.ctrl, mods.shift);
        let changed = match (name, mods.ctrl) {
            // The panel's box: Enter plans the replacement in the files it searched.
            (KeyName::Enter, _) if which == BarField::ResultsReplace => {
                self.replace_all_in_files();
                return true;
            }
            // The name typed over the library pane: Enter uses it, Escape drops it.
            (KeyName::Enter, _) if which == BarField::Library => {
                self.library_edit_commit();
                return true;
            }
            (KeyName::Escape, _) if which == BarField::Library => {
                self.library_edit_cancel();
                return true;
            }
            (KeyName::Tab, _) if which == BarField::Library => return true,
            // The boxes of the folder and the kinds: Enter searches again with them.
            (KeyName::Enter, _)
                if matches!(which, BarField::ResultsFolder | BarField::ResultsKinds) =>
            {
                // The keyboard goes to the answer, unless the find box was asked for first.
                self.ui.find_focused = false;
                self.command(C::FindInFiles);
                return true;
            }
            (KeyName::Tab, false)
                if matches!(which, BarField::ResultsFolder | BarField::ResultsKinds) =>
            {
                self.ui.field = if which == BarField::ResultsFolder {
                    BarField::ResultsKinds
                } else {
                    BarField::ResultsFolder
                };
                self.ui.field_mut().select_all();
                self.caret_reset();
                return true;
            }
            (KeyName::Enter, true) if mods.shift && !mods.alt => {
                self.command(C::ReplaceAll);
                return true;
            }
            (KeyName::Enter, _) if which == BarField::Replace => {
                self.command(C::ReplaceNext);
                return true;
            }
            (KeyName::Enter, _) if which == BarField::Goto && naming => {
                // The name of the macro: kept when it is a good one, else left to correct.
                let name = self.ui.goto.text().to_string();
                if self.macros.save_as(&name) {
                    let kept = crate::macros::clean_name(&name).unwrap_or_default();
                    self.docs.confirm_toast(&strings::macro_saved(&kept));
                    self.ui.goto.clear();
                    self.ui.naming = false;
                    self.ui.field = BarField::Find;
                    self.ui.find_focused = false;
                } else {
                    self.docs.set_toast(strings::MACRO_NAME_BAD);
                }
                self.caret_reset();
                return true;
            }
            (KeyName::Enter, _) if which == BarField::Goto => {
                // A line that reads as one is gone to and the keyboard is the text's again;
                // anything else stays to be corrected.
                if let Some((line, col)) = strings::parse_line_col(self.ui.goto.text())
                    && self.docs.go_to(line, col)
                {
                    self.ui.goto.clear();
                    self.ui.field = BarField::Find;
                    self.ui.find_focused = false;
                }
                self.caret_reset();
                return true;
            }
            (KeyName::Escape, _) if which == BarField::Goto => {
                self.ui.naming = false;
                self.ui.field = BarField::Find;
                self.ui.find_focused = false;
                self.caret_reset();
                return true;
            }
            (KeyName::Enter, _) => {
                self.remember_find();
                self.docs.find_step_scoped(!mods.shift);
                return true;
            }
            (KeyName::Tab, false)
                if replace_open && !matches!(which, BarField::Goto | BarField::ResultsReplace) =>
            {
                // Between the two boxes.
                self.ui.field = match which {
                    BarField::Find => BarField::Replace,
                    _ => BarField::Find,
                };
                self.ui.field_mut().select_all();
                self.caret_reset();
                return true;
            }
            (KeyName::Escape, _) => {
                // Back to the text; the query and its marks stay.
                self.ui.find_focused = false;
                self.caret_reset();
                return true;
            }
            (KeyName::Left, _) => f.key(EditKey::Left, word, extend),
            (KeyName::Right, _) => f.key(EditKey::Right, word, extend),
            (KeyName::Home, _) => f.key(EditKey::Home, false, extend),
            (KeyName::End, _) => f.key(EditKey::End, false, extend),
            (KeyName::Backspace, _) => f.key(EditKey::Backspace, word, false),
            (KeyName::Delete, _) => f.key(EditKey::Delete, word, false),
            (KeyName::Char('a'), true) if !mods.alt => {
                f.select_all();
                false
            }
            (KeyName::Char('c'), true) if !mods.alt => {
                if f.has_selection() {
                    platform::set_clipboard_text(f.selected_text());
                }
                false
            }
            (KeyName::Char('x'), true) if !mods.alt => {
                if f.has_selection() {
                    platform::set_clipboard_text(f.selected_text());
                }
                f.delete_selection()
            }
            // The box's own undo and redo (Ctrl+Y, or Ctrl+Shift+Z), not the document's.
            (KeyName::Char('z'), true) if !mods.alt && mods.shift => f.redo(),
            (KeyName::Char('z'), true) if !mods.alt => f.undo(),
            (KeyName::Char('y'), true) if !mods.alt && !mods.shift => f.redo(),
            (KeyName::Char('v'), true) if !mods.alt => match platform::clipboard_line() {
                Some(t) => f.insert(&t),
                None => false,
            },
            (KeyName::Up | KeyName::Down, false) if has_history => {
                // The remembered queries (or replacements), newest first.
                let up = matches!(name, KeyName::Up);
                let current = self.ui.field_ref().text().to_string();
                let r = self.ui.recall_mut(which);
                let next = if up {
                    r.older(&current).map(str::to_string)
                } else {
                    r.newer().map(str::to_string)
                };
                if let Some(t) = next {
                    self.ui.field_mut().set_text(&t);
                    if which == BarField::Find {
                        self.find_changed();
                    }
                }
                self.caret_reset();
                return true;
            }
            (KeyName::Up | KeyName::Down | KeyName::PageUp | KeyName::PageDown, false) => {
                return false;
            }
            _ => {
                // Typed text, or a shortcut (`keys::types_text`: AltGr on Windows, Option on a
                // Mac types).
                let typed = typed.filter(|t| !t.chars().any(char::is_control));
                match typed {
                    Some(t) if mdshared_ui::keys::types_text(mods) => f.insert(t),
                    _ => return false,
                }
            }
        };
        if changed && matches!(which, BarField::Find | BarField::Replace) {
            // Typing starts a new draft; the history is walked from its newest again.
            self.ui.recall_mut(which).typed();
        }
        if changed && which == BarField::Find {
            self.find_changed();
        }
        self.caret_reset();
        true
    }

    /// One auto-scroll step of a selection drag with the pointer outside the text.
    pub(super) fn autoscroll(&mut self) {
        if self.ui.drag == Some(Drag::Preview) {
            self.preview_autoscroll();
            return;
        }
        let (x, y) = self.ui.mouse;
        let Some(doc) = self.docs.active_doc() else {
            return;
        };
        let area = view::text_area(doc, self.areas.text);
        let dy = if y < area.y {
            y - area.y
        } else if y >= area.bottom() {
            y - area.bottom() + 1.0
        } else {
            0.0
        };
        let dx = if x < area.x {
            x - area.x
        } else if x >= area.right() {
            x - area.right() + 1.0
        } else {
            0.0
        };
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let (down, right) = autoscroll_step(dx, dy);
        if let Some(r) = self.docs.active_ready_mut() {
            view::scroll_rows(r, down);
            r.view.left = (r.view.left + right).max(0.0);
        }
        // Clamp through a layout pass, then extend the selection to the pointer.
        let region = self.areas.text;
        if let Some(i) = self.docs.active() {
            self.view.layout(&mut self.docs.tabs[i], region, self.scale);
        }
        if let Some(drag) = self.ui.drag {
            self.drag_to(drag, x, y);
        }
        self.wants_frame = true;
    }
}

/// Whether a press on the title row waits for the pointer to move before the window is dragged.
/// On Wayland the compositor takes the pointer when the move starts and the second click of a
/// double click never arrives, so a press that does not move must not start one. Windows runs
/// its own move loop and still delivers the second click: it is left as it was.
const DEFER_TITLE_DRAG: bool = cfg!(not(windows));

/// How far (logical px, either axis) the pointer goes from a title row press before it is a drag.
const TITLE_DRAG_SLOP: f32 = 4.0;

/// What a press on the title row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TitlePress {
    /// The second click of a double click: maximise or restore.
    Maximize,
    /// Start moving the window now.
    DragNow,
    /// Wait for the pointer to move; a release first leaves the press to count as a click.
    DragOnMove,
}

/// The character an open menu reads as an access key: a printable one typed without Ctrl or Alt
/// (the text the key produced, else the bare key). Space, Enter, Tab and the other named keys are
/// not letters.
/// The part of `a` inside `b`, if any.
fn clipped(a: Rect, b: Rect) -> Option<Rect> {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = (a.right().min(b.right()), a.bottom().min(b.bottom()));
    (x0 < x1 && y0 < y1).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

fn access_char(name: &Option<KeyName>, typed: Option<&str>, mods: Mods) -> Option<char> {
    if mods.ctrl || mods.alt {
        return None;
    }
    let printable = |c: &char| !c.is_control() && !c.is_whitespace();
    if let Some(t) = typed {
        let mut chars = t.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && printable(&c)
        {
            return Some(c);
        }
    }
    match name {
        Some(KeyName::Char(c)) if printable(c) => Some(*c),
        _ => None,
    }
}

fn title_press(clicks: u32, deferred: bool) -> TitlePress {
    if clicks == 2 {
        TitlePress::Maximize
    } else if deferred {
        TitlePress::DragOnMove
    } else {
        TitlePress::DragNow
    }
}

fn title_moved(from: (f32, f32), to: (f32, f32)) -> bool {
    (to.0 - from.0).abs() > TITLE_DRAG_SLOP || (to.1 - from.1).abs() > TITLE_DRAG_SLOP
}

/// One auto-scroll step for a pointer `dx`, `dy` logical px outside the text area on each axis
/// (0 when inside on that axis): (lines down, logical px right). An axis the pointer is inside
/// on does not move (`f32::signum` of 0 is 1, so it is not used there).
fn autoscroll_step(dx: f32, dy: f32) -> (f64, f64) {
    let down = if dy == 0.0 {
        0.0
    } else {
        (dy.abs() / 20.0).clamp(0.25, 3.0) * dy.signum()
    };
    let right = if dx == 0.0 {
        0.0
    } else {
        (dx.abs() * 0.6).clamp(4.0, 60.0) * dx.signum()
    };
    (down as f64, right as f64)
}

/// The key a key event stands for: by the key without modifiers, else by the logical key, else,
/// for text that came without a key (characters sent as `KEYEVENTF_UNICODE` by on-screen
/// keyboards, emoji pickers and remapping tools reach winit as `Key::Unidentified`, and a
/// sequence of several code points names no key), a character key of the text's first
/// character, so that the text itself, which every text box takes from the event's `text`, is
/// not thrown away. Text with a control character, and any text while Ctrl or Alt is held, is
/// left to the keys.
pub(super) fn event_key(
    bare: &winit::keyboard::Key,
    logical: &winit::keyboard::Key,
    text: Option<&str>,
    mods: Mods,
) -> Option<keys::Key> {
    keys::key_of(bare)
        .or_else(|| keys::key_of(logical))
        .or_else(|| {
            let text = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))?;
            if mods.ctrl || mods.alt {
                return None;
            }
            let c = text.chars().next()?;
            Some(keys::Key::Name(KeyName::Char(
                c.to_lowercase().next().unwrap_or(c),
            )))
        })
}

#[cfg(test)]
mod tests {
    use super::{TitlePress, access_char, autoscroll_step, event_key, title_moved, title_press};
    use crate::keys::{Key, KeyName, Mods};
    use winit::keyboard::{Key as WKey, NamedKey, NativeKey};

    /// Characters sent as `KEYEVENTF_UNICODE` (on-screen keyboards, emoji pickers, remapping
    /// tools) arrive as `Key::Unidentified` with the text in the event, and a sequence of
    /// several code points has no key name either: the text must still reach the boxes.
    #[test]
    fn text_without_a_key_name_still_gets_a_key_so_that_it_is_typed() {
        let none = Mods::default();
        let packet = WKey::Unidentified(NativeKey::Unidentified);
        let name = |c| Some(Key::Name(KeyName::Char(c)));
        assert_eq!(
            event_key(&packet, &packet, Some("\u{e9}"), none),
            name('\u{e9}')
        );
        assert_eq!(
            event_key(&packet, &packet, Some("\u{20ac}"), none),
            name('\u{20ac}')
        );
        // A ZWJ sequence: no key name in the logical key (several characters), still text.
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let multi = WKey::Character(family.into());
        assert_eq!(
            event_key(&packet, &multi, Some(family), none),
            name('\u{1f468}')
        );
        // A key that has a name keeps it, whatever the text.
        let a = WKey::Character("a".into());
        assert_eq!(event_key(&a, &a, Some("a"), none), name('a'));
        let enter = WKey::Named(NamedKey::Enter);
        assert_eq!(
            event_key(&enter, &enter, Some("\r"), none),
            Some(Key::Name(KeyName::Enter))
        );
        // No text, a control character, or Ctrl or Alt held: nothing to type, no key.
        assert_eq!(event_key(&packet, &packet, None, none), None);
        assert_eq!(event_key(&packet, &packet, Some("\u{1}"), none), None);
        let ctrl = Mods { ctrl: true, ..none };
        assert_eq!(event_key(&packet, &packet, Some("x"), ctrl), None);
    }

    #[test]
    fn a_menu_reads_printable_keys_without_ctrl_or_alt_as_access_keys() {
        let none = Mods::default();
        let ch = |c| Some(KeyName::Char(c));
        assert_eq!(access_char(&ch('f'), Some("f"), none), Some('f'));
        // The produced text wins (shift, a layout), the bare key stands in without it.
        assert_eq!(access_char(&ch('f'), Some("F"), none), Some('F'));
        assert_eq!(access_char(&ch('f'), None, none), Some('f'));
        assert_eq!(access_char(&ch('é'), Some("é"), none), Some('é'));
        // Not letters: named keys, space, text of several characters.
        assert_eq!(access_char(&Some(KeyName::Space), Some(" "), none), None);
        assert_eq!(access_char(&Some(KeyName::Enter), None, none), None);
        assert_eq!(access_char(&Some(KeyName::Down), None, none), None);
        assert_eq!(access_char(&None, Some("ab"), none), None);
        // Ctrl and Alt are shortcuts.
        let ctrl = Mods { ctrl: true, ..none };
        let alt = Mods { alt: true, ..none };
        assert_eq!(access_char(&ch('f'), Some("f"), ctrl), None);
        assert_eq!(access_char(&ch('f'), Some("f"), alt), None);
    }

    #[test]
    fn a_title_press_drags_only_after_the_pointer_moves_where_that_is_deferred() {
        // Deferred (Wayland and the other desktops): the first press waits, the second maximises.
        assert_eq!(title_press(1, true), TitlePress::DragOnMove);
        assert_eq!(title_press(2, true), TitlePress::Maximize);
        // Windows keeps the immediate move; its double click still maximises.
        assert_eq!(title_press(1, false), TitlePress::DragNow);
        assert_eq!(title_press(2, false), TitlePress::Maximize);
        // A third click is a new first click.
        assert_eq!(title_press(3, true), TitlePress::DragOnMove);
        // A jitter of a pixel or two is a click; a few pixels on either axis is a drag.
        assert!(!title_moved((100.0, 10.0), (102.0, 11.0)));
        assert!(!title_moved((100.0, 10.0), (96.0, 14.0)));
        assert!(title_moved((100.0, 10.0), (105.0, 10.0)));
        assert!(title_moved((100.0, 10.0), (100.0, 4.0)));
    }

    #[test]
    fn autoscroll_moves_only_the_axes_outside() {
        // Left of the text at the same height: no vertical scroll.
        let (down, right) = autoscroll_step(-30.0, 0.0);
        assert_eq!(down, 0.0);
        assert!(right < 0.0);
        // Below the text: no horizontal scroll.
        let (down, right) = autoscroll_step(0.0, 40.0);
        assert_eq!(right, 0.0);
        assert_eq!(down, 2.0);
        // Above and to the right at once.
        let (down, right) = autoscroll_step(10.0, -5.0);
        assert_eq!((down, right), (-0.25, 6.0));
        assert_eq!(autoscroll_step(0.0, 0.0), (0.0, 0.0));
    }
}
