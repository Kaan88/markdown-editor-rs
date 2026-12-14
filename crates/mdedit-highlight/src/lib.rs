//! The highlighting worker. One thread per window holds a
//! [`LineHighlighter`](mdshared_highlight::incremental::LineHighlighter) per open document and a
//! rope snapshot of its text. The UI thread sends it commands (open, view, theme, close) and
//! takes coloured lines back (an edit sends the new text and the first line it changed); the worker calls the `wake` closure after it sends, which the shell
//! turns into a winit user event. When it has nothing to do it blocks on its command channel, so
//! an idle window costs no CPU here.
//!
//! Order of work: the latest `view` request of the most recently viewed document first (then any
//! `peek`); then a `map` request (the minimap's window, which only ever waits for the two before
//! it and is tried in short slices); then that document's parse forward to the end of the text,
//! in slices of about 2 ms with the command channel checked between slices. Other documents wait
//! until they are viewed.

pub use mdshared_highlight::incremental::{Language, Limits, Span, foreground};

use mdshared_highlight::incremental::{LONG_LINE_CHARS, LineHighlighter, Lines};
use ropey::Rope;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// The shell's identifier for an open document (one per tab, kept across reloads).
pub type DocId = u64;

/// How long the worker serves a view request before it looks at its commands again.
const VIEW_SLICE: Duration = Duration::from_millis(8);
/// The same for a minimap request, which is shorter so that a view request that arrives meanwhile
/// is not kept waiting.
const MAP_SLICE: Duration = Duration::from_millis(2);
/// The longest try at one request; commands are looked at between tries.
const VIEW_SLICE_MAX: Duration = Duration::from_secs(2);
/// How long one step of the background parse runs before the commands are looked at again.
const ADVANCE_SLICE: Duration = Duration::from_millis(2);
/// The longest the first answer of a newly opened document, with its long lines left plain, is
/// tried for. The first frame waits 80 ms at most: a first answer that comes between 80 and 100 ms
/// arrives after it, and that frame draws plain and takes the colours at the next wake. Past
/// this the full answer is made at once, which takes seconds on long lines, so it is not lower.
const QUICK_SLICE: Duration = Duration::from_millis(100);

/// [`Lines`] over a rope: line text without its LF, CRLF or CR.
pub struct RopeLines<'a>(pub &'a Rope);

impl Lines for RopeLines<'_> {
    fn len_lines(&self) -> usize {
        self.0.len_lines()
    }

    fn line(&self, index: usize, out: &mut String) {
        out.clear();
        if index >= self.0.len_lines() {
            return;
        }
        for chunk in self.0.line(index).chunks() {
            out.push_str(chunk);
        }
        // The rope breaks lines at LF, CRLF and CR (ropey's `cr_lines`); a CRLF is one break.
        if out.ends_with('\n') {
            out.pop();
        }
        if out.ends_with('\r') {
            out.pop();
        }
    }
}

/// Colours for a run of lines of one document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colored {
    pub doc: DocId,
    /// The revision passed to `open`; the shell drops results for an older one.
    pub revision: u64,
    pub dark: bool,
    pub first_line: usize,
    /// One entry per line from `first_line`, as `LineHighlighter::spans` makes them.
    pub lines: Vec<Vec<Span>>,
    /// The answer to a [`HighlightService::map`] request, not to a view or a peek.
    pub map: bool,
    /// The request key the answer is for (see [`HighlightService::view_slot`]); 0 unless the
    /// shell shows the document in two views.
    pub slot: u8,
    /// Lines over the language's limit (200 characters of Markdown, 1,000 of code) are left
    /// plain (no spans) in this answer. The first answer of a view of a newly opened document is
    /// such, so the first frame need not wait for them, and the full answer for the same lines
    /// follows; a minimap's answers are always such.
    pub partial: bool,
}

enum Command {
    Open {
        doc: DocId,
        revision: u64,
        rope: Rope,
        language: Language,
        dark: bool,
    },
    View {
        doc: DocId,
        slot: u8,
        revision: u64,
        range: Range<usize>,
    },
    /// A request like `View` for a document that is not the one worked on in the background.
    Peek {
        doc: DocId,
        slot: u8,
        revision: u64,
        range: Range<usize>,
    },
    /// The minimap's window of lines of a document: a second request slot beside `View`.
    Map {
        doc: DocId,
        slot: u8,
        revision: u64,
        range: Range<usize>,
    },
    Edit {
        doc: DocId,
        revision: u64,
        rope: Rope,
        first_line: usize,
        line_delta: isize,
    },
    SetDark(bool),
    Close(DocId),
    Stop,
}

pub struct HighlightService {
    commands: Sender<Command>,
    results: Receiver<Colored>,
}

impl HighlightService {
    /// Starts the worker thread. `wake` is called from it after results are queued (at most once
    /// per batch); the shell sends itself a winit user event from it.
    pub fn spawn(wake: impl Fn() + Send + 'static) -> HighlightService {
        Self::start(wake, QUICK_SLICE)
    }

    /// Leave the app test's watchdog in charge. It tests the order of the two
    /// replies, even if the CI host pauses this worker for longer than QUICK_SLICE.
    #[cfg(feature = "test-hooks")]
    pub fn spawn_for_test(wake: impl Fn() + Send + 'static) -> HighlightService {
        Self::start(wake, Duration::from_secs(60))
    }

    fn start(wake: impl Fn() + Send + 'static, quick_slice: Duration) -> HighlightService {
        let (commands, command_rx) = mpsc::channel();
        let (result_tx, results) = mpsc::channel();
        let worker = Worker {
            commands: command_rx,
            results: result_tx,
            wake: Box::new(wake),
            quick_slice,
            docs: HashMap::new(),
            active: None,
            stopped: false,
        };
        std::thread::Builder::new()
            .name("mdedit-highlight".into())
            .spawn(move || worker.run())
            .expect("the highlight thread starts");
        HighlightService { commands, results }
    }

