//! The preview pane: the active Markdown document drawn by the shared renderer, beside the text.
//!
//! Two builds, one pane. By default (cargo feature `embedded-preview`) the drawing loop runs on a
//! thread of mdedit's own, with the shared renderer built in, and formulas and diagrams go to the
//! `mdview-engine` process shipped beside mdedit: the pane is
//! always offered. Built with `--no-default-features`, the page is drawn by mdview itself:
//! `mdview --preview-server` runs without a window and answers over a pipe, and the pane is
//! offered only while mdview is installed. That build is kept to compare the two.
//!
//! The editor sends what changed (the text, the pane's size, the caret's line, a scroll) and
//! keeps a copy of the frame that the answers update. While a request is unanswered, a newer
//! text waits for the answer: the pane never queues more than one behind.

use crate::app::Wake;
use crate::docs::Waker;
use mdedit_highlight::DocId;
use mdshared_ui::gfx::Rect;
#[cfg(not(feature = "embedded-preview"))]
use mdview_preview::wire;
use mdview_preview::wire::{Request, Update};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[cfg(not(feature = "embedded-preview"))]
/// How long the server has to say who it is before an mdview too old for it is stopped.
const HELLO: Duration = Duration::from_secs(3);

/// What the threads behind the pane report.
enum Event {
    Update(Update),
    /// The server ended or could not start; the reason is shown in the pane.
    Ended(String),
}

/// What the pane showed last, to send only what changed.
#[derive(Default, PartialEq, Clone, Debug)]
pub(crate) struct Sent {
    doc: Option<DocId>,
    pub(crate) version: Option<(u64, u64)>,
    view: Option<(u32, u32, u32, bool)>,
    follow: Option<(u32, u32)>,
    /// The editor's top and its last screen ([`crate::view::source_ends`]) the page was last aligned
    /// to.
    align: Option<(f64, f64, f64)>,
    /// The gap last asked for: source lines (from 1) and its height in device pixels.
    gap: Option<(u32, u32, f32)>,
}

/// Which side synced scrolling follows: the one the reader moved last. The other side follows
/// and sends nothing back, so neither can set the other off again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lead {
    /// The editor scrolled (or was typed in, clicked, scrolled with its own wheel): the page
    /// puts the editor's top line at its top.
    #[default]
    Editor,
    /// The wheel turned over the page: the editor puts the page's top line at its top.
    Page,
}

type PageSource = (DocId, (u64, u64));

#[derive(Clone, Copy)]
struct PaintedPage {
    source: PageSource,
    frame: u64,
    area: Rect,
}

/// The source of a click and the number of answers through its release request.
struct PictureClick {
    source: PageSource,
    activate_at: Instant,
    due: u32,
}

/// One open preview pane.
pub struct Pane {
    requests: Sender<Request>,
    events: Receiver<Event>,
    /// The frame as the last update left it: device pixels, `Bitmap` layout.
    pub frame: mdshared_text::bitmap::Bitmap,
    /// Changes with every update applied, for the pane's repaint.
    pub generation: u64,
    /// The page's height and the row at the pane's top (device pixels).
    pub total: f32,
    pub top: f32,
    /// Why the pane shows no page, when it shows none.
    pub ended: Option<String>,
    pub(crate) sent: Sent,
    display_retry_used: bool,
    /// Requests sent and not answered yet.
    pub(crate) waiting: u32,
    /// A newer text is held back until the answer comes.
    pub(crate) held: bool,
    /// When the oldest unanswered request went, for the timings below.
    asked: Option<Instant>,
    /// Timings for `--trace` and the benchmarks: request to pixels, and the server's own work.
    pub last_round_trip: Option<Duration>,
    pub last_server: Option<Duration>,
    /// Every request-to-pixels time and the server's work for each frame, for the benchmarks.
    pub round_trips: Vec<Duration>,
    pub server_times: Vec<Duration>,
    /// When the pane was opened, and when its first page arrived.
    pub opened: Instant,
    pub first_page: Option<Duration>,
    pub kind: &'static str,
    /// Synced scrolling: who leads, and the source line at the page's top (from 1) as the last
    /// update gave it, until the editor has taken it.
    pub lead: Lead,
    /// The selection on the page, its rectangles `[x, y, w, h]` in page pixels, as the last
    /// update that changed it gave them; empty when nothing is selected.
    pub selection: Vec<[f32; 4]>,
    /// The page has the keyboard: a press on it gave it, a press in the text or any key the
    /// page does not use takes it back. Copy and Select all then act on the page.
    pub focused: bool,
    /// The answer to the last [`copy`](Self::copy), until the editor has taken it.
    copied: Option<mdview_preview::Copied>,
    /// A task box clicked on the page, until the editor has taken it: the document and version
    /// of the text it is about, the byte of its mark, and whether the click checks it.
    task: Option<(DocId, (u64, u64), usize, bool)>,
    /// Single presses in request order, with the answer count through each press.
    task_presses: VecDeque<(u32, PageSource)>,
    /// The cursor for the place the pointer last rested on, as the page last answered.
    pub pointer: mdview_preview::Pointer,
    /// A place to ask the cursor for once nothing is awaited (only the latest is kept).
    hover_due: Option<(f32, f32)>,
    /// A row to scroll the page to (device pixels) once nothing is awaited, as a scrollbar's
    /// thumb moves faster than the page answers (only the latest is kept).
    scroll_due: Option<f32>,
    page_line: Option<f32>,
    /// Visual editing: the page row where the room for the open block starts, as the last
    /// update gave it, and the answer to the last [`block_at`](Self::block_at) until taken.
    pub gap_y: Option<f32>,
    /// Answers still due before the last gap request has been taken: a `gap_y` in an update
    /// before that is about the gap before it.
    gap_due: u32,
    block: Option<Option<mdview_preview::wire::BlockLines>>,
    /// A press eligible to open a picture and the click awaiting its server batch.
    picture_press: Option<(PageSource, Instant)>,
    picture_click: Option<PictureClick>,
    picture: Option<(PageSource, Instant, mdview_preview::Picture)>,
    /// Answers through the most recent Text request, and the document that supplied each
    /// stage of the frame's pixels. Only a presented frame can supply picture input.
    text_due: u32,
    geometry_due: u32,
    frame_source: Option<PageSource>,
    frame_serial: u64,
    painted_page: Option<PaintedPage>,
    presented_page: Option<PaintedPage>,
    /// Another document has taken the page: a block answer still to come is about the old text,
    /// and is dropped until the page is asked about the new one.
    block_stale: bool,
}

