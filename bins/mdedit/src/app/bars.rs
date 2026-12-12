//! The main window's scroll bars on the toolkit's `scroll::BarPointer`: the text of both panes
//! (down and across) and the list scrollers (the files pane, a dialog, the results, the visual
//! editing page). A press on a thumb holds it, exactly (the drag is worked out in `f64` from the
//! bars as they are on each move); a press on the track pages once towards the press and, held,
//! pages again after 200 ms and then every 50 ms until the thumb reaches the pointer. The repeat
//! is a deadline of `timers`; `end_held` (focus lost) cancels it.
//!
//! The text keeps its own offsets (`view::scroll_to`, `view.left`), so each call builds a
//! `Viewport` from the geometry (rows, in rows; sideways, in px) and writes back what moved.
//!
//! A press keeps what the window showed (`ui::Shown`): once the window shows another document
//! there (Ctrl+Tab, a tab clicked or closed, a file opened, the other pane given the keyboard),
//! the next move, repeat or release lets go and scrolls nothing.

use super::*;
use crate::ui::{BarHold, Shown};
use mdshared_ui::scroll::{Bars, bar_at, scrollbar};
use mdshared_ui::viewport::Viewport;

/// One scroller as `BarPointer` sees it.
struct BarView {
    bars: Bars,
    vp: Viewport,
    /// The pane and geometry of a text scroller, which writes its offsets back its own way.
    text: Option<(usize, view::Geom)>,
    target: Scroller,
}

impl App {
    /// What the window shows where its bars scroll, now.
    fn bar_shown(&self) -> Shown {
        let id = |i: Option<usize>| i.and_then(|i| self.docs.tabs.get(i)).map(|d| d.id);
        Shown {
            active: id(self.docs.active()),
            other: id(self.docs.pane1()),
            other_left: self.docs.other_left,
            same_file: self.docs.same_file,
            outline: self.ui.outline.on,
            library: self.ui.library.on,
        }
    }

    /// The held bar's scroller and its view, while the window shows what it showed at the
    /// press; otherwise the hold is dropped and the answer is `None`.
    fn held_view(&mut self) -> Option<BarView> {
        let hold = self.ui.bar_hold?;
        let v = (hold.shown == self.bar_shown())
            .then(|| self.bar_view(hold.target))
            .flatten();
        if v.is_none() {
            self.bar_cancel();
        }
        v
    }

    /// The bars and a viewport at the offsets of `target`.
    fn bar_view(&mut self, target: Scroller) -> Option<BarView> {
        match target {
            Scroller::Text | Scroller::TextH | Scroller::OtherText | Scroller::OtherTextH => {
                let pane =
                    usize::from(matches!(target, Scroller::OtherText | Scroller::OtherTextH));
                let (down, across, g) = self.text_bars(pane)?;
                let left = self
                    .docs
                    .with_pane(pane, |doc| doc.ready().map(|r| r.view.left))
                    .flatten()?;
                let (content, view) = g.vscroll();
                let mut vp = Viewport::new(
                    (f64::from(g.extent), f64::from(content)),
                    (f64::from(g.view_w), f64::from(view)),
                );
                vp.offset = (left, g.top);
                Some(BarView {
                    bars: (down, across),
                    vp,
                    text: Some((pane, g)),
                    target,
                })
            }
            _ => {
                let (area, content, view, offset) = self.scroll_geom(target)?;
                let mut vp = Viewport::new((0.0, f64::from(content)), (0.0, f64::from(view)));
                vp.offset = (0.0, f64::from(offset));
                Some(BarView {
                    bars: (scrollbar(area, content, view, offset), None),
                    vp,
                    text: None,
                    target,
                })
            }
        }
    }