    /// Starts (or restarts, for a reload) highlighting `text` as `language`. A document whose
    /// text is over the language's file limit is accepted and never coloured. Replaces any state
    /// the worker held for `doc`.
    pub fn open(&self, doc: DocId, revision: u64, text: Rope, language: Language, dark: bool) {
        let _ = self.commands.send(Command::Open {
            doc,
            revision,
            rope: text,
            language,
            dark,
        });
    }

    /// The lines the shell wants colours for (it passes the visible lines plus a screen above and
    /// below). Replaces the previous request; the worker answers with one [`Colored`] covering
    /// them as soon as its parse has reached them. A request whose `revision` is not the one the
    /// document was opened with gets no answer.
    pub fn view(&self, doc: DocId, revision: u64, lines: Range<usize>) {
        self.view_slot(doc, 0, revision, lines);
    }

    /// [`view`](Self::view) for one of a document's views: a document shown twice has a request
    /// of its own per `slot` (0 or 1; any other value is taken as 1), and the answer says which
    /// it is for. Slot 0 is what `view` uses.
    pub fn view_slot(&self, doc: DocId, slot: u8, revision: u64, lines: Range<usize>) {
        let _ = self.commands.send(Command::View {
            doc,
            slot,
            revision,
            range: lines,
        });
    }

    /// [`view`](Self::view) for a second document that shows beside the one being worked in:
    /// it is answered the same way, but the document `view` named last stays the one whose
    /// parse runs on in the background.
    pub fn peek(&self, doc: DocId, revision: u64, lines: Range<usize>) {
        self.peek_slot(doc, 0, revision, lines);
    }

    /// [`peek`](Self::peek) for one of a document's views, as [`view_slot`](Self::view_slot).
    pub fn peek_slot(&self, doc: DocId, slot: u8, revision: u64, lines: Range<usize>) {
        let _ = self.commands.send(Command::Peek {
            doc,
            slot,
            revision,
            range: lines,
        });
    }

    /// The lines the minimap shows, for any document (the active one, whose view request is not
    /// touched). Replaces the previous map request. It is answered after any view or peek request
    /// is, and before the background parse runs on, in a [`Colored`] with `map` set.
    pub fn map(&self, doc: DocId, revision: u64, lines: Range<usize>) {
        self.map_slot(doc, 0, revision, lines);
    }

    /// [`map`](Self::map) for one of a document's views, as [`view_slot`](Self::view_slot).
    pub fn map_slot(&self, doc: DocId, slot: u8, revision: u64, lines: Range<usize>) {
        let _ = self.commands.send(Command::Map {
            doc,
            slot,
            revision,
            range: lines,
        });
    }

    /// The document's text changed: `text` is the new text at `revision`, `first_line` the first
    /// line that differs from the old text and `line_delta` how many lines were added (negative:
    /// removed). The parse goes back to its last stored state at or before `first_line`; the view
    /// request stays and must be made again with the new revision to be answered.
    pub fn edit(
        &self,
        doc: DocId,
        revision: u64,
        text: Rope,
        first_line: usize,
        line_delta: isize,
    ) {
        let _ = self.commands.send(Command::Edit {
            doc,
            revision,
            rope: text,
            first_line,
            line_delta,
        });
    }

    /// Switches every document's theme; the current view request is answered again.
    pub fn set_dark(&self, dark: bool) {
        let _ = self.commands.send(Command::SetDark(dark));
    }

    /// Drops the worker's state for `doc`.
    pub fn close(&self, doc: DocId) {
        let _ = self.commands.send(Command::Close(doc));
    }

    /// Results queued since the last call, oldest first. Never blocks.
    pub fn take(&self) -> Vec<Colored> {
        self.results.try_iter().collect()
    }

    /// Like [`take`](Self::take), but waits until at least one result is queued or `deadline`
    /// passes. For the first frame and for `--shot`.
    pub fn wait(&self, deadline: Instant) -> Vec<Colored> {
        let mut out = Vec::new();
        let timeout = deadline.saturating_duration_since(Instant::now());
        match self.results.recv_timeout(timeout) {
            Ok(first) => out.push(first),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
        out.extend(self.results.try_iter());
        out
    }
}

impl Drop for HighlightService {
    /// Tells the worker to stop; does not wait for it.
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// How many views of one document the worker keeps requests for.
const SLOTS: usize = 2;

/// The requests of one view of a document: the lines its pane shows and the lines its minimap
/// shows.
struct Slot {
    /// The lines last asked for.
    view: Option<Range<usize>>,
    /// The request in `view` has not been answered.
    pending: bool,
    /// The time the next try at the request gets; each one gets twice the time of the one
    /// before, so a request too long for one slice is still answered. A try that runs out keeps
    /// its work (the highlighter's `long_lines` opt-in), and the next try at the same lines goes
    /// on from where it stopped; a request for other lines in between starts again from its
    /// first line, but the long lines made so far are kept.
    slice: Duration,
    /// The lines the minimap last asked for, and whether that is still unanswered.
    map: Option<Range<usize>>,
    map_pending: bool,
    map_slice: Duration,
}

impl Slot {
    fn new() -> Slot {
        Slot {
            view: None,
            pending: false,
            slice: VIEW_SLICE,
            map: None,
            map_pending: false,
            map_slice: MAP_SLICE,
        }
    }
}

struct Doc {
    revision: u64,
    rope: Rope,
    highlighter: LineHighlighter,
    /// One parse serves every view; each has its own requests.
    slots: [Slot; SLOTS],
    /// The next view request is the document's first: it is answered first with its long lines
    /// left plain (`Colored::partial`), then in full.
    quick: bool,
}

impl Doc {
    fn slot_mut(&mut self, slot: u8) -> &mut Slot {
        &mut self.slots[usize::from(slot).min(SLOTS - 1)]
    }

    fn view_waiting(&self) -> Option<usize> {
        self.slots.iter().position(|s| s.pending)
    }