/// The pane needs no mdview: this build draws it itself.
pub const STANDALONE: bool = cfg!(feature = "embedded-preview");

/// The mdview installed, if any.
pub fn viewer() -> Option<PathBuf> {
    use mdshared_app::sister::Env;
    viewer_in(
        &Env::current(crate::link::VIEWER),
        cfg!(target_os = "linux"),
    )
}

fn viewer_in(env: &mdshared_app::sister::Env, shared_prefix: bool) -> Option<PathBuf> {
    use mdshared_app::sister::{Env, find_in};

    let name = crate::link::VIEWER;
    if shared_prefix {
        // First honour the toolkit's explicit override, without performing any other lookup.
        if let Some(path) = find_in(
            name,
            &Env {
                over: env.over.clone(),
                ..Env::default()
            },
        ) {
            return Some(path);
        }
        // Linux current_exe gives the real executable, not the bin/mdedit launcher symlink.
        if let Some(prefix) = env.exe.as_deref().and_then(editor_prefix)
            && let Some(path) = [prefix.join("lib/mdview"), prefix.join("bin")]
                .into_iter()
                .find_map(|dir| {
                    find_in(
                        name,
                        &Env {
                            exe: Some(dir.join("mdedit")),
                            ..Env::default()
                        },
                    )
                })
        {
            return Some(path);
        }
    }
    find_in(name, env)
}

fn editor_prefix(exe: &Path) -> Option<&Path> {
    if !exe.is_absolute() || !exe.ends_with("mdedit") {
        return None;
    }
    let dir = exe.parent()?;
    if dir.ends_with("bin") {
        return dir.parent();
    }
    let lib = dir.parent()?;
    if dir.ends_with("mdedit") && lib.ends_with("lib") {
        lib.parent()
    } else {
        None
    }
}

/// The sole packaged engine path; the renderer checks it when it needs the engine.
fn packaged_engine(exe: Option<&Path>) -> Option<PathBuf> {
    let dir = exe.filter(|p| p.is_absolute())?.parent()?;
    Some(dir.join(format!("mdview-engine{}", std::env::consts::EXE_SUFFIX)))
}

/// Never leave engine discovery to an external viewer, which may have older lookup rules.
#[cfg(any(not(feature = "embedded-preview"), test))]
fn external_engine(exe: Option<&Path>, override_path: Option<PathBuf>) -> Option<PathBuf> {
    let path = match override_path {
        Some(path) => path,
        None => packaged_engine(exe)?,
    };
    (path.is_absolute() && path.is_file()).then_some(path)
}

#[cfg(any(not(feature = "embedded-preview"), test))]
fn external_server(viewer: &Path, engine: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(viewer);
    command.arg("--preview-server").env("MDV_ENGINE", engine);
    command
}

#[cfg(test)]
pub(crate) fn test_viewer() -> Option<PathBuf> {
    #[cfg(feature = "embedded-preview")]
    return None;
    #[cfg(not(feature = "embedded-preview"))]
    {
        let path = PathBuf::from(std::env::var_os("MDEDIT_TEST_MDVIEW").expect(
            "external preview tests require MDEDIT_TEST_MDVIEW to name an absolute viewer executable",
        ));
        if !path.is_absolute() {
            panic!(
                "{}",
                invalid_test_viewer(&path, "expected an absolute path", verbose_test_viewer())
            );
        }
        if !path.is_file() {
            panic!(
                "{}",
                invalid_test_viewer(&path, "expected a file", verbose_test_viewer())
            );
        }
        Some(path)
    }
}

#[cfg(all(test, not(feature = "embedded-preview")))]
fn verbose_test_viewer() -> bool {
    std::env::var_os("MDEDIT_TEST_VERBOSE").is_some_and(|v| v == "1")
}

#[cfg(test)]
fn invalid_test_viewer(path: &Path, reason: &str, verbose: bool) -> String {
    let message = format!("invalid MDEDIT_TEST_MDVIEW: {reason}");
    if verbose {
        format!("{message} ({})", path.display())
    } else {
        message
    }
}

impl Pane {
    /// Opens a pane drawn by `viewer` (the renderer build) or on a thread of this process (the
    /// embedded build). `wake` is called whenever an answer is waiting.
    pub fn open(viewer: Option<&Path>, wake: Waker) -> Pane {
        let (requests, rx) = mpsc::channel::<Request>();
        let (tx, events) = mpsc::channel::<Event>();
        let opened = Instant::now();
        let kind = start(viewer, rx, tx, wake);
        Self::with_channels(requests, events, kind, opened)
    }

