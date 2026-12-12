//! The preview pane in the app: opening and closing it, telling it what changed, and the wheel
//! over it. The pane itself is `crate::preview_pane`.

use super::*;
use crate::keys::KeyName;
use crate::preview_pane::Pane;
use std::time::Duration;

/// The wheel moves the page this many logical px a notch, as three lines of mdview's text.
const NOTCH: f32 = 60.0;

impl App {
    /// Looks for mdview and offers the previews in it (or takes them away) by what it finds;
    /// the pane too in the build that needs mdview for it. A pane that is open stays open.
    pub(super) fn look_for_viewer(&mut self) {
        let found = crate::preview_pane::viewer();
        let had = (self.docs.viewer, self.docs.pane);
        self.docs.viewer = found.is_some();
        self.docs.pane =
            crate::preview_pane::STANDALONE || found.is_some() || self.preview.is_some();
        self.viewer_path = Some(found);
        if had != (self.docs.viewer, self.docs.pane) {
            self.redraw();
        }
    }

    /// Opens the preview pane beside the text, or closes it. A split view gives way to it.
    pub(super) fn toggle_preview_pane(&mut self) {
        // Visual editing is drawn on the pane: it ends with it. The pane is the reason for this
        // call, so it goes either way, opened by visual editing or not.
        if self.preview.is_some() && self.visual.is_some() {
            self.stop_visual();
            if self.preview.take().is_some() {
                self.docs.pane_open = false;
            }
            self.relayout_areas();
            self.full = true;
            self.redraw();
            return;
        }
        if self.preview.take().is_some() {
            self.docs.pane_open = false;
        } else {
            if self.viewer_path.is_none() {
                self.look_for_viewer();
            }
            let viewer = self.viewer_path.clone().flatten();
            if viewer.is_none() && !crate::preview_pane::STANDALONE {
                return;
            }
            self.docs.other = None;
            self.docs.same_file = false;
            self.preview = Some(Pane::open(viewer.as_deref(), self.docs.waker()));
            self.docs.pane_open = true;
            self.trace
                .stage(&format!("preview pane opened ({})", self.kind_of_preview()));
            self.preview_sync();
        }
        self.relayout_areas();
        self.full = true;
        self.redraw();
    }

    /// `--trace`: when the pane's first page arrived, and the memory then.
    pub(super) fn trace_preview_page(&mut self) {
        let Some(p) = self.preview.as_ref() else {
            return;
        };
        if p.generation == 1
            && let Some(at) = p.first_page
        {
            self.trace.line(&format!(
                "preview first page {:.1} ms after the pane opened ({})",
                at.as_secs_f64() * 1000.0,
                p.kind
            ));
            self.trace.memory("preview open");
        }
    }

    /// The timing runs start typing once the pane, when asked for, shows its first page.
    pub(super) fn preview_ready(&self) -> bool {
        self.preview
            .as_ref()
            .is_none_or(|p| p.first_page.is_some() || p.ended.is_some())
    }

    /// `--type-steps` with the pane: how long the pane took to show each new text.
    pub(super) fn preview_summary(&self) -> Option<String> {
        let p = self.preview.as_ref()?;
        let ms =
            |v: &[Duration]| -> Vec<f64> { v.iter().map(|d| d.as_secs_f64() * 1000.0).collect() };
        let (r50, r95, rmax) = crate::trace::summary(&ms(&p.round_trips));
        let (s50, s95, smax) = crate::trace::summary(&ms(&p.server_times));
        Some(format!(
            "preview ({}): {} answers, request to pane pixels p50 {r50:.2} ms, p95 {r95:.2} ms, max {rmax:.2} ms; drawing {} frames p50 {s50:.2} ms, p95 {s95:.2} ms, max {smax:.2} ms",
            p.kind,
            p.round_trips.len(),
            p.server_times.len(),
        ))
    }

    fn kind_of_preview(&self) -> &'static str {
        self.preview.as_ref().map_or("none", |p| p.kind)
    }

    /// Hands the pane what changed (its size and theme, the active document's text, the caret's
    /// line) and takes its answers in. True when the pane has something new to show.
    pub(super) fn preview_sync(&mut self) -> bool {
        let dark = self.dark();
        let scale = self.scale;
        let rect = self.areas.preview;
        let visual = self.visual_on();
        // While a block is open the page keeps the text it opened on and stands still; the
        // edits go to it when the block closes.
        let held = self.visual_block().is_some();
        let active = self.docs.active_doc().map(|d| d.id);
        let pending = self.visual.as_mut().and_then(|v| v.take_pending(active));
        let mut requeue = None;
        if self.preview.is_none() && self.visual.is_some() {
            self.end_visual();
        }
        let Some(pane) = self.preview.as_mut() else {
            return false;
        };
        let changed = pane.poll();
        if let Some(r) = rect {
            let w = (r.w * scale).round().max(1.0) as u32;
            let h = (r.h * scale).round().max(1.0) as u32;
            // The line at the pane's left edge is the editor's, not the page's.
            pane.set_view(w.saturating_sub(1).max(1), h, scale, dark);
        }
        if let Some(doc) = self.docs.active_doc()
            && let Some(r) = doc.ready()
            && previewable(doc)
        {
            let version = (doc.revision, r.buffer.revision());
            let base = doc
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(Path::to_path_buf);
            if !held {
                pane.set_text(doc.id, version, base, || {
                    let mut s = String::new();
                    r.buffer.text(0..r.buffer.len_bytes(), &mut s);
                    s
                });
            }
            if let Some(ask) = pending {
                if pane.held || held {
                    // The text waits (for an answer, or for the open block to close): the
                    // question goes after it.
                    requeue = Some(ask);
                } else {
                    match ask {
                        super::visual::Ask::Line(line) => pane.block_of_line(line),
                        super::visual::Ask::At(x, y) => pane.block_at(x, y),
                    }
                }
            }
            let caret = r.view.sel.caret;
            let line = r.buffer.line_of(caret);
            let column = caret - r.buffer.line_range(line).start;
            // In visual editing the page is scrolled by the reader only.
            if !visual {
                pane.follow(line as u32 + 1, column as u32);
            }
        }
        if let Some(line) = requeue
            && let Some(v) = self.visual.as_mut()
        {
            v.pending = Some(line);
        }
        self.preview_copied();
        self.preview_task();
        self.preview_picture(Instant::now());
        // The page's answer about the cursor came after the pointer moved: show it now.
        let (mx, my) = self.ui.mouse;
        if self.ui.drag.is_none()
            && self.ui.popup.is_none()
            && self.on_page(mx, my)
            && let Some(p) = self.preview.as_ref()
        {
            let cursor = page_cursor(p.pointer);
            self.set_cursor(cursor);
        }
        self.ui.page_selected = self
            .preview
            .as_ref()
            .is_some_and(|p| p.focused && !p.selection.is_empty());
        if visual {
            let before = self.areas;
            self.visual_sync();
            self.relayout_areas();
            return changed | (self.areas != before);
        }
        changed | self.preview_scroll_sync()
    }

    /// Synced scrolling: the page puts the editor's top line at its top, or, after the wheel
    /// turned over the page, the editor puts the page's top line at its top. True when the
    /// editor moved.
    fn preview_scroll_sync(&mut self) -> bool {
        let Some(pane) = self.preview.as_mut() else {
            return false;
        };
        let previewable = self.docs.active_doc().is_some_and(previewable);
        let Some(r) = self.docs.active_ready_mut().filter(|_| previewable) else {
            return false;
        };
        let top = view::source_top(r);
        match pane.take_page_top() {
            Some(want) if (want - top).abs() > 1e-3 => {
                view::set_source_top(r, want);
                self.full = true;
                true
            }
            Some(_) => false,
            None => {
                pane.align(top, view::source_ends(r));
                false
            }
        }
    }

    /// The pane's area when it shows a page that can be selected.
    pub(super) fn page_area(&self) -> Option<Rect> {
        let pane = self.preview.as_ref()?;
        let shown = pane.ended.is_none()
            && self
                .docs
                .active_doc()
                .is_some_and(|doc| previewable(doc) && pane.has_frame_for(doc.id));
        self.areas.preview.filter(|_| shown)
    }

    /// Whether the pointer at `x, y` is over the page and nothing is drawn over it there: a
    /// dialog (About, a question) is over the whole window, and its buttons may lie on the page.
    pub(super) fn on_page(&self, x: f32, y: f32) -> bool {
        self.ui.dialog.is_none() && self.page_area().is_some_and(|r| r.contains(x, y))
    }

    /// Window point `x, y` as a point on the page: device pixels from its top left, kept
    /// inside it (the page starts one pixel in, after the line that parts it from the text).
    fn page_point(&self, r: Rect, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale;
        (
            ((x - r.x) * s - 1.0).clamp(0.0, (r.w * s - 2.0).max(0.0)),
            ((y - r.y) * s).clamp(0.0, (r.h * s - 1.0).max(0.0)),
        )
    }

    /// The pointer rests at `x, y` on the page: asks the page for the cursor there, and gives
    /// the one it last answered until the new answer comes.
    pub(super) fn preview_hover(&mut self, x: f32, y: f32) -> CursorIcon {
        let Some(r) = self.page_area() else {
            return CursorIcon::Default;
        };
        let (px, py) = self.page_point(r, x, y);
        match self.preview.as_mut() {
            Some(pane) => {
                pane.hover(px, py);
                page_cursor(pane.pointer)
            }
            None => CursorIcon::Default,
        }
    }

    /// The main button went down at `x, y`: on the page, a selection starts there and the page
    /// takes the keyboard. False if the point could not be read against the presented page.
    pub(super) fn preview_press(&mut self, x: f32, y: f32, clicks: u32) -> bool {
        let Some(r) = self.page_area().filter(|_| self.on_page(x, y)) else {
            return false;
        };
        let (px, py) = self.page_point(r, x, y);
        let accepted = self
            .preview
            .as_mut()
            .is_some_and(|pane| pane.press(r, px, py, clicks));
        if accepted {
            self.ui.find_focused = false;
            self.ui.results.set_focus(false);
            self.ui.drag = Some(Drag::Preview);
            self.redraw();
        }
        accepted
    }

    /// The pointer moved with the button down after a press on the page. Past its top or
    /// bottom, the auto-scroll timer scrolls it.
    pub(super) fn preview_drag(&mut self, x: f32, y: f32) {
        let Some(r) = self.areas.preview else {
            return;
        };
        let (px, py) = self.page_point(r, x, y);
        if let Some(pane) = self.preview.as_mut() {
            pane.drag(px, py);
        }
        let outside = y < r.y || y >= r.bottom();
        if outside && self.ui.autoscroll_due.is_none() {
            self.ui.autoscroll_due = Some(Instant::now() + AUTOSCROLL_TICK);
        } else if !outside {
            self.ui.autoscroll_due = None;
        }
    }

    pub(super) fn preview_release(&mut self) {
        if let Some(pane) = self.preview.as_mut() {
            pane.release();
        }
    }

    pub(super) fn preview_cancel_picture(&mut self) {
        if let Some(pane) = self.preview.as_mut() {
            pane.cancel_picture();
        }
    }

    /// A tick of the auto-scroll while a selection on the page is dragged past its edge: the
    /// page moves (and leads synced scrolling), and the selection follows the pointer.
    pub(super) fn preview_autoscroll(&mut self) {
        let Some(r) = self.areas.preview else {
            return;
        };
        let (x, y) = self.ui.mouse;
        let dy = if y < r.y {
            y - r.y
        } else if y >= r.bottom() {
            y - r.bottom() + 1.0
        } else {
            return;
        };
        // As the text scrolls past its edge: faster the farther the pointer is.
        let by = (dy.abs() / 20.0).clamp(0.25, 3.0) * dy.signum() * 20.0 * self.scale;
        if let Some(pane) = self.preview.as_mut() {
            pane.scroll(by);
        }
        self.preview_drag(x, y);
        self.wants_frame = true;
    }

    /// A right-click at `x, y`: on the page, it takes the keyboard (keeping its selection) and
    /// its menu opens. False when the point is not on the page.
    pub(super) fn preview_menu(&mut self, x: f32, y: f32) -> bool {
        if !self.on_page(x, y) {
            return false;
        }
        let Some(pane) = self.preview.as_mut() else {
            return false;
        };
        pane.focus();
        let selected = !pane.selection.is_empty();
        self.ui.find_focused = false;
        self.ui.results.set_focus(false);
        // Opened by the pointer, so the access-key underlines stay hidden until a key is used.
        let cues = self.ui.keyboard;
        self.show_popup(crate::ui::Popup::with_cues(
            crate::ui::PopupKind::Text,
            crate::overlays::page_menu(selected, x + 2.0, y + 2.0),
            cues,
        ));
        self.redraw();
        true
    }

    /// Whether the page has the keyboard.
    pub(super) fn preview_focused(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| p.focused)
    }

    /// The page gives the keyboard back to the text, its selection cleared.
    pub(super) fn preview_blur(&mut self) {
        if let Some(pane) = self.preview.as_mut()
            && pane.focused
        {
            pane.blur();
            self.redraw();
        }
    }

    /// A key while the page has the keyboard. Copy and Select all act on the page (through
    /// their commands); Escape and any other key give the keyboard back to the text, and the
    /// other keys then do there what they do. True when the key was used.
    pub(super) fn preview_key(&mut self, name: Option<&KeyName>, command: Option<C>) -> bool {
        if !self.preview_focused() {
            return false;
        }
        match (name, command) {
            (_, Some(C::Copy | C::SelectAll)) => false,
            (Some(KeyName::Escape), _) => {
                self.preview_blur();
                true
            }
            (None, None) => false,
            _ => {
                self.preview_blur();
                false
            }
        }
    }

    /// Puts the page's selection on the clipboard when its text has come, as mdview does: the
    /// text and the HTML beside it.
    fn preview_copied(&mut self) {
        let Some(c) = self.preview.as_mut().and_then(|p| p.take_copied()) else {
            return;
        };
        if c.text.is_empty() {
            return;
        }
        #[cfg(test)]
        {
            tests::COPIED.with(|v| *v.borrow_mut() = Some(c.text));
        }
        #[cfg(not(test))]
        if c.html.is_empty() || !platform::set_clipboard_html(&c.html, &c.text) {
            platform::set_clipboard_text(&c.text);
        }
    }

    /// A task box clicked on the page: its mark changes in the text, as an edit that can be
    /// undone; nothing is saved. Only when the text is still the one the page showed.
    fn preview_task(&mut self) {
        let Some((id, version, at, checked)) = self.preview.as_mut().and_then(|p| p.take_task())
        else {
            return;
        };
        let current = self
            .docs
            .active_doc()
            .filter(|d| d.id == id)
            .and_then(|d| d.ready().map(|r| (d.revision, r.buffer.revision())));
        if current == Some(version) && self.ui.dialog.is_none() {
            self.edit(EditOp::SetTask(at, if checked { 'x' } else { ' ' }));
        }
    }

    /// A picture clicked on the page: it opens whole over the window (D-345).
    pub(super) fn preview_picture(&mut self, now: Instant) {
        let Some(((id, version), picture)) =
            self.preview.as_mut().and_then(|p| p.take_picture(now))
        else {
            return;
        };
        if self.ui.dialog.is_some()
            || !self.docs.active_doc().is_some_and(|doc| {
                doc.id == id
                    && doc
                        .ready()
                        .is_some_and(|r| (doc.revision, r.buffer.revision()) == version)
            })
        {
            return;
        }
        self.picture_serial += 1;
        self.picture = Some(crate::picture_view::PictureView {
            picture,
            serial: self.picture_serial,
        });
        self.ui.hide_tip();
        self.pinch.end();
        self.set_cursor(CursorIcon::Default);
        self.full = true;
        self.redraw();
    }

    /// Whether a picture is open over the window.
    pub(super) fn picture_open(&self) -> bool {
        self.picture.is_some()
    }

    pub(super) fn picture_dismiss_press(&mut self, button: MouseButton) -> bool {
        if !self.picture_open() {
            return false;
        }
        self.picture_eats_left_release = button == MouseButton::Left;
        self.picture_close();
        true
    }

    /// Escape or a click: the picture closes, and the window is as it was.
    pub(super) fn picture_close(&mut self) {
        if self.picture.take().is_some() {
            // The click that opened it is no first click of a double one any more.
            self.ui.last_press = None;
            self.full = true;
            self.redraw();
        }
    }

    /// Any input but the wheel over the page: the editor leads synced scrolling again.
    pub(super) fn editor_leads(&mut self) {
        if let Some(pane) = self.preview.as_mut() {
            pane.editor_leads();
        }
    }

    /// The wheel over the pane: true when it was there.
    pub(super) fn preview_wheel(
        &mut self,
        x: f32,
        y: f32,
        notches: f32,
        pixels: Option<f32>,
    ) -> bool {
        if !self.areas.preview.is_some_and(|r| r.contains(x, y)) {
            return false;
        }
        let by = match pixels {
            Some(py) => -py,
            None => -notches * NOTCH * self.scale,
        };
        if let Some(pane) = self.preview.as_mut() {
            pane.scroll(by);
        }
        true
    }
}