    /// Writes what moved in `v` (from `before`) back to where the scroller keeps its offsets.
    fn bar_apply(&mut self, v: &BarView, before: (f64, f64)) {
        let now = v.vp.at();
        match v.text {
            Some((pane, g)) => {
                if now.1 != before.1 {
                    self.with_pane_ready(pane, |r| view::scroll_to(r, &g, now.1));
                }
                if now.0 != before.0 {
                    self.with_pane_ready(pane, |r| {
                        r.view.left = metrics::clamp_left(now.0, g.extent, g.view_w);
                    });
                }
            }
            None => self.set_scroll(v.target, now.1 as f32),
        }
        self.redraw();
    }

    /// A left press on the bar of `target`: holds the thumb, or pages towards the press and holds
    /// the track.
    pub(super) fn bar_press(&mut self, target: Scroller, x: f32, y: f32) {
        let Some(mut v) = self.bar_view(target) else {
            return;
        };
        let Some(hit) = bar_at(v.bars, x, y) else {
            return;
        };
        // A page keeps a row in view in the text, a tenth of the view elsewhere and sideways.
        let overlap = match (hit.bar(), v.text) {
            (mdshared_ui::scroll::Bar::Down, Some(_)) => 1.0,
            (mdshared_ui::scroll::Bar::Down, None) => v.vp.view.1 * 0.1,
            (mdshared_ui::scroll::Bar::Across, _) => v.vp.view.0 * 0.1,
        };
        self.ui.bars = self.ui.bars.overlap(overlap);
        let before = v.vp.at();
        let out = self.ui.bars.press(&mut v.vp, v.bars, x, y, Instant::now());
        if out.scrolled {
            self.bar_apply(&v, before);
        }
        if self.ui.bars.held().is_some() {
            // The marker the drawing and the other holders know a held bar by.
            self.ui.drag = Some(Drag::Thumb { target });
            self.ui.bar_hold = Some(BarHold {
                target,
                shown: self.bar_shown(),
            });
        }
        if out.redraw() {
            self.redraw();
        }
    }

    /// The pointer moved with a bar's press still down: the thumb follows it, or the track's
    /// repeat learns where it is. The press is the bar's until its release even when the bar
    /// went away under it (a resize that made the content fit): the toolkit then holds nothing
    /// and moves nothing, and a bar that comes back does not jump to the pointer.
    pub(super) fn bar_drag(&mut self, x: f32, y: f32) {
        let Some(mut v) = self.held_view() else {
            return;
        };
        let before = v.vp.at();
        let out = self.ui.bars.pointer_move(&mut v.vp, v.bars, x, y);
        if out.scrolled {
            self.bar_apply(&v, before);
        }
        if out.redraw() {
            self.redraw();
        }
    }

    /// The left button went up: the bar lets go. The release goes to the toolkit for every press
    /// a bar took, also one whose bar went away under it, which it is still waiting for.
    pub(super) fn bar_release(&mut self, x: f32, y: f32) {
        if self.ui.bar_hold.is_none() {
            return;
        }
        if let Some(v) = self.held_view() {
            let _ = self.ui.bars.release(v.bars, x, y);
        }
        self.ui.bar_hold = None;
        self.redraw();
    }

    /// A press that was lost (focus left the window, or the window shows something else where
    /// the bar scrolled): the hold, its repeat and the drag are dropped, the offset stays.
    pub(super) fn bar_cancel(&mut self) {
        if self.ui.bars.cancel() {
            self.redraw();
        }
        if self.ui.bar_hold.take().is_some() && matches!(self.ui.drag, Some(Drag::Thumb { .. })) {
            self.ui.drag = None;
            self.redraw();
        }
    }

    /// The repeat of a held track, when it is due.
    pub(super) fn bar_tick(&mut self, now: Instant) {
        if self.ui.bars.deadline().is_none_or(|due| now < due) {
            return;
        }
        let Some(mut v) = self.held_view() else {
            return;
        };
        let before = v.vp.at();
        let out = self.ui.bars.tick(&mut v.vp, v.bars, now);
        if out.scrolled {
            self.bar_apply(&v, before);
        }
    }
}