    fn with_channels(
        requests: Sender<Request>,
        events: Receiver<Event>,
        kind: &'static str,
        opened: Instant,
    ) -> Self {
        let mut pane = Pane {
            requests,
            events,
            frame: mdshared_text::bitmap::Bitmap::new(1, 1),
            generation: 0,
            total: 0.0,
            top: 0.0,
            ended: None,
            sent: Sent::default(),
            display_retry_used: false,
            waiting: 0,
            held: false,
            asked: None,
            last_round_trip: None,
            last_server: None,
            round_trips: Vec::new(),
            server_times: Vec::new(),
            opened,
            first_page: None,
            kind,
            lead: Lead::Editor,
            page_line: None,
            selection: Vec::new(),
            focused: false,
            copied: None,
            task: None,
            task_presses: VecDeque::new(),
            pointer: mdview_preview::Pointer::Arrow,
            hover_due: None,
            scroll_due: None,
            gap_y: None,
            gap_due: 0,
            block: None,
            picture_press: None,
            picture_click: None,
            picture: None,
            text_due: 0,
            geometry_due: 0,
            frame_source: None,
            frame_serial: 0,
            painted_page: None,
            presented_page: None,
            block_stale: false,
        };
        // A picture in a list item is drawn at most 400 px wide, and a click on a picture gives
        // it whole (D-345). A viewer too old to know the request reads past it.
        pane.send(Request::Pictures {
            cap: true,
            open: true,
        });
        pane
    }

    fn send(&mut self, req: Request) {
        let geometry = matches!(
            req,
            Request::Text { .. }
                | Request::View { .. }
                | Request::Scroll { .. }
                | Request::Follow { .. }
                | Request::Align { .. }
                | Request::Gap { .. }
        );
        if self.requests.send(req).is_ok() {
            self.waiting += 1;
            if geometry {
                self.geometry_due = self.waiting;
            }
            self.asked.get_or_insert_with(Instant::now);
        }
    }

    /// Sends the pane's size and theme when they changed. `width`, `height` in device pixels.
    pub fn set_view(&mut self, width: u32, height: u32, scale: f32, dark: bool) {
        let v = (width.max(1), height.max(1), scale.to_bits(), dark);
        if self.sent.view != Some(v) {
            self.sent.view = Some(v);
            self.display_retry_used = false;
            self.send(Request::View {
                width: v.0,
                height: v.1,
                scale,
                dark,
            });
        }
    }

    /// Sends the document's text when it is another document or another version of it, unless
    /// an answer is still awaited (then it goes with the answer). `text` is called only to send.
    pub fn set_text(
        &mut self,
        doc: DocId,
        version: (u64, u64),
        base_dir: Option<PathBuf>,
        text: impl FnOnce() -> String,
    ) {
        if self.sent.doc == Some(doc) && self.sent.version == Some(version) {
            self.held = false;
            return;
        }
        self.cancel_picture();
        if self.waiting > 0 && self.sent.doc == Some(doc) {
            self.held = true;
            return;
        }
        self.held = false;
        if self.sent.doc != Some(doc) {
            // Another document starts at its caret and its top, not where the last one was.
            self.sent.follow = None;
            self.sent.align = None;
            self.lead = Lead::Editor;
            self.selection.clear();
            // A block answer still to come is about the old text.
            self.block = None;
            self.block_stale = true;
        }
        self.sent.doc = Some(doc);
        self.sent.version = Some(version);
        self.display_retry_used = false;
        self.send(Request::Text {
            text: text(),
            base_dir,
        });
        self.text_due = self.waiting;
    }

    pub fn frame_painted(&mut self, area: Option<Rect>) {
        self.painted_page = self
            .frame_source
            .zip(area)
            .map(|(source, area)| PaintedPage {
                source,
                frame: self.frame_serial,
                area,
            });
    }

    pub fn frame_presented(&mut self) {
        self.presented_page = self.painted_page;
    }

    fn press_source(&self, area: Rect) -> Option<PageSource> {
        let page = self.presented_page?;
        (self.ended.is_none()
            && self.geometry_due == 0
            && self.scroll_due.is_none()
            && page.frame == self.frame_serial
            && page.area == area
            && Some(page.source) == self.sent.doc.zip(self.sent.version))
        .then_some(page.source)
    }

    pub fn can_press(&self, area: Rect) -> bool {
        self.press_source(area).is_some()
    }

    /// The document whose text the page has, as last sent.
    pub fn shown(&self) -> Option<DocId> {
        self.sent.doc
    }

    pub fn has_frame_for(&self, doc: DocId) -> bool {
        self.frame.width > 1 && self.frame_source.is_some_and(|(id, _)| id == doc)
    }

    /// Sends the caret's line (from 1) and byte column (from 0) when it moved.
    pub fn follow(&mut self, line: u32, column: u32) {
        if self.sent.follow != Some((line, column)) {
            self.sent.follow = Some((line, column));
            self.send(Request::Follow { line, column });
        }
    }

    /// Scrolls the page `by` device pixels; the page leads synced scrolling from here.
    pub fn scroll(&mut self, by: f32) {
        if by != 0.0 {
            self.cancel_picture();
            self.lead = Lead::Page;
            self.send(Request::Scroll { by });
        }
    }

    /// Scrolls the page to the row `top` (device pixels), at once when nothing is awaited, else
    /// once the answers are in, so a thumb dragged fast does not queue requests that each
    /// measure from a row the page has not reached yet.
    pub fn scroll_to(&mut self, top: f32) {
        self.cancel_picture();
        if self.waiting == 0 {
            self.scroll_due = None;
            self.scroll(top - self.top);
        } else {
            self.scroll_due = Some(top);
        }
    }