    fn map_waiting(&self) -> Option<usize> {
        self.slots.iter().position(|s| s.map_pending)
    }
}

/// What one round of work did.
enum Work {
    /// A result was sent.
    Sent,
    /// Some parsing was done; there may be more.
    Ran,
    /// Nothing to do until a command arrives.
    Idle,
}

struct Worker {
    commands: Receiver<Command>,
    results: Sender<Colored>,
    wake: Box<dyn Fn() + Send>,
    quick_slice: Duration,
    docs: HashMap<DocId, Doc>,
    /// The most recently viewed document, the one whose parse runs on in the background.
    active: Option<DocId>,
    stopped: bool,
}

impl Worker {
    fn run(mut self) {
        while !self.stopped {
            self.drain();
            if self.stopped {
                break;
            }
            match self.work() {
                Work::Sent => (self.wake)(),
                Work::Ran => {}
                // The only place the thread waits: it sleeps in `recv` until the UI thread sends
                // something, so an idle worker uses no CPU and never polls.
                Work::Idle => match self.commands.recv() {
                    Ok(command) => self.handle(command),
                    Err(_) => break,
                },
            }
        }
    }

    /// Takes every command that is queued, without blocking.
    fn drain(&mut self) {
        loop {
            match self.commands.try_recv() {
                Ok(command) => self.handle(command),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.stopped = true;
                    return;
                }
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Open {
                doc,
                revision,
                rope,
                language,
                dark,
            } => {
                // Made here, so syntect's first-use work (its lazily compiled regexes) happens on
                // this thread. Lines over the language's limit (200 characters of Markdown,
                // 1,000 of code) are coloured too, up to their first `LONG_LINE_CHARS`, in
                // pieces: a 50,000 character line of code costs this thread about 120 to 220 ms
                // the first time it is shown, and is kept until an edit reaches it. A try stopped
                // by its deadline keeps what it made and every try colours at least one line, so
                // the doubling slices of `work` and `work_map` always end.
                let highlighter =
                    LineHighlighter::new(language, dark, rope.len_lines(), rope.len_bytes())
                        .long_lines(LONG_LINE_CHARS);
                self.docs.insert(
                    doc,
                    Doc {
                        revision,
                        rope,
                        highlighter,
                        slots: [Slot::new(), Slot::new()],
                        quick: true,
                    },
                );
                if self.active.is_none() {
                    self.active = Some(doc);
                }
            }
            Command::View {
                doc,
                slot,
                revision,
                range,
            } => {
                if let Some(entry) = self.docs.get_mut(&doc).filter(|d| d.revision == revision) {
                    let s = entry.slot_mut(slot);
                    s.view = Some(range);
                    s.pending = true;
                    s.slice = VIEW_SLICE;
                    self.active = Some(doc);
                }
            }
            Command::Peek {
                doc,
                slot,
                revision,
                range,
            } => {
                if let Some(entry) = self.docs.get_mut(&doc).filter(|d| d.revision == revision) {
                    let s = entry.slot_mut(slot);
                    s.view = Some(range);
                    s.pending = true;
                    s.slice = VIEW_SLICE;
                }
            }
            Command::Map {
                doc,
                slot,
                revision,
                range,
            } => {
                if let Some(entry) = self.docs.get_mut(&doc).filter(|d| d.revision == revision) {
                    let s = entry.slot_mut(slot);
                    s.map = Some(range);
                    s.map_pending = true;
                    s.map_slice = MAP_SLICE;
                }
            }
            Command::Edit {
                doc,
                revision,
                rope,
                first_line,
                line_delta,
            } => {
                if let Some(entry) = self.docs.get_mut(&doc) {
                    entry
                        .highlighter
                        .invalidate_from(first_line, rope.len_lines(), line_delta);
                    entry.rope = rope;
                    entry.revision = revision;
                    // The lines asked for belong to the old text.
                    for s in &mut entry.slots {
                        s.pending = false;
                        s.map_pending = false;
                    }
                }
            }
            Command::SetDark(dark) => {
                for entry in self.docs.values_mut() {
                    entry.highlighter.set_dark(dark);
                }
                if let Some(entry) = self.active.and_then(|id| self.docs.get_mut(&id)) {
                    for s in &mut entry.slots {
                        s.pending = s.view.is_some();
                    }
                }
                for entry in self.docs.values_mut() {
                    for s in &mut entry.slots {
                        s.map_pending = s.map.is_some();
                    }
                }
            }
            Command::Close(doc) => {
                self.docs.remove(&doc);
                if self.active == Some(doc) {
                    self.active = None;
                }
            }
            Command::Stop => self.stopped = true,
        }
    }