impl App {
    /// After an AI run that wrote notes (D-211, pictures plan 4.4): the first note opens in a
    /// tab unless Settings › AI tasks' "After a run, open" says "Nothing"; with "First
    /// note and its preview" and `with_preview`, its preview is shown the Preview button's way.
    /// A split passes `false`: its preview follows the tab if it was showing, and is not turned
    /// on. Whether a tab was opened.
    pub(super) fn open_after_run(&mut self, path: &Path, with_preview: bool) -> bool {
        use mdedit_core::prefs::AfterRun;
        let after = self.docs.prefs.ai_after_run;
        if after == AfterRun::Nothing {
            return false;
        }
        self.open(path);
        // Only for the note itself: if it did not come to the front (it could not be opened),
        // the document in front is not the run's and its preview is left as it was.
        let in_front = self
            .docs
            .active_doc()
            .and_then(|d| d.path.as_deref())
            .is_some_and(|p| mdshared_app::paths::same_path(p, path));
        if after == AfterRun::Preview && with_preview && in_front {
            self.show_preview();
        }
        in_front
    }

    /// Shows the preview of the document in front when it is not showing, the way the Preview
    /// button would; never closes one. Nothing for a document the preview does not draw.
    pub(super) fn show_preview(&mut self) {
        use mdedit_core::prefs::PreviewMode;
        let Some(doc) = self.docs.active_doc() else {
            return;
        };
        // A note just opened is still being read: its name says whether it will be Markdown.
        let loading_markdown = doc.is_loading()
            && doc
                .path
                .as_deref()
                .is_some_and(crate::docs::is_markdown_name);
        if !previewable(doc) && !loading_markdown {
            return;
        }
        // The button's mode needs the text to know it is Markdown; a note still loading takes
        // the mode Settings › Editor chose, as the button will once it is read.
        let mode = if loading_markdown {
            crate::chrome::preview_mode(&self.docs)
        } else {
            crate::chrome::button_mode(&self.docs)
        };
        let shown = match mode {
            PreviewMode::Window => self.preview.is_some(),
            PreviewMode::Viewer | PreviewMode::SideBySide => self.docs.links.contains(doc.id),
        };
        if shown {
            return;
        }
        let command = super::commands::preview_command(mode);
        #[cfg(test)]
        {
            PREVIEW_ASKED.with(|p| p.borrow_mut().push(command));
        }
        #[cfg(not(test))]
        self.command(command);
    }
}