    /// What a scrollbar on the page measures, in logical px at `scale`: the page's height, the
    /// pane's, and the row at the pane's top.
    pub fn extent(&self, scale: f32) -> (f32, f32, f32) {
        (
            self.total / scale,
            self.frame.height as f32 / scale,
            self.top / scale,
        )
    }

    /// The reader turned to the editor (a key, a click, its own wheel): it leads again, and the
    /// page is aligned to it at the next sync.
    pub fn editor_leads(&mut self) {
        if self.lead != Lead::Editor {
            self.lead = Lead::Editor;
            self.sent.align = None;
        }
    }

    /// While the editor leads: sends its top and its last screen of scrolling (source lines
    /// from 0, fractional; [`crate::view::source_ends`]) when they moved.
    pub fn align(&mut self, top: f64, (tail, end): (f64, f64)) {
        let now = (top, tail, end);
        let moved = |a: (f64, f64, f64)| {
            (a.0 - now.0).abs() > 1e-3 || (a.1 - now.1).abs() > 1e-3 || (a.2 - now.2).abs() > 1e-3
        };
        if self.lead == Lead::Editor && self.sent.align.is_none_or(moved) {
            self.sent.align = Some(now);
            self.send(Request::Align {
                line: (top + 1.0) as f32,
                tail: (tail + 1.0) as f32,
                end: (end + 1.0) as f32,
            });
        }
    }

    /// The main button went down on the page at `x, y` (device pixels from the page's top
    /// left): the page takes the keyboard and a selection starts there.
    pub fn press(&mut self, area: Rect, x: f32, y: f32, clicks: u32) -> bool {
        self.cancel_picture();
        let Some(source) = self.press_source(area) else {
            return false;
        };
        if clicks == 1 {
            self.picture_press = Some((
                source,
                Instant::now() + crate::platform::double_click_time(),
            ));
        }
        self.focused = true;
        self.send(Request::Press { x, y, clicks });
        if clicks == 1 {
            self.task_presses.push_back((self.waiting, source));
        }
        true
    }

    /// The pointer moved with the button down.
    pub fn drag(&mut self, x: f32, y: f32) {
        self.send(Request::Drag { x, y });
    }

    /// The page takes the keyboard and keeps its selection (a right-click on it).
    pub fn focus(&mut self) {
        self.focused = true;
    }

    pub fn release(&mut self) {
        self.send(Request::Release);
        if let Some((source, activate_at)) = self.picture_press.take() {
            self.picture_click = Some(PictureClick {
                source,
                activate_at,
                due: self.waiting,
            });
        }
    }

    /// Forgets a cancelled or superseded gesture on both sides. Disabling opening clears a
    /// picture already produced within a batch, before any later release can be mistaken for it.
    pub fn cancel_picture(&mut self) {
        let pressed = self.picture_press.take().is_some();
        let waiting = self.picture_click.take().is_some();
        self.picture = None;
        if pressed || waiting {
            self.send(Request::Pictures {
                cap: true,
                open: false,
            });
            self.send(Request::Pictures {
                cap: true,
                open: true,
            });
        }
    }

    pub fn select_all(&mut self) {
        self.send(Request::SelectAll);
    }

    /// The page gives the keyboard back, its selection cleared.
    pub fn blur(&mut self) {
        if self.focused {
            self.cancel_picture();
            self.focused = false;
            self.send(Request::Unselect);
        }
    }

    /// Asks for the selection's text; [`take_copied`](Self::take_copied) has it once answered.
    pub fn copy(&mut self) {
        self.send(Request::Copy);
    }

    pub fn take_copied(&mut self) -> Option<mdview_preview::Copied> {
        self.copied.take()
    }

    /// The pointer rests at `x, y` (device pixels from the page's top left): asks the page for
    /// the cursor there, at once when nothing is awaited, else once the answers are in, so a
    /// moving pointer does not queue requests. [`pointer`](Self::pointer) has the answer.
    pub fn hover(&mut self, x: f32, y: f32) {
        if self.waiting == 0 {
            self.hover_due = None;
            self.send(Request::Hover { x, y });
        } else {
            self.hover_due = Some((x, y));
        }
    }

    /// Visual editing: asks which top-level block is at `x, y` (device pixels from the page's
    /// top left); [`take_block`](Self::take_block) has the answer.
    pub fn block_at(&mut self, x: f32, y: f32) {
        self.block_stale = false;
        self.send(Request::BlockAt { x, y });
    }

    /// Visual editing: asks which top-level block holds source line `line` (from 1).
    pub fn block_of_line(&mut self, line: u32) {
        self.block_stale = false;
        self.send(Request::BlockOfLine { line });
    }

    /// The answer to [`block_at`](Self::block_at) or [`block_of_line`](Self::block_of_line):
    /// `Some(None)` when no block is there.
    pub fn take_block(&mut self) -> Option<Option<mdview_preview::wire::BlockLines>> {
        self.block.take()
    }

    /// Visual editing: leaves source lines `first` to `last` (from 1) out of the page with
    /// room `height` device pixels tall, or puts them back with `None`. Sent when it changed.
    pub fn set_gap(&mut self, gap: Option<(u32, u32, f32)>) {
        if self.sent.gap != gap {
            self.sent.gap = gap;
            if gap.is_none() {
                self.gap_y = None;
            }
            self.send(Request::Gap { gap });
            self.gap_due = self.waiting;
        }
    }