    /// One time-boxed piece of work for the active document.
    fn work(&mut self) -> Work {
        // The active document's request first, then any other document's, then the active
        // document's parse.
        let waiting = |docs: &HashMap<DocId, Doc>, id: &DocId| {
            docs.get(id).is_some_and(|d| d.view_waiting().is_some())
        };
        let id = match self.active {
            Some(id) if waiting(&self.docs, &id) => Some(id),
            active => match self.docs.iter().find(|(_, d)| d.view_waiting().is_some()) {
                Some((id, _)) => Some(*id),
                None => {
                    // No view or peek waits: the minimap's window, before the parse runs on.
                    if let Some((id, _)) = self.docs.iter().find(|(_, d)| d.map_waiting().is_some())
                    {
                        let id = *id;
                        return self.work_map(id);
                    }
                    active
                }
            },
        };
        let Some(id) = id else {
            return Work::Idle;
        };
        let Some(doc) = self.docs.get_mut(&id) else {
            return Work::Idle;
        };
        let src = RopeLines(&doc.rope);
        if let Some(k) = doc.view_waiting() {
            let slot = &mut doc.slots[k];
            let range = slot.view.clone().unwrap_or(0..0);
            let total = doc.rope.len_lines();
            let first_line = range.start.min(total);
            let long = if std::mem::take(&mut doc.quick) {
                over_limit(&doc.highlighter, &doc.rope, &range)
            } else {
                Vec::new()
            };
            if long.contains(&true) {
                // The first answer leaves long lines plain, so the first frame has the colours
                // of every other line without waiting for theirs; the request stays pending and
                // the full answer follows. Given up, and made in full, if it is not quick.
                let deadline = Instant::now() + self.quick_slice;
                if let Some(lines) =
                    spans_short_only(&mut doc.highlighter, &doc.rope, range, &long, deadline)
                {
                    let _ = self.results.send(Colored {
                        doc: id,
                        revision: doc.revision,
                        dark: doc.highlighter.dark(),
                        first_line,
                        lines,
                        map: false,
                        slot: k as u8,
                        partial: true,
                    });
                    return Work::Sent;
                }
                return Work::Ran;
            }
            let deadline = Instant::now() + slot.slice;
            if doc.highlighter.frontier() < first_line {
                // The parse has not reached the first requested line: run it on.
                doc.highlighter.advance(&src, deadline);
                return Work::Ran;
            }
            return match doc.highlighter.spans(&src, range, deadline) {
                Some(lines) => {
                    slot.pending = false;
                    let _ = self.results.send(Colored {
                        doc: id,
                        revision: doc.revision,
                        dark: doc.highlighter.dark(),
                        first_line,
                        lines,
                        map: false,
                        slot: k as u8,
                        partial: false,
                    });
                    Work::Sent
                }
                None => {
                    slot.slice = (slot.slice * 2).min(VIEW_SLICE_MAX);
                    Work::Ran
                }
            };
        }
        if doc.highlighter.done() {
            return Work::Idle;
        }
        doc.highlighter
            .advance(&src, Instant::now() + ADVANCE_SLICE);
        Work::Ran
    }
}

impl Worker {
    /// One time-boxed piece of work on `id`'s minimap request.
    fn work_map(&mut self, id: DocId) -> Work {
        let Some(doc) = self.docs.get_mut(&id) else {
            return Work::Idle;
        };
        let Some(k) = doc.map_waiting() else {
            return Work::Idle;
        };
        let src = RopeLines(&doc.rope);
        let slot = &mut doc.slots[k];
        let range = slot.map.clone().unwrap_or(0..0);
        let first_line = range.start.min(doc.rope.len_lines());
        let deadline = Instant::now() + slot.map_slice;
        if doc.highlighter.frontier() < first_line {
            doc.highlighter.advance(&src, deadline);
            return Work::Ran;
        }
        // The minimap draws the first columns of a line at one pixel or two a character: a long
        // line's colours, which cost what the view's do and as much memory again for a window
        // of many lines, are left out, and its long lines are drawn in the text colour.
        let long = over_limit(&doc.highlighter, &doc.rope, &range);
        match spans_short_only(&mut doc.highlighter, &doc.rope, range, &long, deadline) {
            Some(lines) => {
                slot.map_pending = false;
                let _ = self.results.send(Colored {
                    doc: id,
                    revision: doc.revision,
                    dark: doc.highlighter.dark(),
                    first_line,
                    lines,
                    map: true,
                    slot: k as u8,
                    partial: true,
                });
                Work::Sent
            }
            None => {
                slot.map_slice = (slot.map_slice * 2).min(VIEW_SLICE_MAX);
                Work::Ran
            }
        }
    }
}

/// The characters of line `index` of `rope`, its line break left out.
fn line_chars(rope: &Rope, index: usize) -> usize {
    let line = rope.line(index);
    let mut n = line.len_chars();
    if n > 0 && line.char(n - 1) == '\n' {
        n -= 1;
    }
    if n > 0 && line.char(n - 1) == '\r' {
        n -= 1;
    }
    n
}

/// For each line of `range` (clamped to the text), whether it is over the language's limit, so
/// that the highlighter colours it only under its `long_lines` opt-in, in pieces.
fn over_limit(h: &LineHighlighter, rope: &Rope, range: &Range<usize>) -> Vec<bool> {
    let total = rope.len_lines();
    let (start, end) = (range.start.min(total), range.end.min(total));
    if h.is_plain() || start >= end {
        return Vec::new();
    }
    let max = h.language().limits().max_line_chars;
    (start..end).map(|i| line_over(rope, i, max)).collect()
}

/// Whether line `index` of `rope` is over `max` characters, its line break left out. The one
/// test of "a long line", for the highlighter's answers and for the minimap.
pub fn line_over(rope: &Rope, index: usize, max: usize) -> bool {
    rope.line(index).len_bytes() > max && line_chars(rope, index) > max
}

/// [`LineHighlighter::spans`] for `range`, with every line over the language's limit left
/// plain: the runs of lines between them are asked for one by one, so the long lines are passed
/// over as the background parse passes over them, and cost nothing. `None` when `deadline`
/// passed first; a later call starts again. `long` is [`over_limit`] of `range`, worked out once
/// by the caller.
fn spans_short_only(
    h: &mut LineHighlighter,
    rope: &Rope,
    range: Range<usize>,
    long: &[bool],
    deadline: Instant,
) -> Option<Vec<Vec<Span>>> {
    let src = RopeLines(rope);
    if !long.contains(&true) {
        return h.spans(&src, range, deadline);
    }
    let start = range.start.min(rope.len_lines());
    let end = start + long.len();
    let mut out = Vec::with_capacity(long.len());
    let mut i = start;
    while i < end {
        if long[i - start] {
            out.push(Vec::new());
            i += 1;
            continue;
        }
        let mut j = i;
        while j < end && !long[j - start] {
            j += 1;
        }
        while h.frontier() < i {
            let more = h.advance(&src, deadline);
            if h.frontier() < i && (!more || Instant::now() >= deadline) {
                return None;
            }
        }
        out.extend(h.spans(&src, i..j, deadline)?);
        i = j;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn rust() -> Language {
        Language::by_token("rust").unwrap()
    }

    fn generated_rust(lines: usize) -> String {
        let mut s = String::new();
        let mut count = 0;
        let mut n = 0;
        while count < lines {
            let piece = match n % 5 {
                0 => format!("/// Doc for item {n}\n"),
                1 => format!("pub fn item_{n}(a: u32, b: &str) -> u32 {{\n"),
                2 => format!("    let text = \"value {n}\"; // note\n"),
                3 => format!("    if a > {n} {{ return a * 2 + b.len() as u32; }}\n"),
                _ => "    a\n}\n".to_string(),
            };
            count += piece.matches('\n').count();
            s.push_str(&piece);
            n += 1;
        }
        s
    }

    struct Fixture {
        service: HighlightService,
        wakes: Arc<AtomicUsize>,
    }

    fn fixture() -> Fixture {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = wakes.clone();
        let service = HighlightService::spawn(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        Fixture { service, wakes }
    }

    fn within(secs: u64) -> Instant {
        Instant::now() + Duration::from_secs(secs)
    }

    fn markdown() -> Language {
        Language::by_token("md").unwrap()
    }

    /// The colours of one line, asked for alone, through the service.
    /// The colours of one line, asked for alone, through the service: the full answer, after the
    /// first one that leaves long lines plain.
    fn colours_of(text: &str, language: Language, line: usize) -> Vec<Span> {
        let f = fixture();
        f.service.open(1, 0, Rope::from_str(text), language, false);
        f.service.view(1, 0, line..line + 1);
        full_answer(&f).lines[0].clone()
    }

    /// The next answer that is not partial; panics after 20 s without one.
    fn full_answer(f: &Fixture) -> Colored {
        let deadline = within(20);
        loop {
            let got = f.service.wait(deadline);
            assert!(!got.is_empty(), "the view is answered");
            if let Some(c) = got.into_iter().find(|c| !c.partial) {
                return c;
            }
        }
    }

    /// A Markdown text whose lines 2, 4 and 6 are long paragraphs between short lines.
    fn paragraphs() -> String {
        let long = |n: usize| {
            let mut s = format!("Paragraph {n} with **bold** and `code`, ");
            while s.len() < 600 {
                s.push_str("then [a link](https://example.com) and *more* words, ");
            }
            s
        };
        format!(
            "# Title\n\n{}\n\n{}\n\n{}\n\n## After **them**\n",
            long(1),
            long(2),
            long(3)
        )
    }

    #[test]
    fn the_first_answer_leaves_long_lines_plain_and_the_full_one_follows() {
        let f = fixture();
        let text = paragraphs();
        let rope = Rope::from_str(&text);
        let total = rope.len_lines();
        f.service.open(1, 0, rope.clone(), markdown(), false);
        f.service.view(1, 0, 0..total);
        let mut got = Vec::new();
        let deadline = within(20);
        while !got.iter().any(|c: &Colored| !c.partial) {
            let more = f.service.wait(deadline);
            assert!(!more.is_empty(), "both answers come");
            got.extend(more);
        }
        assert_eq!(got.len(), 2, "a partial answer, then the full one");
        let (first, full) = (&got[0], &got[1]);
        assert!(first.partial && !full.partial);
        assert_eq!((first.first_line, first.lines.len()), (0, total));
        // The long lines are plain in the first, coloured in the full one.
        for i in [2, 4, 6] {
            assert!(first.lines[i].is_empty(), "line {i}");
            assert!(coloured_after(&full.lines[i], 200) > 0, "line {i}");
        }
        // Every other line has its colours in both, the same as the highlighter alone gives.
        let mut direct = LineHighlighter::new(markdown(), false, total, rope.len_bytes());
        let alone = direct
            .spans(&RopeLines(&rope), 0..total, within(60))
            .unwrap();
        for i in [0, 8] {
            assert!(coloured_after(&first.lines[i], 0) > 0, "line {i}");
            assert_eq!(first.lines[i], alone[i], "line {i}");
            assert_eq!(full.lines[i], alone[i], "line {i}");
        }
        // Only the first request of a document is answered twice.
        f.service.view(1, 0, 0..4);
        let again = f.service.wait(within(20));
        assert_eq!(again.len(), 1);
        assert!(!again[0].partial);
    }

    #[test]
    fn a_document_of_short_lines_answers_its_first_view_once_and_in_full() {
        let f = fixture();
        // Every line under the Markdown limit (200 characters), so nothing is passed over and
        // the first view request of a new document needs no partial answer.
        let text = "# Title\n\nA short paragraph with **bold** and `code`.\n\n- a list item\n\n## An **after** title\n";
        let rope = Rope::from_str(text);
        let total = rope.len_lines();
        f.service.open(1, 0, rope, markdown(), false);
        f.service.view(1, 0, 0..total);
        let mut got = Vec::new();
        let deadline = within(20);
        while got.is_empty() {
            let more = f.service.wait(deadline);
            assert!(!more.is_empty(), "the view is answered");
            got.extend(more);
        }
        assert_eq!(got.len(), 1, "one answer to the first view");
        assert!(!got[0].partial, "that one answer is the full one");
        assert_eq!((got[0].first_line, got[0].lines.len()), (0, total));
        assert!(got[0].lines.iter().any(|l| !l.is_empty()), "colours come");
    }

    #[test]
    fn a_minimap_answer_leaves_long_lines_plain() {
        let f = fixture();
        let rope = Rope::from_str(&paragraphs());
        let total = rope.len_lines();
        f.service.open(1, 0, rope, markdown(), false);
        f.service.map(1, 0, 0..total);
        let got = f.service.wait(within(20));
        assert_eq!(got.len(), 1);
        assert!(got[0].map && got[0].partial);
        assert!(got[0].lines[2].is_empty());
        assert!(coloured_after(&got[0].lines[0], 0) > 0);
        assert!(coloured_after(&got[0].lines[8], 0) > 0);
    }

    /// Bytes of `line` from `from` on that some span gives a colour other than the plain text's.
    fn coloured_after(spans: &[Span], from: usize) -> usize {
        let plain = foreground(false);
        spans
            .iter()
            .filter(|s| s.color != plain && s.end as usize > from)
            .map(|s| s.end as usize - (s.start as usize).max(from))
            .sum()
    }

    #[test]
    fn a_long_markdown_line_is_coloured_past_the_old_cut() {
        // The owner's report: a Markdown line of 210 characters lost its colours, all of them,
        // since Markdown lines over 200 characters stayed plain. The markup after the 200th
        // character is coloured too.
        let mut line = String::from("Some **bold** words and a [link](https://example.com/a) ");
        while line.len() < 180 {
            line.push_str("plain prose ");
        }
        line.push_str("then ![an image](img/a.png) and **late bold** `code`");
        assert!(line.chars().count() > 200, "{}", line.chars().count());
        let text = format!("# Title\n\n{line}\n\nAfter **it**.\n");
        let spans = colours_of(&text, markdown(), 2);
        assert!(
            coloured_after(&spans, 0) > 0,
            "the line has colours: {spans:?}"
        );
        assert!(
            coloured_after(&spans, 200) > 0,
            "colours past the 200th character: {spans:?}"
        );
        // The line after it is coloured as it was.
        let after = colours_of(&text, markdown(), 4);
        assert!(coloured_after(&after, 0) > 0);
    }

    #[test]
    fn a_long_code_line_is_coloured_past_the_old_cut() {
        // A 5,000-character line of code, over the 1,000 of code's limit.
        let mut line = String::new();
        let mut n = 0;
        while line.len() < 5000 {
            line.push_str(&format!("let v{n} = \"s{n}\"; "));
            n += 1;
        }
        let text = format!("fn main() {{\n{line}\n}}\n");
        let spans = colours_of(&text, rust(), 1);
        assert!(
            coloured_after(&spans, 4000) > 0,
            "colours past the 4,000th character: {}",
            spans.len()
        );
        // The keywords and strings near its end are coloured, not only its start.
        let last = spans.iter().map(|s| s.end).max().unwrap_or(0) as usize;
        assert!(
            last + 20 >= line.len(),
            "spans reach {last} of {}",
            line.len()
        );
    }

    #[test]
    fn a_keystroke_never_waits_for_long_lines_to_be_coloured() {
        // Long lines are coloured on the worker, never on the thread that types: while the
        // worker colours many of them, what the shell does on a keystroke (send the new text,
        // ask for the view again) returns at once, and the newest text is answered in colour.
        let (count, chars) = if cfg!(debug_assertions) {
            (4, 5_000)
        } else {
            (12, 50_000)
        };
        let mut line = String::new();
        let mut n = 0;
        while line.len() < chars {
            line.push_str(&format!("let v{n} = \"s{n}\"; "));
            n += 1;
        }
        let text = format!("fn main() {{\n{}}}\n", format!("{line}\n").repeat(count));
        let rope = Rope::from_str(&text);
        let f = fixture();
        f.service.open(1, 0, rope.clone(), rust(), false);
        f.service.view(1, 0, 0..count + 2);
        // The worker is inside the long lines now.
        std::thread::sleep(Duration::from_millis(30));
        let mut texts = Vec::new();
        let mut typed = rope;
        for _ in 0..20 {
            typed.insert(typed.line_to_char(1), "x");
            texts.push(typed.clone());
        }
        let mut slowest = Duration::ZERO;
        for (i, t) in texts.into_iter().enumerate() {
            let at = Instant::now();
            f.service.edit(1, i as u64 + 1, t, 1, 0);
            f.service.view(1, i as u64 + 1, 0..count + 2);
            slowest = slowest.max(at.elapsed());
        }
        assert!(
            slowest < Duration::from_millis(20),
            "a keystroke waited {slowest:?}"
        );
        let deadline = within(60);
        let answer = loop {
            let got = f.service.wait(deadline);
            assert!(!got.is_empty(), "the newest text is answered");
            if let Some(c) = got.into_iter().find(|c| c.revision == 20) {
                break c;
            }
        };
        assert!(coloured_after(&answer.lines[1], chars - 1_000) > 0);
    }

    fn lines_of(rope: &Rope) -> Vec<String> {
        let src = RopeLines(rope);
        (0..src.len_lines())
            .map(|i| {
                let mut s = String::new();
                src.line(i, &mut s);
                s
            })
            .collect()
    }

    #[test]
    fn rope_lines_strip_lf_crlf_and_cr() {
        assert_eq!(lines_of(&Rope::from_str("a\nb\n")), ["a", "b", ""]);
        assert_eq!(lines_of(&Rope::from_str("a\r\nb\r\n")), ["a", "b", ""]);
        assert_eq!(lines_of(&Rope::from_str("a\rb\rc")), ["a", "b", "c"]);
        assert_eq!(
            lines_of(&Rope::from_str("a\r\nb\nc\rd\r\r\ne")),
            ["a", "b", "c", "d", "", "e"]
        );
        assert_eq!(lines_of(&Rope::from_str("")), [""]);
        assert_eq!(
            lines_of(&Rope::from_str("\u{e7}\u{15f}\r\n\u{540d}")),
            ["\u{e7}\u{15f}", "\u{540d}"]
        );
        // A line spread over several chunks.
        let long = format!("{}\r\n{}", "x".repeat(10_000), "y".repeat(10_000));
        let lines = lines_of(&Rope::from_str(&long));
        assert_eq!(lines[0].len(), 10_000);
        assert_eq!(lines[1].len(), 10_000);
        let mut out = String::from("stale");
        RopeLines(&Rope::from_str("a")).line(5, &mut out);
        assert_eq!(out, "");
    }

    #[test]
    fn two_views_of_one_document_have_requests_of_their_own() {
        let f = fixture();
        let rope = Rope::from_str(&generated_rust(2000));
        f.service.open(1, 0, rope, rust(), false);
        // Both views, and both minimaps, ask at once: none replaces another's request.
        f.service.view_slot(1, 0, 0, 100..140);
        f.service.peek_slot(1, 1, 0, 1500..1560);
        f.service.map_slot(1, 0, 0, 0..300);
        f.service.map_slot(1, 1, 0, 1000..1400);
        let mut got = Vec::new();
        let deadline = within(10);
        while got.len() < 4 && Instant::now() < deadline {
            got.extend(f.service.wait(within(1)));
        }
        let find = |map: bool, slot: u8| {
            got.iter()
                .find(|c| c.map == map && c.slot == slot)
                .unwrap_or_else(|| panic!("no answer for map={map} slot={slot}"))
        };
        assert_eq!(got.len(), 4);
        assert_eq!(
            (find(false, 0).first_line, find(false, 0).lines.len()),
            (100, 40)
        );
        assert_eq!(
            (find(false, 1).first_line, find(false, 1).lines.len()),
            (1500, 60)
        );
        assert_eq!(find(true, 0).first_line, 0);
        assert_eq!(find(true, 1).first_line, 1000);
        // An edit clears the requests of both slots: nothing is answered for the old text.
        f.service
            .edit(1, 1, Rope::from_str(&generated_rust(2000)), 0, 0);
        std::thread::sleep(Duration::from_millis(100));
        assert!(f.service.take().is_empty());
    }

    #[test]
    fn the_service_colors_a_requested_range() {
        let f = fixture();
        let text = generated_rust(2000);
        let rope = Rope::from_str(&text);
        let total = rope.len_lines();
        f.service.open(1, 7, rope.clone(), rust(), false);
        f.service.view(1, 7, 1500..1560);
        let got = f.service.wait(within(5));
        assert_eq!(got.len(), 1);
        let colored = &got[0];
        assert_eq!((colored.doc, colored.revision, colored.dark), (1, 7, false));
        assert_eq!(colored.first_line, 1500);
        assert_eq!(colored.lines.len(), 60);
        // The same spans as one pass from the top.
        let mut direct = LineHighlighter::new(rust(), false, total, rope.len_bytes());
        let all = direct
            .spans(
                &RopeLines(&rope),
                0..1560,
                Instant::now() + Duration::from_secs(60),
            )
            .unwrap();
        assert_eq!(colored.lines[..], all[1500..]);
        assert!(f.wakes.load(Ordering::SeqCst) >= 1);
        // A range past the end is clamped.
        f.service.view(1, 7, total - 3..total + 50);
        let got = f.service.wait(within(5));
        assert_eq!(got[0].first_line, total - 3);
        assert_eq!(got[0].lines.len(), 3);
    }

    #[test]
    fn an_edit_recolours_from_the_changed_line() {
        let f = fixture();
        let text = generated_rust(600);
        let rope = Rope::from_str(&text);
        f.service.open(1, 1, rope.clone(), rust(), false);
        f.service.view(1, 1, 280..330);
        assert_eq!(f.service.wait(within(10)).len(), 1);
        // Open a block comment at line 300: every line after it changes colour, and one line
        // is added.
        let mut edited = rope.clone();
        let at = edited.line_to_char(300);
        edited.insert(
            at,
            "/* opened
",
        );
        f.service.edit(1, 2, edited.clone(), 300, 1);
        // The old revision is no longer answered.
        f.service.view(1, 1, 290..320);
        f.service.view(1, 2, 290..320);
        let got = f.service.wait(within(10));
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].revision, got[0].first_line), (2, 290));
        let mut direct =
            LineHighlighter::new(rust(), false, edited.len_lines(), edited.len_bytes());
        let all = direct
            .spans(
                &RopeLines(&edited),
                0..320,
                Instant::now() + Duration::from_secs(60),
            )
            .unwrap();
        assert_eq!(got[0].lines[..], all[290..]);
        // An edit for a document the worker does not hold is ignored.
        f.service.edit(9, 1, Rope::from_str("x"), 0, 0);
        f.service.view(9, 1, 0..1);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(100))
                .is_empty()
        );
    }

    #[test]
    fn a_stale_revision_gets_no_answer_and_the_current_one_does() {
        let f = fixture();
        let rope = Rope::from_str(&generated_rust(100));
        f.service.open(1, 2, rope, rust(), false);
        f.service.view(1, 1, 0..10);
        f.service.view(1, 3, 0..10);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(300))
                .is_empty()
        );
        f.service.view(1, 2, 0..10);
        let got = f.service.wait(within(5));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].revision, 2);
        // Reopening with a new revision makes the old one stale.
        f.service
            .open(1, 3, Rope::from_str("fn a() {}\n"), rust(), false);
        f.service.view(1, 2, 0..1);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(300))
                .is_empty()
        );
        f.service.view(1, 3, 0..1);
        assert_eq!(f.service.wait(within(5))[0].revision, 3);
    }

    #[test]
    fn a_closed_document_gets_no_answer() {
        let f = fixture();
        f.service
            .open(1, 0, Rope::from_str(&generated_rust(50)), rust(), false);
        f.service.close(1);
        f.service.view(1, 0, 0..10);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(300))
                .is_empty()
        );
        assert_eq!(f.wakes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn set_dark_answers_the_view_again_with_the_flag_flipped() {
        let f = fixture();
        f.service
            .open(1, 0, Rope::from_str(&generated_rust(200)), rust(), false);
        f.service.view(1, 0, 0..40);
        let light = f.service.wait(within(5));
        assert_eq!(light.len(), 1);
        assert!(!light[0].dark);
        f.service.set_dark(true);
        let dark = f.service.wait(within(5));
        assert_eq!(dark.len(), 1);
        assert!(dark[0].dark);
        assert_eq!((dark[0].first_line, dark[0].lines.len()), (0, 40));
        assert_ne!(dark[0].lines, light[0].lines);
        f.service.set_dark(false);
        let back = f.service.wait(within(5));
        assert_eq!(back[0], light[0]);
    }

    #[test]
    fn a_document_over_the_limit_is_answered_plain() {
        let f = fixture();
        let big = "let x = 1;\n".repeat(200_000);
        assert!(!Limits::CODE.allows_file(big.len()));
        f.service.open(1, 0, Rope::from_str(&big), rust(), false);
        f.service.view(1, 0, 10..14);
        let got = f.service.wait(within(5));
        assert_eq!(got[0].lines, vec![Vec::<Span>::new(); 4]);
    }

    #[test]
    fn a_peek_is_answered_beside_the_viewed_document() {
        let f = fixture();
        f.service
            .open(1, 0, Rope::from_str(&generated_rust(3000)), rust(), false);
        f.service
            .open(2, 0, Rope::from_str(&generated_rust(300)), rust(), false);
        f.service.view(1, 0, 0..40);
        f.service.peek(2, 0, 100..140);
        let mut got = Vec::new();
        while got.len() < 2 {
            let more = f.service.wait(within(20));
            assert!(!more.is_empty(), "no answer");
            got.extend(more);
        }
        got.sort_by_key(|c| c.doc);
        assert_eq!((got[0].doc, got[0].first_line), (1, 0));
        assert_eq!(
            (got[1].doc, got[1].first_line, got[1].lines.len()),
            (2, 100, 40)
        );
    }

    #[test]
    fn a_map_request_is_answered_beside_the_view_of_the_same_document() {
        let f = fixture();
        f.service
            .open(1, 0, Rope::from_str(&generated_rust(3000)), rust(), false);
        f.service.view(1, 0, 0..40);
        f.service.map(1, 0, 1000..1100);
        let mut got = Vec::new();
        while got.len() < 2 {
            let more = f.service.wait(within(20));
            assert!(!more.is_empty(), "no answer");
            got.extend(more);
        }
        let view = got.iter().find(|c| !c.map).expect("the view is answered");
        let map = got.iter().find(|c| c.map).expect("the map is answered");
        assert_eq!((view.first_line, view.lines.len()), (0, 40));
        assert_eq!((map.first_line, map.lines.len()), (1000, 100));
        // The map's lines are what a view of them gives.
        f.service.view(1, 0, 1000..1100);
        let again = f.service.wait(within(20));
        assert_eq!(again[0].lines, map.lines);
        assert!(!again[0].map);
    }

    #[test]
    fn a_map_request_for_a_stale_revision_is_not_answered() {
        let f = fixture();
        f.service
            .open(1, 3, Rope::from_str(&generated_rust(300)), rust(), false);
        f.service.map(1, 2, 0..50);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(300))
                .is_empty()
        );
        f.service.map(1, 3, 0..50);
        assert_eq!(f.service.wait(within(10))[0].lines.len(), 50);
    }

    #[test]
    fn a_request_longer_than_one_slice_is_answered() {
        // The request must outlast the first slice (8 ms) so the slice doubles until it fits. The
        // unoptimized highlighter is about a hundred times slower and worse than linear (measured
        // on the Windows PC: 1000 lines 1 s, 2000 lines 3.4 s, 5000 lines past the old 60 s
        // deadline), so a debug build asks for fewer lines: 1000 still takes over a hundred
        // slices' worth, and answers well inside the deadline.
        let lines = if cfg!(debug_assertions) { 1000 } else { 5000 };
        let f = fixture();
        let rope = Rope::from_str(&generated_rust(lines + 1000));
        f.service.open(1, 0, rope, rust(), false);
        f.service.view(1, 0, 0..lines);
        let got = f.service.wait(within(60));
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].first_line, got[0].lines.len()), (0, lines));
    }

    #[test]
    fn a_later_view_replaces_an_earlier_one_and_other_documents_work() {
        let f = fixture();
        let rope = Rope::from_str(&generated_rust(3000));
        f.service.open(1, 0, rope.clone(), rust(), false);
        f.service
            .open(2, 5, Rope::from_str(&generated_rust(100)), rust(), true);
        f.service.view(1, 0, 2900..2960);
        f.service.view(2, 5, 0..20);
        let mut got = Vec::new();
        let deadline = within(10);
        while got.iter().all(|c: &Colored| c.doc != 2) && Instant::now() < deadline {
            got.extend(f.service.wait(deadline));
        }
        let second = got.iter().find(|c| c.doc == 2).expect("doc 2 answered");
        assert!(second.dark);
        assert_eq!(second.lines.len(), 20);
        // The replaced request for doc 1 is not answered.
        assert!(got.iter().all(|c| c.doc != 1));
        f.service.view(1, 0, 2900..2960);
        let got = f.service.wait(within(10));
        assert_eq!(got[0].doc, 1);
    }

    #[test]
    fn an_idle_worker_sends_nothing_and_does_not_wake() {
        let f = fixture();
        let rope = Rope::from_str(&generated_rust(300));
        let total = rope.len_lines();
        f.service.open(1, 0, rope, rust(), false);
        // A view of the last lines makes the worker parse the whole text first.
        f.service.view(1, 0, total - 10..total);
        assert_eq!(f.service.wait(within(10)).len(), 1);
        // Let the background parse finish, then nothing may be sent or woken.
        std::thread::sleep(Duration::from_millis(100));
        let before = f.wakes.load(Ordering::SeqCst);
        assert_eq!(before, 1);
        assert!(
            f.service
                .wait(Instant::now() + Duration::from_millis(300))
                .is_empty()
        );
        assert_eq!(f.wakes.load(Ordering::SeqCst), before);
        assert!(f.service.take().is_empty());
    }

    #[test]
    fn dropping_the_service_stops_the_worker() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = wakes.clone();
        let service = HighlightService::spawn(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        service.open(1, 0, Rope::from_str("fn a() {}\n"), rust(), false);
        drop(service);
        // The closure was the worker's only other holder of the counter; once the thread ends it
        // is dropped.
        let deadline = within(5);
        while Arc::strong_count(&wakes) > 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(Arc::strong_count(&wakes), 1);
    }
}