#[cfg(test)]
thread_local! {
    /// The preview commands [`App::show_preview`] would have run, on this thread: a test never
    /// starts the pane's renderer or mdview.
    static PREVIEW_ASKED: std::cell::RefCell<Vec<C>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What [`App::show_preview`] asked for since the last call, on this thread.
#[cfg(test)]
pub(super) fn preview_asked() -> Vec<C> {
    PREVIEW_ASKED.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

/// Whether the pane draws this document: Markdown, or a document that has no file yet.
pub(crate) fn previewable(doc: &crate::docs::Doc) -> bool {
    doc.is_markdown() || doc.path.is_none()
}

/// The cursor the page asks for at a place: a hand over a task box, the text cursor over text.
fn page_cursor(p: mdview_preview::Pointer) -> CursorIcon {
    match p {
        mdview_preview::Pointer::Hand => CursorIcon::Pointer,
        mdview_preview::Pointer::Text => CursorIcon::Text,
        mdview_preview::Pointer::Arrow => CursorIcon::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::super::files_tests::{app, open_now, scratch, type_text};
    use super::*;
    use crate::commands::CommandId as C;
    use crate::ui::Act;
    use std::cell::RefCell;
    use std::time::Duration;

    thread_local! {
        /// What the page's Copy put on the clipboard, in place of the system's in tests.
        pub(super) static COPIED: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    use crate::preview_pane::test_viewer;

    /// Takes the pane's answers in until `until` holds, or five seconds pass.
    fn pump(a: &mut App, until: impl Fn(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            a.preview_sync();
            a.compose();
            if until(a) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn generation(a: &App) -> u64 {
        a.preview.as_ref().map_or(0, |p| p.generation)
    }

    /// The pane's pixels as the screen shows them.
    fn pane_pixels(a: &App) -> Vec<u8> {
        let r = a.areas.preview.expect("a pane");
        let s = a.scale;
        let (x0, y0) = ((r.x * s) as usize + 2, (r.y * s) as usize);
        let (w, h) = ((r.w * s) as usize - 4, (r.h * s) as usize);
        let sw = a.screen.width as usize;
        let mut out = Vec::new();
        for y in y0..y0 + h {
            out.extend_from_slice(&a.screen.pixels[(y * sw + x0) * 4..(y * sw + x0 + w) * 4]);
        }
        out
    }

    /// The owner: About's OK could not be clicked with the pane on. The button lies over the
    /// page, and the page took the press before the dialog saw it.
    #[test]
    fn a_dialog_over_the_page_takes_the_click() {
        let dir = scratch("dialog-over-page");
        let md = dir.join("a.md");
        std::fs::write(&md, "# Title\n\nSome text.\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(test_viewer());
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let page = a.page_area().expect("a page in the pane");
        a.command(C::About);
        a.compose();
        let ok = a.hit_rect(Hit::DlgButton(0)).expect("About's OK");
        assert!(page.contains(ok.cx(), ok.cy()), "OK lies on the page here");
        a.pointer_moved(ok.cx(), ok.cy());
        assert!(!a.on_page(ok.cx(), ok.cy()));
        a.left_press();
        assert!(a.ui.drag.is_none(), "the page took no press");
        a.left_release();
        assert!(a.ui.dialog.is_none(), "OK closed the dialog");
        // With the dialog gone the page takes the pointer again.
        assert!(a.on_page(ok.cx(), ok.cy()));
    }

    /// The device pixels of the screen holding the colour (200, 30, 40): `(x0, y0, x1, y1)`,
    /// in window pixels, of all of them.
    fn red_box(a: &App) -> Option<(usize, usize, usize, usize)> {
        let w = a.screen.width as usize;
        let mut b: Option<(usize, usize, usize, usize)> = None;
        for (i, px) in a.screen.pixels.as_chunks::<4>().0.iter().enumerate() {
            if px[..3] == [40, 30, 200] {
                let (x, y) = (i % w, i / w);
                b = Some(b.map_or((x, y, x, y), |(x0, y0, x1, y1)| {
                    (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
                }));
            }
        }
        b
    }

    /// Work plan phase 3, item 1 (D-345): a screenshot under a bullet is drawn at most 400 px
    /// wide in the preview, a click on it opens it whole over the window, and Escape or a click
    /// closes it, the click reaching nothing under it.
    #[test]
    fn a_picture_in_a_list_is_capped_and_a_click_opens_it_whole() {
        let dir = scratch("pane-list-picture");
        let image =
            mdshared_text::image::Image::new(1600, 900, [200u8, 30, 40, 255].repeat(1600 * 900))
                .unwrap();
        std::fs::write(
            dir.join("shot.png"),
            mdshared_text::image::encode_png(&image),
        )
        .unwrap();
        let md = dir.join("a.md");
        std::fs::write(
            &md,
            "# Steps\n\n- Open the installer.\n\n  ![The first screen](shot.png)\n",
        )
        .unwrap();
        let mut a = app();
        a.size = (1600, 900);
        open_now(&mut a, &md);
        a.viewer_path = Some(test_viewer());
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| red_box(a).is_some());
        let (x0, y0, x1, y1) = red_box(&a).expect("the picture on the page");
        let s = a.scale;
        assert!(
            (x1 - x0 + 1) as f32 <= 400.0 * s + 1.0,
            "capped: {} px wide",
            x1 - x0 + 1
        );
        let pane = a.areas.preview.unwrap();
        assert!(pane.w > 500.0, "the item is wider than the cap: {}", pane.w);
        let at = ((x0 + x1) as f32 / 2.0 / s, (y0 + y1) as f32 / 2.0 / s);
        a.pointer_moved(at.0, at.1);
        a.left_press();
        a.left_release();
        pump(&mut a, |a| a.picture_open());
        let view = a.picture.as_ref().expect("the picture opened");
        assert_eq!((view.picture.width, view.picture.height), (1600, 900));
        a.full = true;
        a.compose();
        let (bx0, _, bx1, _) = red_box(&a).expect("drawn over the window");
        assert!(bx1 - bx0 > x1 - x0, "larger than on the page");
        // Escape closes it; no other key reaches the window while it is open.
        a.key_pressed(
            crate::keys::Key::Name(crate::keys::KeyName::Char('x')),
            Some("x"),
        );
        assert!(a.picture_open());
        assert!(
            !a.docs.active_doc().unwrap().modified(),
            "no key reached the text"
        );
        a.key_pressed(crate::keys::Key::Name(crate::keys::KeyName::Escape), None);
        assert!(!a.picture_open());
        // Opened again, a click anywhere closes it and starts nothing under it.
        a.pointer_moved(at.0, at.1);
        a.left_press();
        a.left_release();
        pump(&mut a, |a| a.picture_open());
        assert!(a.picture_open());
        a.pointer_moved(at.0, at.1);
        a.left_press();
        assert!(!a.picture_open());
        assert!(a.ui.drag.is_none(), "the click reached nothing under it");
        a.left_release();
    }

    fn review_picture() -> (App, PathBuf, (f32, f32)) {
        let (mut a, dir) = picture_document();
        a.viewer_path = Some(test_viewer());
        a.command(C::PreviewPane);
        pump(&mut a, |a| {
            red_box(a).is_some() && a.preview.as_ref().unwrap().idle()
        });
        let at = picture_point(&a);
        (a, dir, at)
    }

    fn picture_document() -> (App, PathBuf) {
        let dir = scratch("review63-preview-picture");
        let image =
            mdshared_text::image::Image::new(1600, 900, [200, 30, 40, 255].repeat(1600 * 900))
                .unwrap();
        std::fs::write(
            dir.join("shot.png"),
            mdshared_text::image::encode_png(&image),
        )
        .unwrap();
        let md = dir.join("a.md");
        std::fs::write(
            &md,
            format!(
                "- [ ] Keep this unchecked\n\n# Title\n\n- Open the installer.\n\n  ![Picture](shot.png)\n\nMore text.\n\n{}",
                "A line below the picture.\n\n".repeat(80),
            ),
        )
        .unwrap();
        let mut a = app();
        a.size = (1600, 900);
        open_now(&mut a, &md);
        (a, dir)
    }

    fn picture_point(a: &App) -> (f32, f32) {
        let (x0, y0, x1, y1) = red_box(a).expect("the picture is rendered in the pane");
        (
            (x0 + x1) as f32 / 2.0 / a.scale,
            (y0 + y1) as f32 / 2.0 / a.scale,
        )
    }

    #[cfg(feature = "embedded-preview")]
    fn batch_picture() -> (App, PathBuf, crate::preview_pane::PreviewBatches) {
        let (mut a, dir) = picture_document();
        let (pane, mut server) = crate::preview_pane::PreviewBatches::new();
        a.preview = Some(pane);
        a.docs.pane_open = true;
        settle_batches(&mut a, &mut server);
        (a, dir, server)
    }

    #[cfg(feature = "embedded-preview")]
    fn settle_batches(a: &mut App, server: &mut crate::preview_pane::PreviewBatches) {
        for _ in 0..20 {
            a.compose();
            a.preview_sync();
            if !server.answer() {
                a.compose();
                assert!(a.preview.as_ref().unwrap().idle());
                return;
            }
        }
        panic!("the controlled renderer did not settle");
    }

    #[cfg(feature = "embedded-preview")]
    fn batch_checkbox(a: &mut App, server: &mut crate::preview_pane::PreviewBatches) -> (f32, f32) {
        let pane = a.page_area().unwrap();
        for y in (0..52).step_by(4) {
            for x in (0..160).step_by(4) {
                let at = (pane.x + x as f32, pane.y + y as f32);
                a.preview_hover(at.0, at.1);
                assert!(server.answer());
                a.preview.as_mut().unwrap().poll();
                if a.preview.as_ref().unwrap().pointer == mdview_preview::Pointer::Hand {
                    a.compose();
                    return at;
                }
            }
        }
        panic!("the checkbox should answer with a hand cursor");
    }

    fn left(a: &mut App, state: ElementState) {
        a.on_window_event(WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        });
    }

    fn click(a: &mut App, at: (f32, f32)) {
        a.pointer_moved(at.0, at.1);
        left(a, ElementState::Pressed);
        left(a, ElementState::Released);
    }

    fn receive_picture_for_review(a: &mut App, at: (f32, f32)) {
        click(a, at);
        await_picture_batch(a);
        assert!(
            a.preview.as_ref().unwrap().picture_buffered(),
            "the renderer answered the original click with a picture"
        );
    }

    /// Let the real renderer answer without dispatching the picture to the app yet.
    fn await_picture_batch(a: &mut App) {
        let pane = a.preview.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pane.idle() {
            pane.poll();
            assert!(Instant::now() < deadline, "the renderer answered");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn review63_a_picture_from_another_document_cannot_open() {
        let (mut a, dir, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        let other = dir.join("other.md");
        std::fs::write(&other, "# Different tab\n").unwrap();
        open_now(&mut a, &other);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "the old tab's answer was dropped");
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn switching_markdown_tabs_hides_the_old_preview_until_the_new_frame() {
        let (mut a, dir, mut server) = batch_picture();
        assert!(red_box(&a).is_some());
        assert!(
            a.hits[Region::Preview.index()]
                .iter()
                .any(|(hit, _)| *hit == Hit::ScrollBar(Scroller::Page))
        );

        let other = dir.join("other.md");
        std::fs::write(&other, "# Different tab\n").unwrap();
        open_now(&mut a, &other);
        a.preview_sync();
        a.compose();
        let waiting = pane_pixels(&a);
        assert!(red_box(&a).is_none());
        assert!(a.hits[Region::Preview.index()].is_empty());

        settle_batches(&mut a, &mut server);
        assert_ne!(pane_pixels(&a), waiting);
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn escape_from_a_visual_block_cancels_its_selection_drag() {
        let (mut a, _, mut server) = batch_picture();
        a.command(C::VisualEdit);
        settle_batches(&mut a, &mut server);
        let page = a.areas.preview.unwrap();
        a.visual_press(page.cx(), page.y + 50.0);
        settle_batches(&mut a, &mut server);
        assert!(a.visual_block().is_some());
        let text = crate::view::text_area(a.docs.active_doc().unwrap(), a.areas.text);
        a.pointer_moved(text.x + 2.0, text.y + 3.0);
        left(&mut a, ElementState::Pressed);
        assert!(matches!(a.ui.drag, Some(Drag::Select { .. })));
        a.pointer_moved(text.right() + 5.0, text.bottom() + 5.0);
        assert!(a.ui.autoscroll_due.is_some());

        a.key_pressed(crate::keys::Key::Name(KeyName::Escape), None);
        assert!(a.visual_block().is_none());
        assert!(a.ui.drag.is_none());
        assert!(a.ui.autoscroll_due.is_none());
        a.pointer_moved(text.cx(), text.cy());
    }

    #[test]
    fn review63_a_picture_from_an_older_text_revision_cannot_open() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        a.edit(EditOp::Insert("New text"));
        assert!(a.docs.active_doc().unwrap().modified());
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "the old revision's answer was dropped");
    }

    #[test]
    fn opening_the_keyboard_palette_cancels_a_pending_picture() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        a.command(C::CommandPalette);
        assert!(a.palette_open());
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open());
    }

    #[test]
    fn review63_second_picture_identity_uses_the_presented_frame() {
        let (mut a, dir, at) = review_picture();
        let other = dir.join("other.md");
        let other_text = std::fs::read_to_string(dir.join("a.md"))
            .unwrap()
            .replace("More text.", "Different text.");
        std::fs::write(&other, other_text).unwrap();
        open_now(&mut a, &other);
        a.preview_sync(); // Send the other document, leaving the old pixels on display.
        await_picture_batch(&mut a); // Even polling the new frame does not put it on screen.

        click(&mut a, at);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the visible frame still belonged to the first tab"
        );

        a.compose();
        a.ui.last_press = None;
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(
            a.picture_open(),
            "the same pixels are clickable after presentation"
        );
    }

    #[test]
    fn review63_second_a_fast_picture_answer_waits_for_double_click_detection() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        let deadline = a.preview.as_ref().unwrap().picture_deadline().unwrap();
        a.preview_picture(deadline - Duration::from_millis(1));
        assert!(!a.picture_open(), "the first answer must wait");

        a.ui.last_press = Some((Instant::now(), at, 1));
        left(&mut a, ElementState::Pressed);
        left(&mut a, ElementState::Released);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "the complete double click opens nothing");
    }

    #[test]
    fn review63_second_scroll_cancels_a_buffered_picture() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        a.on_window_event(WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
            phase: TouchPhase::Moved,
        });
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "a scroll cancels the deferred open");
    }

    #[test]
    fn review63_second_pinch_cancels_a_buffered_picture_before_the_zoom_steps() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        a.on_window_event(WindowEvent::PinchGesture {
            device_id: winit::event::DeviceId::dummy(),
            delta: 0.01,
            phase: TouchPhase::Moved,
        });
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the first movement of a pinch cancels the open"
        );
    }

    #[test]
    fn review63_second_keyboard_zoom_cancels_a_buffered_picture() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        let zoom = a.docs.zoom;
        a.command(C::ZoomIn);
        assert_ne!(a.docs.zoom, zoom);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the zoom command cancels the deferred open"
        );
    }

    #[test]
    fn review63_second_smart_zoom_cancels_a_buffered_picture_at_actual_size() {
        let (mut a, _, at) = review_picture();
        receive_picture_for_review(&mut a, at);
        let zoom = a.docs.zoom;
        a.on_window_event(WindowEvent::DoubleTapGesture {
            device_id: winit::event::DeviceId::dummy(),
        });
        assert_eq!(a.docs.zoom, zoom, "already at actual size");
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the smart zoom cancels even at actual size"
        );
    }

    #[test]
    fn review63_a_second_press_supersedes_the_first_picture_click() {
        let (mut a, _, at) = review_picture();
        click(&mut a, at);
        assert!(a.preview.as_ref().unwrap().picture_pending());
        a.ui.last_press = Some((Instant::now(), at, 1));
        // Queue the second press before polling even one of the first click's answers.
        left(&mut a, ElementState::Pressed);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the first result cannot act between double-click events"
        );
        left(&mut a, ElementState::Released);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the double-click cannot open the picture"
        );
    }

    fn checkbox_in_preview(a: &mut App) -> (f32, f32) {
        let pane = a.page_area().unwrap();
        for y in (0..100).step_by(4) {
            for x in (0..176).step_by(4) {
                let point = (pane.x + x as f32, pane.y + y as f32);
                a.preview_hover(point.0, point.1);
                await_picture_batch(a);
                if a.preview.as_ref().unwrap().pointer == mdview_preview::Pointer::Hand {
                    return point;
                }
            }
        }
        panic!("the checkbox should answer with a hand cursor");
    }

    #[test]
    fn review63_a_checkbox_click_supersedes_a_queued_picture() {
        let (mut a, _, at) = review_picture();
        let checkbox = checkbox_in_preview(&mut a);
        receive_picture_for_review(&mut a, at);
        a.pointer_moved(checkbox.0, checkbox.1);
        left(&mut a, ElementState::Pressed);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the previous click's picture was dropped even before the text edit"
        );
        left(&mut a, ElementState::Released);
        await_picture_batch(&mut a);
        a.preview_task();
        assert!(now_text(&a).contains("- [x] Keep this unchecked"));
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_checkbox_supersedes_a_picture_with_two_batches_waiting() {
        let (mut a, _, mut server) = batch_picture();
        let at = picture_point(&a);
        let checkbox = batch_checkbox(&mut a, &mut server);
        click(&mut a, at);
        let first = server.build_reply().expect("picture release");
        assert!(first.picture.is_some());
        a.pointer_moved(checkbox.0, checkbox.1);
        left(&mut a, ElementState::Pressed);
        let second = server.build_reply().expect("checkbox press");
        assert!(second.task.is_some());

        server.deliver(first);
        server.deliver(second);
        a.preview.as_mut().unwrap().poll();
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(
            !a.picture_open(),
            "the pending picture is gone before applying the task edit"
        );
        a.preview_task();
        assert!(now_text(&a).contains("- [x] Keep this unchecked"));
        left(&mut a, ElementState::Released);
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_two_presses_in_one_batch_cannot_guess_which_task_toggled() {
        let (mut a, _, mut server) = batch_picture();
        let at = picture_point(&a);
        let checkbox = batch_checkbox(&mut a, &mut server);
        click(&mut a, checkbox);
        click(&mut a, at);
        let reply = server.build_reply().expect("a batch with both clicks");
        assert!(
            reply.task.is_some(),
            "the renderer kept the first press's task"
        );
        server.deliver(reply);
        a.preview_sync();
        assert!(now_text(&a).contains("- [ ] Keep this unchecked"));
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_late_task_reply_keeps_the_document_that_was_clicked() {
        let (mut a, dir, mut server) = batch_picture();
        let first_tab = a.docs.active().unwrap();
        let checkbox = batch_checkbox(&mut a, &mut server);
        click(&mut a, checkbox);
        let reply = server.build_reply().expect("task press");
        assert!(reply.task.is_some());
        let other = dir.join("other.md");
        std::fs::copy(dir.join("a.md"), &other).unwrap();
        open_now(&mut a, &other);
        a.preview_sync(); // Send the new document before the old click's answer arrives.
        server.deliver(reply);
        a.preview_sync();
        assert!(now_text(&a).contains("- [ ] Keep this unchecked"));
        a.docs.activate(first_tab);
        assert!(now_text(&a).contains("- [ ] Keep this unchecked"));
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_scrolled_preview_refuses_input_while_the_request_is_in_flight() {
        check_scrolled_preview_press(false);
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_scrolled_preview_refuses_input_until_its_frame_is_presented() {
        check_scrolled_preview_press(true);
    }

    #[cfg(feature = "embedded-preview")]
    fn check_scrolled_preview_press(answer_first: bool) {
        let (mut a, _, mut server) = batch_picture();
        let at = picture_point(&a);
        a.pointer_moved(at.0, at.1);
        a.on_window_event(WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
            phase: TouchPhase::Moved,
        });
        let original_top = a.preview.as_ref().unwrap().top;

        if answer_first {
            assert!(server.answer());
            a.preview_sync();
            assert!(a.preview.as_ref().unwrap().top > original_top);
        }
        left(&mut a, ElementState::Pressed);
        assert!(
            a.ui.drag.is_none(),
            "the new geometry has not reached the screen"
        );
        left(&mut a, ElementState::Released);

        assert!(
            a.ui.last_press.is_none(),
            "rejected presses do not arm a double click"
        );
        settle_batches(&mut a, &mut server);
        left(&mut a, ElementState::Pressed);
        assert_eq!(a.ui.drag, Some(Drag::Preview));
        assert_eq!(a.ui.last_press.unwrap().2, 1);
        left(&mut a, ElementState::Released);
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_a_rejected_press_does_not_count_as_a_first_click() {
        let (mut a, _, _server) = batch_picture();
        let at = picture_point(&a);
        let mut moved = a.areas.preview.unwrap();
        moved.x += 1.0;
        a.areas.preview = Some(moved);
        click(&mut a, at);
        assert!(
            a.ui.last_press.is_none(),
            "the rejected click must not arm a double click"
        );
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_a_painted_placeholder_cannot_authorize_a_picture_press() {
        let (mut a, dir, _server) = batch_picture();
        let md = a.docs.active().unwrap();
        let at = picture_point(&a);
        let plain = dir.join("other.txt");
        std::fs::write(&plain, "No preview here.").unwrap();
        open_now(&mut a, &plain);
        a.compose();
        // Switch back before drawing the returned tab. The display still shows the placeholder.
        a.docs.activate(md);
        a.pointer_moved(at.0, at.1);
        left(&mut a, ElementState::Pressed);
        assert!(
            a.ui.drag.is_none(),
            "the placeholder never presented the Markdown frame"
        );
        left(&mut a, ElementState::Released);
        a.compose();
        left(&mut a, ElementState::Pressed);
        assert_eq!(a.ui.drag, Some(Drag::Preview));
        left(&mut a, ElementState::Released);
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_a_picture_deadline_wakes_an_otherwise_idle_window() {
        let (mut a, _, mut server) = batch_picture();
        a.focused = false;
        let at = picture_point(&a);
        click(&mut a, at);
        let response = server
            .build_reply()
            .expect("the click is answered in one batch");
        assert!(response.picture.is_some());
        server.deliver(response);
        a.preview.as_mut().unwrap().poll();
        let at = a.preview.as_ref().unwrap().picture_deadline().unwrap();
        assert_eq!(a.next_wake(at - Duration::from_nanos(1)), Some(at));
        assert!(!a.picture_open());
        a.next_wake(at);
        assert!(
            a.picture_open(),
            "no new input or renderer answer was needed"
        );
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn review63_third_an_unsaved_prompt_cancels_a_pending_picture() {
        let (mut a, _, mut server) = batch_picture();
        assert!(a.edit(EditOp::Insert("Unsaved ")));
        settle_batches(&mut a, &mut server);
        let at = picture_point(&a);
        click(&mut a, at);
        assert!(server.answer());
        a.preview.as_mut().unwrap().poll();
        assert!(a.preview.as_ref().unwrap().picture_buffered());

        a.command(C::CloseTab);
        assert_eq!(a.ui.dialog.as_ref().unwrap().kind, DialogKind::Unsaved);
        assert!(!a.preview.as_ref().unwrap().picture_pending());
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "the unsaved question remains visible");
    }

    #[test]
    fn review63_focus_loss_ends_a_picture_press_without_clicking() {
        let (mut a, _, at) = review_picture();
        a.pointer_moved(at.0, at.1);
        left(&mut a, ElementState::Pressed);
        assert_eq!(a.ui.drag, Some(Drag::Preview));
        a.on_window_event(WindowEvent::Focused(false));
        left(&mut a, ElementState::Released);
        await_picture_batch(&mut a);
        a.preview_picture(Instant::now() + platform::double_click_time());
        assert!(!a.picture_open(), "a cancelled press cannot open a picture");
    }

    #[test]
    fn review63_a_dismissing_release_cannot_choose_a_menu_row_under_the_picture() {
        let (mut a, _, at) = review_picture();
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(a.picture_open());
        a.open_popup(PopupKind::Main);
        a.compose(); // The menu is placed only when it is drawn.
        let menu = a.ui.popup.as_mut().unwrap().root_mut();
        menu.hover = Some(0);
        assert!(
            menu.chosen().is_some(),
            "the underlying row is ready to act"
        );
        let row = menu.row_rect(0);
        assert!(row.w > 0.0 && row.h > 0.0);
        assert!(a.ui.popup.as_ref().unwrap().contains(row.cx(), row.cy()));
        a.pointer_moved(row.cx(), row.cy());
        left(&mut a, ElementState::Pressed);
        assert!(!a.picture_open());
        assert!(
            a.picture_eats_left_release,
            "the dismissal owns the matching release"
        );
        let tabs = a.docs.tabs.len();
        left(&mut a, ElementState::Released);
        assert_eq!(
            a.docs.tabs.len(),
            tabs,
            "the placed New file row did not run"
        );
        assert!(
            !a.picture_eats_left_release,
            "the release was consumed by the picture"
        );
        assert_eq!(
            a.ui.popup_kind(),
            Some(PopupKind::Main),
            "the menu received no release"
        );
    }

    #[test]
    fn review63_second_exit_veto_dismisses_the_picture_so_its_warning_is_visible() {
        let (mut a, dir, at) = review_picture();
        let library = dir.join("library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(library.join("Group.md"), "# Group\n\n- [A](../a.md)\n").unwrap();
        std::fs::write(
            library.join(mdshared_app::library::times::OPENED_FILE),
            "not the library's log\n",
        )
        .unwrap();
        a.settings_override = Some(dir.join("settings.ini"));
        a.library_opened(&dir.join("a.md"));
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(a.picture_open());

        a.on_window_event(WindowEvent::CloseRequested);
        a.compose();
        assert!(!a.exit);
        assert!(!a.picture_open(), "the warning is no longer covered");
        assert!(
            a.docs
                .toast_line()
                .unwrap()
                .text
                .contains("The last note opens could not be kept")
        );
    }

    #[test]
    fn review63_second_preview_answers_keep_the_default_cursor_over_the_picture() {
        let (mut a, _, at) = review_picture();
        let checkbox = checkbox_in_preview(&mut a);
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(a.picture_open());
        a.pointer_moved(checkbox.0, checkbox.1);
        // A cursor answer from the pane can arrive after the overlay starts taking input.
        a.preview_hover(checkbox.0, checkbox.1);
        await_picture_batch(&mut a);
        assert_eq!(
            a.preview.as_ref().unwrap().pointer,
            mdview_preview::Pointer::Hand
        );
        a.preview_sync();
        assert_eq!(a.cursor, CursorIcon::Default);
    }

    #[test]
    fn review63_mac_zoom_gestures_do_not_reach_the_editor_under_a_picture() {
        let (mut a, _, at) = review_picture();
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(a.picture_open());
        a.command(C::ZoomIn);
        let zoom = a.docs.zoom;
        let device_id = winit::event::DeviceId::dummy();
        a.on_window_event(WindowEvent::PinchGesture {
            device_id,
            delta: 1.0,
            phase: TouchPhase::Moved,
        });
        assert_eq!(a.docs.zoom, zoom, "the pinch was consumed");
        a.on_window_event(WindowEvent::DoubleTapGesture { device_id });
        assert_eq!(a.docs.zoom, zoom, "the smart zoom was consumed");
    }

    #[test]
    fn review63_dismissing_the_picture_drops_its_snapshot_during_a_theme_flip() {
        let (mut a, _, at) = review_picture();
        a.motion = crate::motion::Motion::moving(mdshared_ui::anim::ManualClock::new());
        click(&mut a, at);
        pump(&mut a, App::picture_open);
        assert!(a.picture_open());
        a.set_theme(if a.dark() {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        });
        a.compose();
        assert!(a.motion.theme_fade.is_some());
        a.key_pressed(crate::keys::Key::Name(KeyName::Escape), None);
        a.compose();
        assert!(
            a.motion.theme_fade.is_none(),
            "the dismissed picture is no longer blended in"
        );
    }

    #[test]
    fn review63_a_shot_cannot_succeed_when_the_picture_never_opens() {
        let dir = scratch("review63-shot-missed-picture");
        let path = dir.join("bad.png");
        let md = dir.join("a.md");
        std::fs::write(&md, "# No picture here\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.args.preview_pane = true;
        a.args.preview_click = Some((5.0, 5.0));
        assert_ne!(super::super::shot(a, &path), 0);
        assert!(!path.exists());
    }

    #[test]
    fn the_pane_shows_the_page_and_follows_the_typing() {
        let viewer = test_viewer();
        let dir = scratch("pane");
        let md = dir.join("a.md");
        std::fs::write(&md, "# Title\n\nSome text.\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        assert!(a.preview.is_some() && a.docs.pane_open);
        a.compose();
        let pane = a.areas.preview.expect("the pane beside the text");
        assert!(a.areas.text.right() <= pane.x);
        pump(&mut a, |a| generation(a) > 0);
        let ended = &a.preview.as_ref().unwrap().ended;
        assert!(
            generation(&a) > 0 && ended.is_none(),
            "a page arrived: {ended:?}"
        );
        let first = pane_pixels(&a);
        assert!(
            first.chunks(4).any(|p| p != &first[..4]),
            "something is drawn"
        );

        // Typing changes the page.
        let before = generation(&a);
        type_text(&mut a, "More text, and more. ");
        pump(&mut a, |a| generation(a) > before);
        assert!(generation(&a) > before);
        assert!(a.preview.as_ref().unwrap().ended.is_none());
        assert!(pane_pixels(&a) != first);

        // The button closes it again.
        a.command(C::PreviewPane);
        a.compose();
        assert!(a.preview.is_none() && a.areas.preview.is_none());
    }

    #[test]
    fn scrolling_either_side_brings_the_other_to_the_same_line() {
        let viewer = test_viewer();
        let dir = scratch("pane-sync");
        let md = dir.join("a.md");
        let text: String = (0..300)
            .map(|i| format!("Paragraph {i}, a few words long.\n\n"))
            .collect();
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let page_top = |a: &App| a.preview.as_ref().unwrap().top;
        let editor_top = |a: &mut App| view::source_top(a.docs.active_ready_mut().unwrap());
        assert!(page_top(&a) < 1.0);

        // The editor scrolls to line 201 (paragraph 100): the page follows.
        view::scroll_rows(a.docs.active_ready_mut().unwrap(), 200.0);
        a.compose();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > 1000.0);
        let after_editor = page_top(&a);
        assert!(after_editor > 1000.0, "the page followed: {after_editor}");
        assert!((editor_top(&mut a) - 200.0).abs() < 0.01);

        // The wheel over the page: the editor follows, and the page stays where the wheel put it.
        let r = a.areas.preview.unwrap();
        assert!(a.preview_wheel(r.cx(), r.cy(), -10.0, None));
        pump(&mut a, |a| {
            let r = a.docs.active_ready().unwrap();
            r.view.top > 205.0
        });
        let line = editor_top(&mut a);
        assert!(line > 205.0, "the editor followed: {line}");
        let after_wheel = page_top(&a);
        assert!(
            after_wheel > after_editor + 300.0,
            "{after_editor} {after_wheel}"
        );
        // Nothing goes back and forth: a while later both are where they were, nothing waits.
        let quiet = Instant::now() + Duration::from_millis(300);
        pump(&mut a, |_| Instant::now() > quiet);
        assert_eq!(page_top(&a), after_wheel);
        assert!((editor_top(&mut a) - line).abs() < 1e-6);
        assert_eq!(a.preview.as_ref().unwrap().waiting, 0);

        // A key: the editor leads again, and its own scrolling moves the page.
        a.editor_leads();
        view::scroll_rows(a.docs.active_ready_mut().unwrap(), -100.0);
        a.compose();
        pump(&mut a, |a| {
            a.preview.as_ref().unwrap().top < after_wheel - 1000.0
        });
        assert!(page_top(&a) < after_wheel - 1000.0);
    }

    #[test]
    fn the_editor_at_its_end_brings_the_page_to_its_end_wrapped_or_not() {
        let viewer = test_viewer();
        let dir = scratch("pane-end");
        let md = dir.join("a.md");
        // Headings and code are taller on the page than in the text: the page is the longer.
        let text: String = (0..120)
            .map(|i| format!("## Part {i}\n\n```\ncode {i}\n```\n\nA paragraph.\n\n"))
            .collect();
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let at_bottom = |a: &App| {
            let p = a.preview.as_ref().unwrap();
            p.top > 0.0 && p.top >= p.total - p.frame.height as f32 - 0.5
        };
        for wrap in [false, true] {
            a.docs.active_ready_mut().unwrap().wrap = wrap;
            view::scroll_rows(a.docs.active_ready_mut().unwrap(), -1e6);
            a.compose();
            pump(&mut a, |a| a.preview.as_ref().unwrap().top < 1.0);
            // To the editor's end: the page reaches its own.
            view::scroll_rows(a.docs.active_ready_mut().unwrap(), 1e6);
            a.compose();
            pump(&mut a, at_bottom);
            assert!(at_bottom(&a), "wrap {wrap}: the page at its end");
            // Up a line and down again: the page comes back to its end, not above it.
            view::scroll_rows(a.docs.active_ready_mut().unwrap(), -1.0);
            a.compose();
            pump(&mut a, |a| !at_bottom(a));
            assert!(!at_bottom(&a), "wrap {wrap}: a line up moves the page");
            view::scroll_rows(a.docs.active_ready_mut().unwrap(), 1.0);
            a.compose();
            pump(&mut a, at_bottom);
            assert!(at_bottom(&a), "wrap {wrap}: back at its end");
            // The page leading from there leaves the editor at its end.
            let end = view::source_top(a.docs.active_ready_mut().unwrap());
            let r = a.areas.preview.unwrap();
            assert!(a.preview_wheel(r.cx(), r.cy(), -3.0, None));
            let quiet = Instant::now() + Duration::from_millis(300);
            pump(&mut a, |_| Instant::now() > quiet);
            let now = view::source_top(a.docs.active_ready_mut().unwrap());
            assert!((now - end).abs() < 0.01, "wrap {wrap}: {end} {now}");
            a.editor_leads();
        }
    }

    #[test]
    fn a_click_on_a_task_box_ticks_it_in_the_text_without_saving() {
        let viewer = test_viewer();
        let dir = scratch("pane-tasks");
        let md = dir.join("a.md");
        let text = "Tasks:\n\n- [ ] one\n- [x] two\n";
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let r = a.page_area().expect("a page in the pane");
        let now = |a: &App| {
            let b = &a.docs.active_ready().unwrap().buffer;
            let mut s = String::new();
            b.text(0..b.len_bytes(), &mut s);
            s
        };
        let caret = a.docs.active_ready().unwrap().view.sel;
        // Single clicks over the top left of the page, one after another without waiting: the
        // first on a box ticks it; the rest are about a text that has changed since, or miss.
        'scan: for y in (0..(r.h.min(160.0) as u32)).step_by(3) {
            for x in (0..(r.w.min(80.0) as u32)).step_by(3) {
                a.preview_press(r.x + x as f32, r.y + y as f32, 1);
                a.left_release();
                await_picture_batch(&mut a);
                a.preview_sync();
                a.compose();
                if now(&a) != text {
                    break 'scan;
                }
            }
        }
        pump(&mut a, |a| now(a) != text);
        let ticked = now(&a);
        assert!(
            ticked == "Tasks:\n\n- [x] one\n- [x] two\n"
                || ticked == "Tasks:\n\n- [ ] one\n- [ ] two\n",
            "{ticked:?}"
        );
        // An edit like any other: the document is modified, nothing is saved, the caret stays,
        // and Undo takes it back.
        assert!(a.docs.active_doc().unwrap().modified());
        assert_eq!(std::fs::read_to_string(&md).unwrap(), text);
        assert_eq!(a.docs.active_ready().unwrap().view.sel, caret);
        a.command(C::Undo);
        assert_eq!(now(&a), text);
    }

    #[test]
    fn the_cursor_is_a_hand_over_a_box_and_a_tick_leaves_the_page_still() {
        let viewer = test_viewer();
        let dir = scratch("pane-tasks-still");
        let md = dir.join("a.md");
        let mut text = String::from("- [ ] first\n- [x] second\n\n");
        text.extend((0..150).map(|i| format!("Paragraph {i}.\n\n")));
        std::fs::write(&md, &text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let idle = |a: &App| a.preview.as_ref().unwrap().idle();
        // The caret at the end of the text, the page then scrolled back to its top: what the
        // reader sees is the boxes, far from the caret.
        a.docs.active_ready_mut().unwrap().view.sel =
            mdedit_core::selection::Selection::at(text.len());
        a.preview_sync();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > 0.0);
        a.preview.as_mut().unwrap().scroll(-1e9);
        pump(&mut a, |a| {
            a.preview.as_ref().unwrap().top == 0.0 && idle(a)
        });
        let r = a.page_area().expect("a page in the pane");
        // The cursor over the page, asked for at each place: a hand over a box, the text
        // cursor over words.
        let mut hand = None;
        let mut text_cursor = false;
        'scan: for y in (0..(r.h.min(100.0) as u32)).step_by(4) {
            for x in (0..(r.w.min(120.0) as u32)).step_by(4) {
                let (px, py) = (r.x + x as f32, r.y + y as f32);
                a.pointer_moved(px, py);
                pump(&mut a, idle);
                a.preview_sync();
                text_cursor |= a.cursor == CursorIcon::Text;
                if a.cursor == CursorIcon::Pointer {
                    hand = Some((px, py));
                    if text_cursor {
                        break 'scan;
                    }
                }
            }
        }
        let (px, py) = hand.expect("a hand over a box");
        assert!(text_cursor, "the text cursor over words");
        // A click there ticks the box, and the page stays at its top, though the caret is at
        // the far end.
        a.pointer_moved(px, py);
        a.left_press();
        a.left_release();
        pump(&mut a, |a| now_text(a) != text);
        assert_ne!(now_text(&a), text);
        pump(&mut a, |a| idle(a) && generation(a) > 0);
        a.preview_sync();
        assert_eq!(a.preview.as_ref().unwrap().top, 0.0, "the page stayed");
    }

    fn now_text(a: &App) -> String {
        let b = &a.docs.active_ready().unwrap().buffer;
        let mut s = String::new();
        b.text(0..b.len_bytes(), &mut s);
        s
    }

    #[test]
    fn the_page_selects_with_the_mouse_and_copy_takes_its_text() {
        let viewer = test_viewer();
        let dir = scratch("pane-select");
        let md = dir.join("a.md");
        let text: String = (0..80)
            .map(|i| format!("Paragraph {i} of **the** page.\n\n"))
            .collect();
        std::fs::write(&md, &text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let r = a.page_area().expect("a page in the pane");
        let selected = |a: &App| !a.preview.as_ref().unwrap().selection.is_empty();
        let copied = || COPIED.with(|v| v.borrow_mut().take());
        let caret = a.docs.active_ready().unwrap().view.sel;

        // A drag across the first lines of the page: they show selected, the page has the
        // keyboard, and the text keeps its caret.
        a.pointer_moved(r.x + 4.0, r.y + 4.0);
        a.left_press();
        a.pointer_moved(r.x + r.w - 4.0, r.y + 120.0);
        a.left_release();
        pump(&mut a, selected);
        assert!(selected(&a), "the selection shows");
        assert!(a.preview_focused() && !a.text_focused());
        assert_eq!(a.docs.active_ready().unwrap().view.sel, caret);

        // Copy takes the rendered text, not the Markdown.
        a.command(C::Copy);
        pump(&mut a, |_| COPIED.with(|v| v.borrow().is_some()));
        let got = copied().expect("copied");
        assert!(got.starts_with("Paragraph 0 of the page."), "{got:?}");
        assert!(!got.contains("**"));

        // Select all takes the whole page.
        a.command(C::SelectAll);
        a.command(C::Copy);
        pump(&mut a, |_| COPIED.with(|v| v.borrow().is_some()));
        let all = copied().expect("copied");
        assert!(all.contains("Paragraph 79 of the page."), "{}", all.len());
        assert_eq!(
            a.docs.active_ready().unwrap().view.sel,
            caret,
            "the text is not selected"
        );

        // The right-click menu: Copy and Select all, Copy only with something selected; the
        // palette's Copy follows the page too. Copy from the menu takes the page's text.
        a.preview_sync();
        assert!(crate::palette::enabled(C::Copy, &a.docs, &a.ui, true));
        a.pointer_moved(r.x + 40.0, r.y + 40.0);
        a.right_press();
        let items: Vec<(Act, bool)> = {
            let p = a.ui.popup.as_ref().expect("the page's menu");
            p.root()
                .items
                .iter()
                .map(|i| (i.id.clone(), i.enabled))
                .collect()
        };
        assert_eq!(
            items,
            [(Act::Cmd(C::Copy), true), (Act::Cmd(C::SelectAll), true)]
        );
        assert!(
            a.preview_focused(),
            "a right-click keeps the page's keyboard and selection"
        );
        a.choose(Act::Cmd(C::Copy), false);
        pump(&mut a, |_| COPIED.with(|v| v.borrow().is_some()));
        assert!(copied().is_some_and(|t| t.contains("Paragraph 79")));
        // Cut does nothing to the text while the page has the keyboard.
        let before = a.docs.active_ready().unwrap().buffer.len_bytes();
        a.command(C::SelectAll);
        a.command(C::Cut);
        assert_eq!(a.docs.active_ready().unwrap().buffer.len_bytes(), before);

        // Escape gives the keyboard back and clears the page's selection.
        a.key_pressed(crate::keys::Key::Name(crate::keys::KeyName::Escape), None);
        pump(&mut a, |a| !selected(a));
        assert!(!selected(&a) && !a.preview_focused() && a.text_focused());
        a.preview_sync();
        assert!(!crate::palette::enabled(C::Copy, &a.docs, &a.ui, true));
        // With nothing selected on the page, its menu's Copy is off.
        a.pointer_moved(r.x + 40.0, r.y + 40.0);
        a.right_press();
        let copy_on = a.ui.popup.as_ref().unwrap().root().items[0].enabled;
        assert!(!copy_on);
        a.ui.popup = None;

        // A press in the text takes the keyboard from the page too.
        a.pointer_moved(r.x + 4.0, r.y + 4.0);
        a.left_press();
        a.left_release();
        assert!(a.preview_focused());
        let t = a.areas.text;
        a.pointer_moved(t.x + 60.0, t.y + 10.0);
        a.left_press();
        a.left_release();
        assert!(!a.preview_focused());
        // Copy is the text's again.
        a.command(C::Copy);
        let quiet = Instant::now() + Duration::from_millis(200);
        pump(&mut a, |_| Instant::now() > quiet);
        assert!(copied().is_none());
    }

    #[test]
    fn without_mdview_only_the_pane_of_the_standalone_build_is_offered() {
        let dir = scratch("pane-none");
        let md = dir.join("a.md");
        std::fs::write(&md, "# Title\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.compose();
        assert!(a.hit_rect(Hit::Bar(crate::ui::BarItem::Preview)).is_some());
        // What looking for mdview leaves when there is none.
        a.docs.viewer = false;
        a.docs.pane = crate::preview_pane::STANDALONE;
        a.viewer_path = Some(None);
        a.compose();
        let standalone = crate::preview_pane::STANDALONE;
        assert_eq!(
            a.hit_rect(Hit::Bar(crate::ui::BarItem::Preview)).is_some(),
            standalone
        );
        assert_eq!(chrome::preview_button(&a.docs).is_some(), standalone);
        // The modes are on the Preview button's arrow now (issue #7), not in the View menu.
        let view = crate::overlays::preview_menu(&a.docs, 0.0, 0.0, false);
        let tab = crate::overlays::tab_menu(&a.docs, 0, 0.0, 0.0);
        let has = |m: &mdshared_ui::menu::Menu<Act>, ids: &[C]| {
            m.items.iter().any(|it| match it.id {
                Act::Cmd(c) | Act::TabCmd(c, _) => ids.contains(&c),
                _ => false,
            })
        };
        let in_mdview = [C::PreviewInViewer, C::PreviewSideBySide];
        assert!(!has(&view, &in_mdview) && !has(&tab, &in_mdview));
        assert_eq!(has(&view, &[C::PreviewPane]), standalone);
        assert_eq!(has(&tab, &[C::PreviewPane]), standalone);
        // The previews in mdview do nothing from their keys; the pane opens only standalone.
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.is_empty());
        a.command(C::PreviewPane);
        assert_eq!(a.preview.is_some(), standalone);
        if standalone {
            pump(&mut a, |a| generation(a) > 0);
            let p = a.preview.as_ref().unwrap();
            assert!(
                p.generation > 0 && p.ended.is_none(),
                "drawn without mdview: {:?}",
                p.ended
            );
        }
    }

    /// The owner: with a block open, the wheel over the box scrolled the page and left the box
    /// where it was. The box is at the block's place on the page, so it moves with it.
    #[test]
    fn the_open_block_s_box_moves_with_the_page_it_is_on() {
        let viewer = test_viewer();
        let dir = scratch("visual-scroll");
        let md = dir.join("a.md");
        let text: String = (0..80)
            .map(|i| {
                format!(
                    "Paragraph {i}.

"
                )
            })
            .collect();
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(21));
        }
        let boxed = |a: &App| a.areas.preview.and_then(|p| a.visual_box(p));
        pump(&mut a, |a| boxed(a).is_some());
        let before = boxed(&a).expect("the box");
        let top = a.preview.as_ref().unwrap().top;
        a.ui.mouse = (before.x + 20.0, before.y + 15.0);
        // The owner: a right-click in the box opens the text's menu, AI and all.
        a.right_press();
        assert!(
            a.ui.popup
                .as_ref()
                .is_some_and(|p| p.kind == crate::ui::PopupKind::Text && p.root().items.len() > 2),
            "the text's menu in the box"
        );
        a.ui.popup = None;
        a.compose();
        a.wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -2.0));
        pump(&mut a, |a| a.preview.as_ref().unwrap().top != top);
        let moved = a.preview.as_ref().unwrap().top - top;
        assert!(moved > 0.0, "the page scrolled");
        pump(&mut a, |a| boxed(a).is_some_and(|b| b.y != before.y));
        let after = boxed(&a).expect("the box after the scroll");
        assert!(
            (before.y - after.y - moved / a.scale).abs() < 1.0,
            "box {before:?} -> {after:?}, page moved {moved}"
        );
        assert_eq!(
            a.areas.text.y,
            a.visual_text(after).y,
            "the text is in the box"
        );
        // Far enough that the caret leaves the pane: the page stays where the wheel put it.
        let top = a.preview.as_ref().unwrap().top;
        a.wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -15.0));
        pump(&mut a, |a| a.preview.as_ref().unwrap().top != top);
        let far = a.preview.as_ref().unwrap().top;
        assert!(far > top);
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            a.preview_sync();
            a.compose();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            a.preview.as_ref().unwrap().top,
            far,
            "nothing scrolled it back"
        );
        let after = boxed(&a).expect("the box after the far scroll");
        eprintln!(
            "box {after:?} text {:?} pane {:?} view {:?}",
            a.areas.text,
            a.areas.preview,
            a.docs.active_ready().map(|r| r.view.top)
        );
        assert_eq!(a.areas.text, a.visual_text(after), "the text is in the box");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The review of #49, F4: with the open block scrolled above the page, the Menu key opens
    /// the text's menu on the page, at the corner of what shows, not from the box's place.
    #[test]
    fn the_key_menu_of_a_block_scrolled_off_the_page_opens_on_the_page() {
        let viewer = test_viewer();
        let dir = scratch("visual-key-menu");
        let md = dir.join("a.md");
        let text: String = (0..80).map(|i| format!("Paragraph {i}.\n\n")).collect();
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(21));
        }
        let boxed = |a: &App| a.areas.preview.and_then(|p| a.visual_box(p));
        pump(&mut a, |a| boxed(a).is_some());
        let page = a.areas.preview.expect("the page");
        let top = a.preview.as_ref().unwrap().top;
        a.ui.mouse = (page.cx(), page.cy());
        a.wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -15.0));
        pump(&mut a, |a| {
            a.preview.as_ref().unwrap().top != top
                && a.areas
                    .preview
                    .and_then(|p| a.visual_box(p))
                    .is_some_and(|b| b.bottom() < p_top(a))
        });
        let b = boxed(&a).expect("the box");
        assert!(
            b.bottom() < page.y,
            "the box is above the page: {b:?} {page:?}"
        );
        assert!(a.visual_block().is_some() && a.text_focused());
        a.key_pressed(crate::keys::Key::Menu, None);
        let popup = a.ui.popup.as_ref().expect("the text's menu");
        assert_eq!(popup.kind, crate::ui::PopupKind::Text);
        a.compose();
        let menu = a.ui.popup.as_ref().unwrap().root().rect();
        assert!(
            (menu.x - (page.x + 8.0)).abs() < 1.0 && (menu.y - (page.y + 8.0)).abs() < 1.0,
            "at the page's corner: {menu:?} {page:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn p_top(a: &App) -> f32 {
        a.areas.preview.map_or(0.0, |p| p.y)
    }

    #[test]
    fn visual_editing_keeps_the_hidden_text_safe_and_follows_edits_around_the_block() {
        use crate::docs::EditOp;
        use crate::keys::{Key, KeyName};
        let viewer = test_viewer();
        let dir = scratch("visual-safe");
        let md = dir.join("a.md");
        std::fs::write(
            &md,
            "# Title

First paragraph.

- one
- two

Last.
",
        )
        .unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        let text = |a: &App| {
            let r = a.docs.active_ready().unwrap();
            let mut s = String::new();
            r.buffer.text(0..r.buffer.len_bytes(), &mut s);
            s
        };
        let before = text(&a);

        // No block open: typing, Enter, Delete and paste change nothing.
        type_text(&mut a, "xyz");
        a.key_pressed(Key::Name(KeyName::Enter), None);
        a.key_pressed(Key::Name(KeyName::Delete), None);
        a.command(C::Paste);
        a.command(C::Undo);
        assert_eq!(text(&a), before);

        // The list opens; Ctrl+A takes its lines only.
        a.docs.active_ready_mut().unwrap().view.sel = mdedit_core::selection::Selection::at(0);
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(5));
        }
        pump(&mut a, |a| a.visual_block().is_some_and(|b| b.first == 4));
        a.command(C::SelectAll);
        let r = a.docs.active_ready().unwrap();
        let sel = r.view.sel.range();
        let mut got = String::new();
        r.buffer.text(sel, &mut got);
        assert_eq!(
            got,
            "- one
- two"
        );

        // An edit above the block (as Replace All or a reload would make): the block closes, the
        // page gets the text and the block under the caret opens again, on its new lines.
        a.edit(EditOp::ReplaceRange(
            0,
            7,
            "# Title

A new line.",
        ));
        a.compose();
        // The caret is put back in the list, which is on lines 6 and 7 now: it opens there, the
        // page in step with the new text.
        {
            let r = a.docs.active_ready_mut().unwrap();
            let at = r.buffer.line_range(6).start;
            r.view.sel = mdedit_core::selection::Selection::at(at);
        }
        a.compose();
        pump(&mut a, |a| a.visual_block().is_some_and(|b| b.first == 6));
        assert_eq!(a.visual_block().map(|b| b.first), Some(6));
        assert_eq!(
            a.preview.as_ref().unwrap().sent_gap().map(|g| g.0),
            Some((7, 8))
        );

        // Closing the pane ends visual editing.
        a.toggle_preview_pane();
        a.compose();
        assert!(!a.visual_on() && !a.docs.visual_open && a.areas.text.w > 0.0);
    }

    #[test]
    fn visual_editing_opens_a_block_in_place_follows_its_typing_and_puts_it_back() {
        use crate::keys::{Key, KeyName};
        let viewer = test_viewer();
        let dir = scratch("visual");
        let md = dir.join("a.md");
        std::fs::write(
            &md,
            "# Title

First paragraph.

- one
- two

Last.
",
        )
        .unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        let text_before = {
            a.compose();
            a.areas.text
        };
        a.command(C::VisualEdit);
        assert!(a.visual_on() && a.docs.visual_open);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        // The page takes the whole text area; no text view while no block is open.
        let page = a.areas.preview.expect("the page");
        assert_eq!(page, text_before);
        assert_eq!(a.areas.text.w, 0.0);

        // A press near the page's top opens the title.
        a.visual_press(page.cx(), page.y + 50.0);
        pump(&mut a, |a| {
            a.visual_block().is_some() && a.areas.text.w > 0.0
        });
        let block = a.visual_block().expect("a block opened");
        assert_eq!(block.first, 0);
        let boxed = a.areas.text;
        assert!(boxed.y >= page.y && boxed.bottom() <= page.bottom() && boxed.w < page.w);
        let ((first, last), h1) = a.preview.as_ref().unwrap().sent_gap().unwrap();
        assert_eq!((first, last), (1, 1));

        // The caret is on the title's line, near where the click was, not at its start.
        let r = a.docs.active_ready().unwrap();
        let caret = r.view.sel.caret;
        assert_eq!(r.buffer.line_of(caret), 0);
        assert!(caret > 0, "near the click: {caret}");

        // Typing goes into the document; Enter adds a line to the block and the room grows.
        a.key_pressed(Key::Name(KeyName::Home), None);
        type_text(&mut a, "My ");
        a.key_pressed(Key::Name(KeyName::Enter), None);
        a.compose();
        pump(&mut a, |a| {
            a.preview
                .as_ref()
                .unwrap()
                .sent_gap()
                .is_some_and(|g| g.1 > h1)
        });
        let r = a.docs.active_ready().unwrap();
        let mut s = String::new();
        r.buffer.text(0..r.buffer.len_bytes(), &mut s);
        assert!(
            s.starts_with(
                "My 
# Title
"
            ),
            "{s:?}"
        );
        let (lines, h2) = a.preview.as_ref().unwrap().sent_gap().unwrap();
        // The page keeps the text the block opened on: its lines stay, the room grows.
        assert_eq!(lines, (1, 1));
        assert!(h2 > h1);

        // Down from the block's last line goes over the blank line into the next block.
        a.key_pressed(Key::Name(KeyName::Down), None);
        a.compose();
        pump(&mut a, |a| a.visual_block().is_some_and(|b| b.first == 3));
        assert_eq!(a.visual_block().map(|b| b.first), Some(3));
        let r = a.docs.active_ready().unwrap();
        assert_eq!(r.buffer.line_of(r.view.sel.caret), 3);
        // And Up goes back to the title, at its end: "My" before it is a paragraph of its own
        // on the page now, so the heading alone opens.
        a.key_pressed(Key::Name(KeyName::Up), None);
        a.compose();
        pump(&mut a, |a| a.visual_block().is_some_and(|b| b.first == 1));
        assert_eq!(a.visual_block().map(|b| b.first), Some(1));
        let r = a.docs.active_ready().unwrap();
        assert_eq!(r.buffer.line_of(r.view.sel.caret), 1);

        // A press on the page outside the box only closes it, opening nothing; the next opens.
        let page = a.areas.preview.expect("the page");
        a.visual_press(page.x + 4.0, page.y + 50.0);
        a.compose();
        for _ in 0..20 {
            a.preview_sync();
            a.compose();
        }
        assert!(a.visual_block().is_none());
        a.visual_press(page.cx(), page.y + 50.0);
        pump(&mut a, |a| a.visual_block().is_some());

        // Esc puts it back; Ctrl+E again goes back to the text beside the page.
        a.key_pressed(Key::Name(KeyName::Escape), None);
        a.compose();
        assert!(a.visual_block().is_none());
        assert!(a.preview.as_ref().unwrap().sent_gap().is_none());
        a.command(C::VisualEdit);
        a.compose();
        assert!(!a.visual_on() && a.areas.text.w > 0.0);
    }

    /// A long document in visual editing with its page drawn; the viewer's path, or none.
    fn visual_long(tag: &str, text: String) -> Option<(App, PathBuf)> {
        let viewer = test_viewer();
        let dir = scratch(tag);
        let md = dir.join("a.md");
        std::fs::write(&md, text).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        Some((a, dir))
    }

    /// Eighty paragraphs, and from line 21 a list of twelve items: a block taller than a line.
    fn long_with_a_list() -> String {
        let mut text: String = (0..10).map(|i| format!("Paragraph {i}.\n\n")).collect();
        text.extend((0..12).map(|i| format!("- item {i}\n")));
        text.push('\n');
        text.extend((10..80).map(|i| format!("Paragraph {i}.\n\n")));
        text
    }

    /// The scrollbar on the page: its track and thumb as the drawing places them.
    fn page_bar(a: &App) -> Option<(Rect, Rect)> {
        let p = a.preview.as_ref()?;
        let s = a.scale;
        mdshared_ui::scroll::scrollbar(
            a.areas.preview?,
            p.total / s,
            p.frame.height as f32 / s,
            p.top / s,
        )
    }

    #[cfg(feature = "embedded-preview")]
    #[test]
    fn the_plain_preview_scrollbar_pages_and_drags_without_selecting_text() {
        let dir = scratch("plain-preview-scrollbar");
        let md = dir.join("a.md");
        std::fs::write(&md, long_with_a_list()).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(None);
        a.toggle_preview_pane();
        pump(&mut a, |a| a.preview_ready());
        a.compose();
        assert!(!a.visual_on() && a.areas.text.w > 0.0);
        let (track, thumb) = page_bar(&a).expect("overflowing page");
        let bar = Hit::ScrollBar(Scroller::Page);
        assert_eq!(
            a.hit_rect(bar),
            Some(track),
            "the plain preview has a live track"
        );
        assert_eq!(thumb.y, track.y);
        a.pointer_moved(track.cx(), track.bottom() - 6.0);
        a.left_press();
        a.left_release();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > 0.0);
        settle(&mut a);
        let top = a.preview.as_ref().unwrap().top;
        assert!(top > 0.0, "the track scrolls the rendered page");
        let source_before_drag = view::source_top(a.docs.active_ready_mut().unwrap());
        assert!(
            source_before_drag > 0.0,
            "the editor follows the track click"
        );
        let (_, thumb) = page_bar(&a).unwrap();
        a.pointer_moved(thumb.cx(), thumb.cy());
        a.left_press();
        assert!(matches!(
            a.ui.drag,
            Some(Drag::Thumb {
                target: Scroller::Page,
                ..
            })
        ));
        a.pointer_moved(thumb.cx(), track.y + thumb.h * 0.5);
        a.left_release();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top < top);
        settle(&mut a);
        let p = a.preview.as_ref().unwrap();
        assert!(p.top < top && p.selection.is_empty() && !p.focused);
        assert!(
            view::source_top(a.docs.active_ready_mut().unwrap()) < source_before_drag,
            "the editor follows the thumb drag back up"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Pump until the pane has answered everything and the page stands still.
    fn settle(a: &mut App) {
        let mut last = f32::NAN;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            a.preview_sync();
            a.compose();
            let p = a.preview.as_ref().unwrap();
            if p.idle() && p.top == last {
                return;
            }
            last = p.top;
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The owner: "full preview edit mode lacks scroll bar". The page that fills the window had
    /// none: nothing to see where it is, nothing to click or drag.
    #[test]
    fn the_page_in_visual_editing_has_a_scrollbar_to_click_and_drag() {
        let Some((mut a, dir)) = visual_long("visual-page-bar", long_with_a_list()) else {
            return;
        };
        let (track, thumb) = page_bar(&a).expect("the page is longer than the window");
        let hit = a.hits[Region::Preview.index()]
            .iter()
            .find_map(|(h, r)| matches!(h, Hit::ScrollBar(_)).then_some(*r));
        assert_eq!(hit, Some(track), "the bar is a hit area of the page");
        assert_eq!(thumb.y, track.y, "at the top to begin with");
        // The thumb is on the screen: a column of it differs from the page beside it.
        let pixel = |x: f32, y: f32| {
            let (x, y) = ((x * a.scale) as usize, (y * a.scale) as usize);
            let at = (y * a.screen.width as usize + x) * 4;
            a.screen.pixels[at..at + 4].to_vec()
        };
        let y = thumb.y + 20.0;
        assert_ne!(pixel(track.right() - 4.5, y), pixel(track.x - 20.0, y));
        let (content, view) = {
            let p = a.preview.as_ref().unwrap();
            (p.total / a.scale, p.frame.height as f32 / a.scale)
        };

        // The wheel over the bar scrolls the page as over the rest of it.
        a.pointer_moved(track.cx(), track.y + 40.0);
        a.wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -2.0));
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > 0.0);
        assert!(a.preview.as_ref().unwrap().top > 0.0, "the wheel scrolled");
        settle(&mut a);

        // A click on the track below the thumb pages down.
        let before = a.preview.as_ref().unwrap().top;
        let (track, thumb) = page_bar(&a).unwrap();
        a.pointer_moved(track.cx(), track.bottom() - 6.0);
        a.left_press();
        a.left_release();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > before);
        let paged = a.preview.as_ref().unwrap().top;
        assert!(
            (paged - before) / a.scale > view * 0.5,
            "a page: {before} -> {paged}"
        );
        settle(&mut a);

        // The thumb dragged in steps, with the page answering only afterwards: it ends where
        // the thumb is, not past it.
        let (track, thumb2) = page_bar(&a).unwrap();
        assert!(thumb2.y > thumb.y, "the thumb moved down");
        let grab = thumb2.h / 2.0;
        a.pointer_moved(thumb2.cx(), thumb2.y + grab);
        a.left_press();
        assert!(matches!(a.ui.drag, Some(Drag::Thumb { .. })), "held");
        let to = track.y + track.h * 0.4 + grab;
        for y in [thumb2.y + grab - 30.0, thumb2.y + grab - 60.0, to] {
            a.pointer_moved(thumb2.cx(), y);
        }
        a.left_release();
        settle(&mut a);
        let want = mdshared_ui::scroll::offset_for_thumb(track, thumb2.h, to - grab, content, view);
        let top = a.preview.as_ref().unwrap().top / a.scale;
        assert!((top - want).abs() < 2.0, "dragged to {want}, page at {top}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of #46, 6: the visual editing page's bar, as the window's other bars: a press on
    /// the track pages and holds it, the repeat due pages again, a release lets go, and the
    /// window's focus lost with the track held drops the hold and its repeat. (Its thumb drag is
    /// `the_page_in_visual_editing_has_a_scrollbar_to_click_and_drag`.)
    #[test]
    fn the_visual_page_s_held_track_repeats_and_lets_go_when_the_focus_leaves() {
        let text: String = (0..300).map(|i| format!("Paragraph {i}.\n\n")).collect();
        let Some((mut a, dir)) = visual_long("visual-page-hold", text) else {
            return;
        };
        settle(&mut a);
        let top = |a: &App| a.preview.as_ref().unwrap().top;
        let (track, _) = page_bar(&a).expect("the page is longer than the window");
        a.pointer_moved(track.cx(), track.bottom() - 6.0);
        a.left_press();
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > 0.0);
        settle(&mut a);
        let paged = top(&a);
        assert!(paged > 0.0, "the press paged");
        let due = a.ui.bars.deadline().expect("a repeat waits");
        a.timers(due);
        pump(&mut a, |a| a.preview.as_ref().unwrap().top > paged);
        settle(&mut a);
        let again = top(&a);
        assert!(
            again > paged,
            "the held track paged again: {paged} -> {again}"
        );
        a.left_release();
        assert!(a.ui.drag.is_none() && a.ui.bars.held().is_none());
        assert!(a.ui.bars.deadline().is_none());

        let (track, _) = page_bar(&a).unwrap();
        a.pointer_moved(track.cx(), track.bottom() - 6.0);
        a.left_press();
        assert!(a.ui.bars.deadline().is_some(), "held, a repeat waits");
        a.on_window_event(winit::event::WindowEvent::Focused(false));
        assert!(a.ui.bars.held().is_none() && a.ui.bars.deadline().is_none());
        assert!(a.ui.drag.is_none());
        settle(&mut a);
        let held = top(&a);
        a.timers(Instant::now() + Duration::from_secs(5));
        a.left_release();
        settle(&mut a);
        assert_eq!(top(&a), held, "nothing after the focus left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The owner: "the scrollbars in the editable boxes in this mode does not work. not with
    /// mouse wheel, or click. can't drag them." The box shows exactly its block, and the view is
    /// put back at the block's first line every frame, so a bar drawn there (its thumb
    /// measuring the whole document) could never move.
    #[test]
    fn the_open_block_s_box_draws_no_scrollbar_that_cannot_move() {
        let Some((mut a, dir)) = visual_long("visual-box-bar", long_with_a_list()) else {
            return;
        };
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(21));
        }
        pump(&mut a, |a| {
            a.visual_block().is_some() && a.areas.text.w > 0.0
        });
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {
            a.preview_sync();
            a.compose();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.visual_block().is_some(), "a block is open");
        let bars: Vec<_> = a
            .hits
            .iter()
            .flat_map(|v| v.iter())
            .filter(|(h, _)| matches!(h, Hit::ScrollBar(Scroller::Text | Scroller::TextH)))
            .collect();
        assert!(bars.is_empty(), "the box draws {bars:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The page has the text of document `id` and every request about it is answered.
    fn page_shows(a: &App, id: DocId) -> bool {
        a.preview
            .as_ref()
            .is_some_and(|p| p.shown() == Some(id) && p.idle())
    }

    /// A Markdown document: a heading named `name`, then `n` paragraphs of a few words each.
    fn paragraphs(name: &str, n: usize) -> String {
        let mut text = format!("# {name}\n\n");
        text.extend((0..n).map(|i| format!("{name} paragraph {i}, a few words long.\n\n")));
        text
    }

    /// The owner: in visual editing, switching to another tab dropped the window into the text
    /// beside the page, and switching back did not bring the mode back either. The mode is the
    /// window's, not the file's: another Markdown tab is followed.
    #[test]
    fn visual_editing_follows_the_tab_to_another_markdown_document() {
        let viewer = test_viewer();
        let dir = scratch("visual-follow-tab");
        let first = dir.join("a.md");
        let second = dir.join("b.md");
        std::fs::write(&first, paragraphs("A", 90)).unwrap();
        std::fs::write(&second, paragraphs("B", 90)).unwrap();
        let mut a = app();
        open_now(&mut a, &first);
        open_now(&mut a, &second);
        a.viewer_path = Some(viewer);
        a.docs.activate(0);
        a.compose();
        let id_first = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_first));
        assert!(a.visual_on() && a.docs.visual_open);
        let page = a.areas.preview.expect("the page takes the text area");
        assert_eq!(a.areas.text.w, 0.0, "no text view beside it");
        let first_page = pane_pixels(&a);

        // A block of the first document is open when the tab is switched.
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(3));
        }
        pump(&mut a, |a| {
            a.visual_block().is_some_and(|b| b.first == 2) && a.areas.text.w > 0.0
        });
        // `pump` gives up after five seconds without a word: a block that never opened would
        // make "a block of the old document is still open" below hold for nothing.
        assert!(
            a.visual_block().is_some_and(|b| b.first == 2),
            "a block of the first document is open when the tab is switched"
        );

        // The tab switched to was left reading far down its text.
        a.docs.activate(1);
        let id_second = a.docs.active_doc().unwrap().id;
        {
            let r = a.docs.active_ready_mut().unwrap();
            let at = r.buffer.line_range(60).start;
            r.view.sel = mdedit_core::selection::Selection::at(at);
        }
        a.compose();
        pump(&mut a, |a| page_shows(a, id_second));

        assert!(a.visual_on() && a.docs.visual_open, "the mode stays on");
        assert_eq!(a.visual.as_ref().unwrap().doc, id_second);
        assert!(
            a.visual_block().is_none(),
            "a block of the old document is still open"
        );
        assert!(a.preview.as_ref().unwrap().sent_gap().is_none());
        assert_eq!(
            a.areas.preview,
            Some(page),
            "the page still takes the text area"
        );
        assert_eq!(a.areas.text.w, 0.0, "no text view beside it");
        assert!(pane_pixels(&a) != first_page, "the page drew the new text");
        let top = a.preview.as_ref().unwrap().top;
        assert!(
            top > 200.0,
            "the page starts where the tab's text was: {top}"
        );

        // And back: still visual editing, showing the first document.
        a.docs.activate(0);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_first));
        assert!(a.visual_on() && a.docs.visual_open, "the mode stays on");
        assert_eq!(a.visual.as_ref().unwrap().doc, id_first);
        assert_eq!(a.areas.text.w, 0.0, "no text view beside it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 4, F13: a question held for the page (a click, a line asked for) is about the
    /// document it was asked of. On the frame a tab is switched `preview_sync` runs before
    /// `follow_tab` clears it, so it was asked of the new document's text, and a block of that
    /// document opened that nobody asked for. It is dropped instead.
    #[test]
    fn a_question_held_for_the_page_is_not_asked_of_the_tab_switched_to() {
        let viewer = test_viewer();
        let dir = scratch("visual-held-question");
        let first = dir.join("a.md");
        let second = dir.join("b.md");
        std::fs::write(&first, paragraphs("A", 30)).unwrap();
        std::fs::write(&second, paragraphs("B", 30)).unwrap();
        let mut a = app();
        open_now(&mut a, &first);
        open_now(&mut a, &second);
        a.viewer_path = Some(viewer);
        a.docs.activate(0);
        a.compose();
        let id_first = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_first));
        assert!(a.visual_on() && a.visual_block().is_none());
        // The first document's question is held when the tab is switched, before any frame.
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(3));
        }
        a.docs.activate(1);
        let id_second = a.docs.active_doc().unwrap().id;
        pump(&mut a, |a| page_shows(a, id_second));
        // Time for an answer to come in, had a question gone.
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            a.preview_sync();
            a.compose();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(a.visual.as_ref().unwrap().doc, id_second);
        assert!(
            a.visual_block().is_none(),
            "a block of the second document opened: {:?}",
            a.visual_block().map(|b| b.first)
        );
        // The same question asked of the second document itself is answered: the pane is live.
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(3));
        }
        pump(&mut a, |a| a.visual_block().is_some());
        assert_eq!(a.visual_block().map(|b| b.first), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The owner: "browsing the library in the full preview keeps the preview for two or three
    /// files, then falls back to editing". A note opens as a tab still being read; that is not a
    /// file the page cannot show, and the mode must wait for the read.
    #[test]
    fn visual_editing_waits_for_a_note_still_loading() {
        let viewer = test_viewer();
        let dir = scratch("visual-loading-tab");
        let first = dir.join("a.md");
        let second = dir.join("b.md");
        std::fs::write(&first, paragraphs("A", 90)).unwrap();
        std::fs::write(&second, paragraphs("B", 90)).unwrap();
        let mut a = app();
        open_now(&mut a, &first);
        a.viewer_path = Some(viewer);
        a.compose();
        let first_id = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, first_id));
        assert!(a.visual_on() && a.docs.visual_open);
        // A block of the first note is open when the second is opened.
        if let Some(v) = a.visual.as_mut() {
            v.pending = Some(super::super::visual::Ask::Line(3));
        }
        pump(&mut a, |a| {
            a.visual_block().is_some_and(|b| b.first == 2) && a.areas.text.w > 0.0
        });
        // `pump` gives up after five seconds without a word, and a block that never opened
        // would make the assertion below ("the old note's block closes") hold for nothing.
        assert!(
            a.visual_block().is_some_and(|b| b.first == 2),
            "a block of the first note is open before the second is opened"
        );
        // The second note is opened and not yet read.
        let i = a.docs.open(&second);
        let doc = a.docs.active_doc().unwrap();
        assert!(doc.ready().is_none() && doc.is_loading());
        a.visual_sync();
        assert!(
            a.visual_on() && a.docs.visual_open,
            "the mode waits for the read"
        );
        assert!(a.preview.is_some(), "the pane stays");
        assert!(
            a.visual_block().is_none(),
            "the old note's block closes while the new one is read"
        );
        a.docs.load_now(i, None, false);
        a.compose();
        a.visual_sync();
        let id = a.docs.active_doc().unwrap().id;
        assert!(a.visual_on());
        assert_eq!(
            a.visual.as_ref().unwrap().doc,
            id,
            "and follows it once read"
        );
        pump(&mut a, |a| page_shows(a, id));
        assert_eq!(
            a.preview.as_ref().unwrap().shown(),
            Some(id),
            "the page drew the new note"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `.rs` file opened while visual editing is on is still being read, so its language is
    /// unknown: the mode waits, as for a note. Once read, the page cannot show it.
    #[test]
    fn visual_editing_waits_for_a_file_it_will_not_show() {
        let viewer = test_viewer();
        let dir = scratch("visual-loading-other");
        let md = dir.join("a.md");
        let rs = dir.join("b.rs");
        std::fs::write(&md, paragraphs("A", 90)).unwrap();
        std::fs::write(&rs, "fn main() {}\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        let id_md = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_md));
        assert!(a.visual_on() && a.docs.visual_open);

        let i = a.docs.open(&rs);
        let doc = a.docs.active_doc().unwrap();
        assert!(doc.ready().is_none() && doc.is_loading());
        a.visual_sync();
        assert!(
            a.visual_on() && a.docs.visual_open,
            "the mode waits for the read"
        );
        assert!(a.preview.is_some(), "the pane stays");

        a.docs.load_now(i, None, false);
        a.compose();
        a.visual_sync();
        assert!(
            !a.visual_on(),
            "a file the page cannot show ends the mode once read"
        );
        assert!(
            a.preview.is_none() && !a.docs.pane_open,
            "the pane visual editing opened is closed"
        );
        assert!(a.areas.text.w > 0.0, "the text is back");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A note that cannot be read ends the mode once the read fails: waiting is for a read, and
    /// a failure is not one the page can show.
    #[test]
    fn visual_editing_ends_when_the_waiting_note_cannot_be_read() {
        let viewer = test_viewer();
        let dir = scratch("visual-loading-failed");
        let md = dir.join("a.md");
        let gone = dir.join("gone.md");
        std::fs::write(&md, paragraphs("A", 90)).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        let id_md = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_md));
        assert!(a.visual_on() && a.docs.visual_open);

        let i = a.docs.open(&gone);
        let doc = a.docs.active_doc().unwrap();
        assert!(doc.ready().is_none() && doc.is_loading());
        a.visual_sync();
        assert!(
            a.visual_on() && a.docs.visual_open,
            "the mode waits for the read"
        );
        assert!(a.preview.is_some(), "the pane stays");

        a.docs.load_now(i, None, false);
        let doc = a.docs.active_doc().unwrap();
        assert!(
            doc.ready().is_none() && !doc.is_loading(),
            "the read failed"
        );
        a.compose();
        a.visual_sync();
        assert!(!a.visual_on(), "a failed read ends the mode");
        assert!(
            a.preview.is_none() && !a.docs.pane_open,
            "the pane visual editing opened is closed"
        );
        assert!(a.areas.text.w > 0.0, "the text is back");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The owner: switching to a tab the page cannot show must not leave the window in the mode
    /// with no page to edit. It ends the mode, and gives back the pane as it was: one visual
    /// editing opened goes.
    #[test]
    fn a_file_the_page_cannot_show_ends_visual_editing_and_closes_the_pane_it_opened() {
        let viewer = test_viewer();
        let dir = scratch("visual-follow-off");
        let md = dir.join("a.md");
        let rs = dir.join("b.rs");
        std::fs::write(&md, "# Title\n\nSome text.\n").unwrap();
        std::fs::write(&rs, "fn main() {}\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        open_now(&mut a, &rs);
        a.viewer_path = Some(viewer);
        a.docs.activate(0);
        a.compose();
        assert!(a.preview.is_none(), "the pane starts closed");
        let id_md = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        assert!(a.visual_on() && a.docs.visual_open);
        assert!(a.preview.is_some() && a.docs.pane_open);
        pump(&mut a, |a| page_shows(a, id_md));

        a.docs.activate(1);
        a.compose();
        pump(&mut a, |a| !a.visual_on());
        assert!(!a.docs.visual_open, "the mode ended");
        assert!(
            a.preview.is_none() && !a.docs.pane_open,
            "the pane visual editing opened is closed"
        );
        assert!(a.areas.preview.is_none(), "no page");
        assert!(a.areas.text.w > 0.0, "the text is back");

        // Back to the Markdown: the mode is not put on again by itself.
        a.docs.activate(0);
        a.compose();
        a.preview_sync();
        a.compose();
        assert!(!a.visual_on() && !a.docs.visual_open, "off until asked for");
        assert!(
            a.preview.is_none() && !a.docs.pane_open,
            "the pane stays closed"
        );
        assert!(a.areas.text.w > 0.0 && a.areas.preview.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same file, with the pane already open: ending the mode leaves the pane the owner had
    /// open alone.
    #[test]
    fn a_file_the_page_cannot_show_leaves_a_pane_the_owner_had_open() {
        let viewer = test_viewer();
        let dir = scratch("visual-follow-keep");
        let md = dir.join("a.md");
        let rs = dir.join("b.rs");
        std::fs::write(&md, "# Title\n\nSome text.\n").unwrap();
        std::fs::write(&rs, "fn main() {}\n").unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        open_now(&mut a, &rs);
        a.viewer_path = Some(viewer);
        a.docs.activate(0);
        a.command(C::PreviewPane);
        a.compose();
        pump(&mut a, |a| generation(a) > 0);
        assert!(a.preview.is_some() && a.docs.pane_open);

        a.command(C::VisualEdit);
        a.compose();
        assert!(a.visual_on());
        a.docs.activate(1);
        a.compose();
        pump(&mut a, |a| !a.visual_on());
        assert!(!a.visual_on() && !a.docs.visual_open, "the mode ended");
        assert!(
            a.preview.is_some() && a.docs.pane_open,
            "the pane was open before visual editing and stays"
        );
        assert!(a.areas.text.w > 0.0 && a.areas.preview.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Closing the tab visual editing is on follows the tab that takes its place.
    #[test]
    fn visual_editing_follows_a_closed_tab() {
        let viewer = test_viewer();
        let dir = scratch("visual-follow-close");
        let first = dir.join("a.md");
        let second = dir.join("b.md");
        std::fs::write(&first, paragraphs("A", 20)).unwrap();
        std::fs::write(&second, paragraphs("B", 20)).unwrap();
        let mut a = app();
        open_now(&mut a, &first);
        open_now(&mut a, &second);
        a.viewer_path = Some(viewer);
        a.docs.activate(0);
        a.compose();
        let id_first = a.docs.active_doc().unwrap().id;
        let id_second = a.docs.tabs[1].id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_first));

        // The tab the mode is on closes: the next one is shown, and the mode goes with it.
        a.command(C::CloseTab);
        a.compose();
        pump(&mut a, |a| page_shows(a, id_second));
        assert!(
            a.visual_on() && a.docs.visual_open,
            "the mode follows the tab"
        );
        assert_eq!(a.visual.as_ref().unwrap().doc, id_second);
        assert_eq!(a.areas.text.w, 0.0, "the page still takes the text area");
        assert!(a.areas.preview.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Closing the last tab ends the mode, with nothing left half on: the pane visual editing
    /// opened goes and the text area is the window's again.
    #[test]
    fn closing_the_last_tab_ends_visual_editing() {
        let viewer = test_viewer();
        let dir = scratch("visual-follow-last");
        let md = dir.join("a.md");
        std::fs::write(&md, paragraphs("A", 20)).unwrap();
        let mut a = app();
        open_now(&mut a, &md);
        a.viewer_path = Some(viewer);
        a.compose();
        let id = a.docs.active_doc().unwrap().id;
        a.command(C::VisualEdit);
        a.compose();
        pump(&mut a, |a| page_shows(a, id));

        a.command(C::CloseTab);
        a.compose();
        pump(&mut a, |a| !a.visual_on());
        assert!(a.docs.tabs.is_empty());
        assert!(!a.docs.visual_open);
        assert!(
            a.preview.is_none() && !a.docs.pane_open,
            "the pane visual editing opened is closed"
        );
        assert!(a.areas.preview.is_none() && a.areas.text.w > 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