    /// Visual editing: the page forgets the caret line it followed, so a new text or size
    /// leaves it where the reader scrolled it. Following starts again with the next line sent.
    pub fn unfollow(&mut self) {
        self.sent.follow = None;
        self.send(Request::Unfollow);
    }

    /// The gap last asked for: its source lines (from 1) and height (device pixels).
    pub fn sent_gap(&self) -> Option<((u32, u32), f32)> {
        self.sent.gap.map(|(a, b, h)| ((a, b), h))
    }

    /// Nothing is awaited from the page, and no cursor question is held back.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.waiting == 0 && self.hover_due.is_none() && self.scroll_due.is_none()
    }

    /// The task box clicked on the page: the document and version of the text it is about, the
    /// byte offset of its mark, and whether the click checks it.
    pub fn take_task(&mut self) -> Option<(DocId, (u64, u64), usize, bool)> {
        self.task.take()
    }

    /// The picture a single click on the page opened, once the second press would be separate.
    pub fn take_picture(&mut self, now: Instant) -> Option<(PageSource, mdview_preview::Picture)> {
        if self.picture_deadline().is_none_or(|at| now < at) {
            return None;
        }
        self.picture
            .take()
            .map(|(source, _, picture)| (source, picture))
    }

    pub fn picture_deadline(&self) -> Option<Instant> {
        self.picture.as_ref().map(|(_, at, _)| *at)
    }

    /// Whether a release still awaits either a server answer or the single-click deadline.
    pub fn picture_pending(&self) -> bool {
        self.picture_click.is_some() || self.picture.is_some()
    }

    #[cfg(test)]
    pub fn picture_buffered(&self) -> bool {
        self.picture.is_some()
    }

    /// While the page leads: the source line at its top (from 0, fractional) from an update the
    /// editor has not followed yet.
    pub fn take_page_top(&mut self) -> Option<f64> {
        let line = self.page_line.take()?;
        (self.lead == Lead::Page).then_some(line as f64 - 1.0)
    }

    /// Takes the answers in. True when the frame changed or the pane ended.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Update(mut u) => {
                    self.waiting = self.waiting.saturating_sub(u.answers);
                    self.gap_due = self.gap_due.saturating_sub(u.answers);
                    self.text_due = self.text_due.saturating_sub(u.answers);
                    self.geometry_due = self.geometry_due.saturating_sub(u.answers);
                    if self.text_due == 0
                        && let Some(rects) = u.selection.take()
                    {
                        self.selection = rects;
                        // The pane is painted again by its generation.
                        self.generation += 1;
                        changed = true;
                    }
                    if let Some(c) = u.copied.take() {
                        self.copied = Some(c);
                        changed = true;
                    }
                    // About the last text sent: the server took every request in order.
                    if let Some(p) = u.pointer.take()
                        && p != self.pointer
                    {
                        self.pointer = p;
                        changed = true;
                    }
                    // A batch contains at most one task reply and carries no request ID.
                    // Several single presses make the reply ambiguous, so let none of them edit.
                    let task_count = self
                        .task_presses
                        .iter()
                        .take_while(|(due, _)| *due <= u.answers)
                        .count();
                    if task_count == 1
                        && let Some((at, checked)) = u.task.take()
                        && let Some(&(_, (doc, version))) = self.task_presses.front()
                    {
                        self.task = Some((doc, version, at as usize, checked));
                        changed = true;
                    }
                    self.task_presses.drain(..task_count);
                    for (due, _) in &mut self.task_presses {
                        *due -= u.answers;
                    }
                    if self.waiting == 0
                        && let Some(at) = self.asked.take()
                    {
                        self.last_round_trip = Some(at.elapsed());
                        self.round_trips.push(at.elapsed());
                    }
                    if let Some(click) = self.picture_click.as_mut() {
                        click.due = click.due.saturating_sub(u.answers);
                        if click.due == 0 {
                            let (source, activate_at) = (click.source, click.activate_at);
                            self.picture_click = None;
                            if let Some(picture) = u.picture.take().filter(|p| p.is_whole()) {
                                self.picture = Some((source, activate_at, picture));
                                changed = true;
                            }
                        }
                    }
                    if let Some(b) = u.block.take()
                        && !self.block_stale
                    {
                        self.block = Some(b);
                        changed = true;
                    }
                    if self.sent.gap.is_some() && self.gap_due == 0 && u.gap_y != self.gap_y {
                        self.gap_y = u.gap_y;
                        changed = true;
                    }
                    self.last_server = Some(Duration::from_micros(u.micros as u64));
                    if u.is_ack() {
                        continue;
                    }
                    self.server_times
                        .push(Duration::from_micros(u.micros as u64));
                    let (top, total, line) = (u.top, u.total, u.page_line());
                    let mut size = (self.frame.width, self.frame.height);
                    let applied = u.apply_owned(&mut self.frame.pixels, &mut size);
                    if applied && size.0 != 0 && size.1 != 0 {
                        self.display_retry_used = false;
                        self.first_page.get_or_insert_with(|| self.opened.elapsed());
                        (self.frame.width, self.frame.height) = size;
                        self.frame_source = (self.text_due == 0)
                            .then(|| self.sent.doc.zip(self.sent.version))
                            .flatten();
                        self.top = top;
                        self.total = total;
                        self.page_line = line;
                    } else {
                        self.frame.pixels.clear();
                        (self.frame.width, self.frame.height) = (0, 0);
                        self.frame_source = None;
                        self.painted_page = None;
                        self.presented_page = None;
                        self.page_line = None;
                        self.hover_due = None;
                        self.scroll_due = None;
                        self.task_presses.clear();
                        self.cancel_picture();
                        self.top = 0.0;
                        self.total = 0.0;
                        if !applied
                            && !self.display_retry_used
                            && let Some((width, height, scale, dark)) = self.sent.view
                        {
                            self.display_retry_used = true;
                            self.send(Request::View {
                                width,
                                height,
                                scale: f32::from_bits(scale),
                                dark,
                            });
                        }
                    }
                    self.frame_serial = self.frame_serial.wrapping_add(1);
                    self.generation += 1;
                    changed = true;
                }
                Event::Ended(why) => {
                    self.ended = Some(why);
                    self.task_presses.clear();
                    self.cancel_picture();
                    self.waiting = 0;
                    self.generation += 1;
                    changed = true;
                }
            }
        }
        if self.waiting == 0
            && self.ended.is_none()
            && let Some((x, y)) = self.hover_due.take()
        {
            self.send(Request::Hover { x, y });
        }
        if self.waiting == 0
            && self.ended.is_none()
            && let Some(top) = self.scroll_due.take()
        {
            self.scroll(top - self.top);
        }
        changed
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Quit);
    }
}

/// The embedded build: the loop runs on a thread here; formulas and diagrams go to the engine
/// installed beside mdedit. An explicit `MDV_ENGINE` is validated by the renderer.
#[cfg(feature = "embedded-preview")]
fn start(
    _viewer: Option<&Path>,
    rx: Receiver<Request>,
    tx: Sender<Event>,
    wake: Waker,
) -> &'static str {
    if std::env::var_os("MDV_ENGINE").is_none()
        && let Some(engine) = packaged_engine(std::env::current_exe().ok().as_deref())
    {
        mdview_render::set_engine_path(engine);
    }
    let (tx2, wake2) = (tx.clone(), wake.clone());
    let spawned = std::thread::Builder::new()
        .name("preview".into())
        .spawn(move || {
            mdview_preview::serve(rx, |u| {
                let ok = tx.send(Event::Update(u)).is_ok();
                wake(Wake::Preview);
                ok
            });
        });
    if let Err(e) = spawned {
        let _ = tx2.send(Event::Ended(format!("The preview could not start: {e}")));
        wake2(Wake::Preview);
    }
    "embedded"
}

/// The renderer build: `mdview --preview-server`, a writer thread for its input and a reader
/// thread for its answers.
#[cfg(not(feature = "embedded-preview"))]
fn start(
    viewer: Option<&Path>,
    rx: Receiver<Request>,
    tx: Sender<Event>,
    wake: Waker,
) -> &'static str {
    use std::io::{BufReader, BufWriter};
    use std::process::Stdio;
    let ended = |tx: &Sender<Event>, wake: &Waker, why: String| {
        let _ = tx.send(Event::Ended(why));
        wake(Wake::Preview);
    };
    let Some(viewer) = viewer else {
        let _ = tx.send(Event::Ended("mdview is not installed.".into()));
        wake(Wake::Preview);
        return "mdview";
    };
    let exe = std::env::current_exe().ok();
    let Some(engine) = external_engine(
        exe.as_deref(),
        std::env::var_os("MDV_ENGINE").map(PathBuf::from),
    ) else {
        ended(
            &tx,
            &wake,
            "No preview engine beside mdedit, or MDV_ENGINE is not an absolute file.".into(),
        );
        return "mdview";
    };
    let child = external_server(viewer, &engine)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            ended(&tx, &wake, format!("mdview could not be started: {e}"));
            return "mdview";
        }
    };
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        ended(&tx, &wake, "mdview could not be started".into());
        return "mdview";
    };
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));
    // The writer: requests in order, then Quit closes the input and the server ends.
    std::thread::Builder::new()
        .name("preview-in".into())
        .spawn(move || {
            let mut out = BufWriter::with_capacity(1 << 16, stdin);
            if wire::advertise_full_frames(&mut out).is_err() {
                return;
            }
            while let Ok(req) = rx.recv() {
                let quit = req == Request::Quit;
                if wire::write_request(&mut out, &req).is_err() || quit {
                    break;
                }
            }
        })
        .ok();
    // The reader: the greeting within HELLO, or the mdview is too old and is stopped.
    let (hello_tx, hello_rx) = mpsc::channel::<bool>();
    let watch = child.clone();
    let (tx2, wake2) = (tx.clone(), wake.clone());
    std::thread::Builder::new()
        .name("preview-wait".into())
        .spawn(move || {
            if hello_rx.recv_timeout(HELLO) != Ok(true) {
                if let Ok(mut c) = watch.lock() {
                    let _ = c.kill();
                }
                let _ = tx2.send(Event::Ended(
                    "This mdview cannot draw a preview here. Update mdview.".into(),
                ));
                wake2(Wake::Preview);
            }
        })
        .ok();
    std::thread::Builder::new()
        .name("preview-out".into())
        .spawn(move || {
            let mut input = BufReader::with_capacity(1 << 20, stdout);
            let ok = wire::read_magic(&mut input);
            let _ = hello_tx.send(ok);
            if !ok {
                return;
            }
            loop {
                match wire::read_update(&mut input) {
                    Ok(Some(u)) => {
                        if tx.send(Event::Update(u)).is_err() {
                            break;
                        }
                        wake(Wake::Preview);
                    }
                    Ok(None) | Err(_) => {
                        ended(&tx, &wake, "mdview's preview stopped.".into());
                        break;
                    }
                }
            }
            if let Ok(mut c) = child.lock() {
                let _ = c.wait();
            }
        })
        .ok();
    "mdview"
}

/// Draws the pane: the line that parts it from the text, then the page, or why there is none.
/// The page's shared scrollbar is active while hovered or dragged and absent when it fits.
pub fn draw(
    c: &mut crate::chrome::Ctx,
    pane: Option<&Pane>,
    docs: &crate::docs::Docs,
    rect: Rect,
    bar_active: bool,
) -> bool {
    use mdshared_ui::gfx::Face;
    let pal = c.pal;
    c.p.fill(rect, pal.page);
    let px = c.p.px();
    c.p.fill(Rect::new(rect.x, rect.y, px, rect.h), pal.line);
    let Some(pane) = pane else {
        return false;
    };
    let active = docs.active_doc().filter(|doc| crate::app::previewable(doc));
    let note = |c: &mut crate::chrome::Ctx, text: &str| {
        let r = Rect::new(rect.x + 16.0, rect.y + 16.0, rect.w - 32.0, 24.0);
        c.p.text(Face::Ui, 13.0, r.x, r.cy(), text, pal.muted, r.w);
    };
    if let Some(why) = &pane.ended {
        note(c, why);
        return false;
    }
    let Some(doc) = active else {
        note(c, "No preview: this is not a Markdown document.");
        return false;
    };
    if !pane.has_frame_for(doc.id) {
        return false;
    }
    let (x0, y0, x1, y1) = c.p.dev_rect(rect);
    let h = pane.frame.height as i32;
    c.p.blit(&pane.frame, 0, h, x0 + 1, y0);
    // The selection over the page, as mdview blends it.
    let alpha = if pal.dark { 0.42 } else { 0.30 };
    let color = pal.selection;
    for &[x, y, w, h] in &pane.selection {
        let left = x0 + 1 + x.round() as i32;
        let top = y0 + (y - pane.top).round() as i32;
        let (a, b) = (left.max(x0 + 1), (left + w.round() as i32).min(x1));
        let (t, u) = (top.max(y0), (top + h.round() as i32).min(y1));
        if a < b && t < u {
            c.p.fill_dev(a, t, b, u, color, alpha);
        }
    }
    let (content, view, top) = pane.extent(1.0 / px);
    if let Some((track, thumb)) = mdshared_ui::scroll::scrollbar(rect, content, view, top) {
        mdshared_ui::scroll::draw_scrollbar(c.p, pal, track, thumb, bar_active);
        c.hit(crate::ui::Hit::ScrollBar(crate::ui::Scroller::Page), track);
    }
    true
}

/// A test owns the batch boundaries and decides when an answer reaches the editor.
#[cfg(all(test, feature = "embedded-preview"))]
pub(super) struct PreviewBatches {
    server: mdview_preview::Server,
    requests: Receiver<Request>,
    replies: Sender<Event>,
}

#[cfg(all(test, feature = "embedded-preview"))]
impl PreviewBatches {
    pub(super) fn new() -> (Pane, Self) {
        let (send, requests) = mpsc::channel();
        let (replies, receive) = mpsc::channel();
        (
            Pane::with_channels(send, receive, "test", Instant::now()),
            Self {
                server: mdview_preview::Server::new(),
                requests,
                replies,
            },
        )
    }

    pub(super) fn build_reply(&mut self) -> Option<Update> {
        let mut answers = 0;
        for request in self.requests.try_iter() {
            assert!(self.server.apply(request));
            answers += 1;
        }
        if answers == 0 {
            return None;
        }
        let drawn = self.server.frame();
        let (selection, copied) = self.server.selection_answer(drawn.is_some());
        Some(Update {
            answers,
            selection,
            copied,
            task: self.server.take_task(),
            pointer: self.server.take_pointer(),
            block: self.server.take_block(),
            gap_y: self.server.gap_y(),
            picture: self.server.take_picture(),
            ..drawn.unwrap_or_else(|| Update::ack(answers))
        })
    }

    pub(super) fn deliver(&self, update: Update) {
        self.replies.send(Event::Update(update)).unwrap();
    }

    pub(super) fn answer(&mut self) -> bool {
        let Some(update) = self.build_reply() else {
            return false;
        };
        self.deliver(update);
        true
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;

    #[test]
    fn viewer_is_found_in_the_shared_prefix_off_path() {
        use mdshared_app::sister::{Env, find_in};

        let root =
            std::env::temp_dir().join(format!("mdedit-viewer-prefix-{}", std::process::id()));
        let name = format!("mdview{}", std::env::consts::EXE_SUFFIX);
        let private = root.join("lib/mdview").join(&name);
        let public = root.join("bin").join(&name);
        let override_exe = root.join(&name);
        for path in [&private, &public, &override_exe] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"app discovery fixture; never executed").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let real = root.join("lib/mdedit/mdedit");
        let mut env = Env {
            exe: Some(real.clone()),
            path: Some(root.join("elsewhere").into_os_string()),
            ..Env::default()
        };
        assert_eq!(find_in(crate::link::VIEWER, &env), None);
        assert_eq!(viewer_in(&env, true), Some(private.clone()));
        assert_eq!(viewer_in(&env, false), None);
        for viewer in [&private, &public] {
            std::fs::write(packaged_engine(Some(viewer)).unwrap(), b"not an engine").unwrap();
        }
        assert_eq!(external_engine(Some(&real), None), None);
        env.over = Some(override_exe.clone().into_os_string());
        assert_eq!(viewer_in(&env, true), Some(override_exe));
        env.over = Some(root.join("missing-viewer").into_os_string());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(viewer_in(&env, true), Some(public.clone()));
            std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        env.exe = Some(root.join("bin/mdedit"));
        assert_eq!(viewer_in(&env, true), Some(private.clone()));
        std::fs::remove_file(private).unwrap();
        env.exe = Some(real);
        assert_eq!(viewer_in(&env, true), Some(public));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_viewer_diagnostic_hides_its_path_unless_verbose() {
        let path = Path::new("private-viewer.exe");
        let reason = "expected an absolute path";
        let quiet = invalid_test_viewer(path, reason, false);
        assert_eq!(
            quiet,
            "invalid MDEDIT_TEST_MDVIEW: expected an absolute path"
        );
        assert!(invalid_test_viewer(path, reason, true).contains("private-viewer.exe"));
    }

    #[test]
    fn the_packaged_engine_is_only_looked_for_beside_the_exe() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("install/bin");
        assert_eq!(
            packaged_engine(Some(&dir.join("mdedit"))),
            Some(dir.join(format!("mdview-engine{}", std::env::consts::EXE_SUFFIX)))
        );
        assert_eq!(packaged_engine(Some(Path::new("bin/mdedit"))), None);
        assert_eq!(packaged_engine(None), None);
    }

    #[test]
    fn external_engine_rejects_missing_sibling_and_invalid_overrides() {
        let root =
            std::env::temp_dir().join(format!("mdedit-preview-engine-{}", std::process::id()));
        let dir = root.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("mdedit");
        let engine = packaged_engine(Some(&exe)).unwrap();
        let parent_engine = root.join(engine.file_name().unwrap());
        std::fs::write(&parent_engine, []).unwrap();
        assert_eq!(external_engine(Some(&exe), None), None);
        std::fs::write(&engine, []).unwrap();
        assert_eq!(external_engine(Some(&exe), None), Some(engine.clone()));
        let relative = PathBuf::from("Cargo.toml");
        assert!(relative.is_file());
        assert_eq!(external_engine(Some(&exe), Some(relative)), None);
        assert_eq!(external_engine(Some(&exe), Some(dir.join("missing"))), None);
        assert_eq!(
            external_engine(Some(&exe), Some(parent_engine.clone())),
            Some(parent_engine)
        );
        let command = external_server(&dir.join("mdview"), &engine);
        assert!(
            command
                .get_envs()
                .any(|(key, value)| { key == "MDV_ENGINE" && value == Some(engine.as_os_str()) })
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_preview_moves_pixels_and_retries_one_failed_frame() {
        let (requests, sent) = mpsc::channel();
        let (send, events) = mpsc::channel();
        let mut pane = Pane::with_channels(requests, events, "test", Instant::now());
        pane.set_view(2, 2, 1.0, false);
        pane.set_text(1, (1, 1), None, || "sample".into());
        let _ = sent.try_iter().count();
        let pixels = vec![127; 16];
        let allocation = pixels.as_ptr();
        send.send(Event::Update(Update {
            width: 2,
            height: 2,
            pixels,
            answers: 3,
            line: 2.0,
            ..Default::default()
        }))
        .unwrap();
        assert!(pane.poll());
        assert_eq!(pane.frame.pixels.as_ptr(), allocation);
        assert_eq!(pane.page_line, Some(2.0));

        for first in [true, false] {
            // The band has dimensions that cannot be applied to the retained frame.
            send.send(Event::Update(Update {
                width: 3,
                height: 2,
                band: Some((0, 1)),
                pixels: vec![0; 12],
                answers: 1,
                ..Default::default()
            }))
            .unwrap();
            assert!(pane.poll());
            assert!(pane.frame.pixels.is_empty());
            assert!(pane.frame_source.is_none());
            assert!(pane.page_line.is_none());
            assert_eq!(
                sent.try_recv().ok(),
                first.then_some(Request::View {
                    width: 2,
                    height: 2,
                    scale: 1.0,
                    dark: false
                })
            );
        }
        send.send(Event::Update(Update {
            line: 40.0,
            ..Default::default()
        }))
        .unwrap();
        assert!(pane.poll());
        assert!(pane.page_line.is_none());
        assert!(
            sent.try_recv().is_err(),
            "an explicit empty frame does not request replay"
        );
    }

    /// Waits for every answer the pane was owed, as the window's frames do.
    fn settle(p: &mut Pane) {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            p.poll();
            if p.idle() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Another tab is another text: a block answer the old text was still owed must not open a
    /// block of that text in the new document.
    #[test]
    fn a_block_answer_the_old_text_was_still_owed_is_dropped() {
        let viewer = test_viewer();
        let wake: Waker = std::sync::Arc::new(|_| {});
        let mut p = Pane::open(viewer.as_deref(), wake);
        p.set_view(800, 600, 1.0, false);
        p.set_text(1, (1, 1), None, || "# Title\n\n- one\n- two\n".into());
        settle(&mut p);
        assert!(p.ended.is_none(), "{:?}", p.ended);
        assert_eq!(p.shown(), Some(1));

        // Asked about the first text; the second document takes the page before the answer is
        // taken in.
        p.block_of_line(3);
        p.set_text(2, (1, 1), None, || "# Other\n\nA paragraph.\n".into());
        settle(&mut p);
        assert_eq!(p.shown(), Some(2));
        assert_eq!(p.take_block(), None, "the old text's answer is dropped");

        // An ask about the new text is answered.
        p.block_of_line(3);
        settle(&mut p);
        assert!(
            matches!(p.take_block(), Some(Some(_))),
            "the new text's answer"
        );
    }
}
