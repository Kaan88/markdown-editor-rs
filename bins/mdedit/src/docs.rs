//! Open documents (one per tab): load jobs, buffers, selection, scroll, find and colour state.
//!
//! A document is `Pending` until its tab is first shown (restored tabs load on activation),
//! `Loading` while its first load runs on a thread, then `Ready` or `Failed`. A reload keeps the
//! `Ready` text on screen until the new one arrives. Every job result carries the document id and
//! the revision it was started for (a counter per document, bumped on every load); results for
//! another revision are dropped.
//!
//! An edit goes through [`Docs::edit`]: it changes the buffer and its undo history, bumps the
//! revision, and keeps what hangs on the text in step (colours, find marks, line-ending counts,
//! the highlight worker's copy). A document with unsaved changes is never reloaded by itself.

use crate::app::Wake;
use crate::commands::strings;
use crate::session::{TabState, ThemeChoice, Unsaved};
use crate::view::cache::Lru;
use mdedit_core::blocks;
use mdedit_core::display::ChunkIndex;
use mdedit_core::edit::{self, Outcome};
use mdedit_core::encoding::Encoding;
use mdedit_core::eol::normalize_eols;
use mdedit_core::find::{self, FindOptions, Matches, Query};
use mdedit_core::fold::{self, Folds};
use mdedit_core::limits::{FIND_CAP, MAX_FILE_BYTES, SYNC_FIND_BYTES};
use mdedit_core::lines;
use mdedit_core::load::{self, LoadError, LoadOptions, Loaded};
use mdedit_core::markdown;
use mdedit_core::merge;
use mdedit_core::multi::{self, MultiOp};
use mdedit_core::multiline::{self, LineOp};
use mdedit_core::prefs::Prefs;
use mdedit_core::replace;
use mdedit_core::save::{self, SaveError};
use mdedit_core::selection::Selection;
use mdedit_core::table;
use mdedit_core::typing::{self, Assist};
use mdedit_core::{Buffer, Change, FileInfo, History, Position};
use mdedit_highlight::{Colored, DocId, HighlightService, Language, Span};
use mdshared_app::files::{FileStamp, stamp};
use mdshared_app::paths::{canonical_or_absolute, same_path, tab_labels};
use mdshared_app::recents::Recents;
use mdshared_ui::{pins, stale};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Wakes the event loop from a worker thread. A no-op until the loop exists, and in `--shot`.
pub type Waker = Arc<dyn Fn(Wake) + Send + Sync>;

/// The colours of a window of lines: the last `Colored` received for the document.
#[derive(Default)]
pub struct LineColors {
    pub first: usize,
    pub lines: Vec<Vec<Span>>,
    pub dark: bool,
    /// Bumped on every `Colored` taken in; 0 means none yet.
    pub generation: u64,
    /// The lines last asked of the service and the theme they were asked in.
    pub requested: Option<(Range<usize>, bool)>,
    /// The last answer left lines over the language's limit plain (`Colored::partial`): the
    /// first answer of a newly opened document, which the first frame takes; the full one
    /// follows.
    pub partial: bool,
}

impl LineColors {
    /// The spans of `line` in the `dark` theme, if they are known. Empty means "foreground".
    pub fn line(&self, line: usize, dark: bool) -> Option<&[Span]> {
        if self.generation == 0 || self.dark != dark || line < self.first {
            return None;
        }
        self.lines.get(line - self.first).map(Vec::as_slice)
    }

    /// Keeps the window in step with an edit until the worker answers for the new text: lines
    /// below the change move with it, the edited line keeps its colours around the edit (the
    /// typed text takes the colour it lands in), other changed lines go plain. `rel` is the
    /// edit's start in bytes from the start of `change.first_line`.
    pub fn edited(&mut self, change: &Change, rel: usize) {
        self.requested = None;
        if self.generation == 0 {
            return;
        }
        let first = change.first_line;
        let end = self.first + self.lines.len();
        if first >= end {
            return;
        }
        if first < self.first {
            if first + change.lines_before <= self.first {
                self.first = self.first.saturating_add_signed(change.line_delta());
            } else {
                // The change runs into the window from above: nothing here is known to be right.
                self.lines.clear();
            }
            self.generation += 1;
            return;
        }
        let a = first - self.first;
        let b = (a + change.lines_before).min(self.lines.len());
        let mut head = std::mem::take(&mut self.lines[a]);
        let one_line = change.lines_before == 1 && change.lines_after == 1;
        let (removed, inserted) = if one_line {
            (change.removed, change.inserted)
        } else {
            (usize::MAX / 2, 0)
        };
        shift_spans(&mut head, rel, removed, inserted);
        let mut fresh = vec![Vec::new(); change.lines_after];
        fresh[0] = head;
        self.lines.splice(a..b, fresh);
        self.generation += 1;
    }

    /// Whether every line of `lines` has colours in `dark`.
    pub fn covers(&self, lines: &Range<usize>, dark: bool) -> bool {
        self.generation > 0
            && self.dark == dark
            && lines.start >= self.first
            && lines.end <= self.first + self.lines.len()
    }
}

/// Moves a line's colour spans for an edit at byte `rel` of the line that removed `removed`
/// bytes and inserted `inserted`. Spans stay sorted and contiguous; the span the edit starts in
/// (or, at the line's end, the last one) grows over the inserted text.
fn shift_spans(spans: &mut Vec<Span>, rel: usize, removed: usize, inserted: usize) {
    let old_end = spans.last().map_or(0, |s| s.end as usize);
    let cut = rel.saturating_add(removed);
    let start = |x: usize| {
        if x <= rel {
            x
        } else if x < cut {
            rel + inserted
        } else {
            x - removed + inserted
        }
    };
    let end = |x: usize| {
        if x <= rel {
            x
        } else if x <= cut {
            rel + inserted
        } else {
            x - removed + inserted
        }
    };
    for s in spans.iter_mut() {
        let (a, b) = (start(s.start as usize), end(s.end as usize));
        s.start = a as u32;
        s.end = b.max(a) as u32;
    }
    spans.retain(|s| s.start < s.end);
    if rel >= old_end
        && let Some(last) = spans.last_mut()
        && last.end as usize == rel
    {
        last.end = (rel + inserted) as u32;
    }
}

/// The find state of one document: what the matches were computed for and where the user is.
#[derive(Default)]
pub struct FindState {
    pub text: String,
    pub options: FindOptions,
    /// Why the query cannot be searched for (a regular expression that does not compile).
    pub error: Option<String>,
    pub matches: Vec<Range<usize>>,
    pub capped: bool,
    /// A search thread is running for `text`.
    pub searching: bool,
    /// Bumped whenever the marks or a view's current match change, for the text region's
    /// signature.
    pub generation: u64,
    /// The text changed since the matches were found: they were moved with it, and a new search
    /// is due once typing pauses.
    pub stale: bool,
    cancel: Option<Arc<AtomicBool>>,
}

impl FindState {
    /// Moves the matches with an edit: those the edit touches go, later ones shift. `current` and
    /// `other` are two views' current matches (indexes into `matches`); they move with them.
    fn edited(&mut self, change: &Change, current: &mut Option<usize>, other: &mut Option<usize>) {
        self.cancel();
        self.searching = false;
        if self.text.is_empty() {
            return;
        }
        self.stale = true;
        self.generation += 1;
        let (at, cut) = (change.at, change.at + change.removed);
        let delta = change.inserted as isize - change.removed as isize;
        // A match the edit starts inside, or removes part of, is gone; one that ends where the
        // edit starts stays; one that starts at or after its end moves.
        let kept = |m: &Range<usize>| m.end <= at || m.start >= cut;
        let moved = |m: &Range<usize>| {
            if m.end > at {
                m.start.saturating_add_signed(delta)..m.end.saturating_add_signed(delta)
            } else {
                m.clone()
            }
        };
        let survivor = |cur: &Option<usize>, matches: &[Range<usize>]| {
            cur.and_then(|k| matches.get(k))
                .filter(|m| kept(m))
                .map(moved)
        };
        let (a, b) = (
            survivor(current, &self.matches),
            survivor(other, &self.matches),
        );
        self.matches.retain(kept);
        for m in &mut self.matches {
            *m = moved(m);
        }
        let index =
            |c: Option<Range<usize>>| c.and_then(|c| self.matches.iter().position(|m| *m == c));
        *current = index(a);
        *other = index(b);
    }

    fn cancel(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// The counter beside the find box; `current` is the view's current match.
    pub fn label(&self, current: Option<usize>) -> String {
        if self.error.is_some() {
            return strings::BAD_PATTERN.to_string();
        }
        if self.searching && !self.text.is_empty() {
            return strings::FIND_SEARCHING.to_string();
        }
        strings::find_label(
            self.text.is_empty(),
            current.map_or(0, |i| i + 1),
            self.matches.len(),
            self.capped,
        )
    }
}

/// A revision and caret, and the bracket pair found there.
type BracketAt = (u64, usize, Option<(usize, usize)>);

/// What belongs to one view of a document: where the carets are, what is scrolled into view,
/// which blocks are folded, the colours of the lines it shows and what it laid out last. A
/// document owns the one it shows in a single pane; see `docs/DESIGN.md`, "Two views of one
/// document".
pub struct ViewState {
    /// The key of this view's colour requests to the highlight worker (0 or 1): a document shown
    /// twice has two views and they must not answer each other's requests. It stays with the view
    /// when the panes swap.
    pub slot: u8,
    pub sel: Selection,
    /// The other selections when there are several carets, in document order. `sel` is the
    /// primary: the one the view follows and Undo puts back.
    pub extra: Vec<Selection>,
    /// The column selection being extended by keys: anchor line and column, caret line and
    /// column, and the selections it made (it goes on only while they are still the ones).
    pub column: Option<(usize, usize, usize, usize, Selection, usize)>,
    /// The folded blocks. They follow edits; a reload opens them all.
    pub folds: Folds,
    /// First visible line, fractional. With word wrap a whole number: the line whose row
    /// `top_row` is at the view's top.
    pub top: f64,
    pub top_row: usize,
    /// The part of a row a scroll left over (word wrap scrolls by whole rows).
    pub row_rest: f64,
    /// The top was put back from where the file was left ([`Ready::restore_place`]): the next
    /// layout with word wrap lowers it until the last row is no higher than the view's bottom,
    /// once. Without wrap every layout clamps the top so; with wrap scrolling goes on until the
    /// last row is at the top, and a place saved in a shorter view would open on empty space.
    pub fit_top: bool,
    /// Horizontal scroll, logical px.
    pub left: f64,
    /// The rows of wrapped lines and what they were found for: revision, view width, advances.
    pub rows: Lru<usize, crate::view::wrap::Rows>,
    pub rows_stamp: (u64, u32, u32, u32),
    pub colors: LineColors,
    /// The colours of the minimap's window, asked for apart from `colors`.
    pub map_colors: LineColors,
    /// Index into the document's `find.matches` of this view's current match.
    pub find_current: Option<usize>,
    /// The selection that was there, over more than one line, when the replace strip opened:
    /// Replace and Replace all stay inside it while `scope_on`. It follows edits, and goes when
    /// the strip closes.
    pub replace_scope: Option<Range<usize>>,
    pub scope_on: bool,
    /// The bracket pair at the caret, kept for the revision and caret it was found at.
    bracket: std::cell::Cell<Option<BracketAt>>,
    /// The right end of the widest line or chunk shaped so far, logical px.
    pub widest: f32,
    /// The view as last drawn, for keeping the caret in view between frames: lines that fit,
    /// text width, and the advances of a narrow and a wide glyph, in logical px.
    pub view_lines: f64,
    pub view_w: f32,
    pub advance: f32,
    pub wide_advance: f32,
    /// The horizontal bar's height in lines when it takes room from `view_lines` (0 without it):
    /// what drawing and colours add back, since a row may start inside the bar's band.
    pub bar_lines: f64,
    /// This document's own text needs the horizontal bar, as of the last layout; and in compare
    /// mode, the other side's does (both panes then scroll to the same limit).
    pub bar_own: bool,
    pub bar_peer: bool,
    /// Compare mode: how this document's lines sit in the aligned rows of the comparison, with
    /// filler rows opposite the other side's extra lines. `None` otherwise (nearly always).
    pub align: Option<crate::compare::Align>,
}

impl ViewState {
    /// A second view that starts where this one is: the same carets, scroll and folds, no
    /// colours yet, and the other request key.
    pub fn twin_of(&self) -> ViewState {
        ViewState {
            slot: 1 - self.slot.min(1),
            sel: self.sel,
            extra: self.extra.clone(),
            folds: self.folds.clone(),
            top: self.top,
            top_row: self.top_row,
            row_rest: self.row_rest,
            left: self.left,
            find_current: self.find_current,
            replace_scope: self.replace_scope.clone(),
            scope_on: self.scope_on,
            view_lines: self.view_lines,
            view_w: self.view_w,
            advance: self.advance,
            wide_advance: self.wide_advance,
            ..ViewState::new()
        }
    }

    /// A view for the text read again: it keeps the caret's line and column, the scroll and the
    /// geometry of `old`, which was a view of `old_buf`; selections, folds and the rest start
    /// over. `align` is taken from `old`.
    fn carried(old: &mut ViewState, old_buf: &Buffer, new_buf: &Buffer) -> ViewState {
        let pos: Position = old_buf.position(old.sel.caret);
        let caret = new_buf.snap_to_grapheme(new_buf.offset(pos));
        ViewState {
            slot: old.slot,
            sel: Selection::at(caret),
            top: old.top,
            top_row: old.top_row,
            align: old.align.take(),
            left: old.left,
            view_lines: old.view_lines,
            view_w: old.view_w,
            advance: old.advance,
            wide_advance: old.wide_advance,
            ..ViewState::new()
        }
    }

    /// The bracket at the caret and its partner, as byte offsets, when nothing is selected;
    /// `revision` is the text's.
    pub fn brackets(&self, buf: &Buffer, revision: u64) -> Option<(usize, usize)> {
        if !self.sel.range().is_empty() {
            return None;
        }
        let caret = self.sel.caret;
        if let Some((r, c, found)) = self.bracket.get()
            && (r, c) == (revision, caret)
        {
            return found;
        }
        let found =
            mdedit_core::bracket::matching(buf.rope(), caret, mdedit_core::limits::BRACKET_SCAN);
        self.bracket.set(Some((revision, caret, found)));
        found
    }

    /// The range Replace is limited to now: the kept selection while its toggle is on.
    pub fn scope(&self) -> Option<Range<usize>> {
        self.replace_scope.clone().filter(|_| self.scope_on)
    }

    /// Opens the folds a caret is in: a caret is never on a line that does not show.
    fn unfold_carets(&mut self, buf: &Buffer) {
        if self.folds.is_empty() {
            return;
        }
        let len = buf.len_bytes();
        for k in 0..=self.extra.len() {
            let caret = self.extra.get(k).map_or(self.sel.caret, |s| s.caret);
            let line = buf.line_of(caret.min(len));
            self.folds.reveal(line);
        }
    }

    /// Takes this view, which is not the one that was edited, through `change`: its carets and
    /// selections, the line at its top (`top_at` is that line's start in the old text), its
    /// replace range, folds and colours follow the text; it does not scroll to show anything.
    /// `buf` is the text after the edit.
    fn follow(&mut self, change: &Change, buf: &Buffer, top_at: Option<usize>) {
        let len = buf.len_bytes();
        let map = |p: usize| buf.snap_to_grapheme(change.map_offset(p).min(len));
        let goal = self.sel.goal_col;
        self.sel = Selection {
            anchor: map(self.sel.anchor),
            caret: map(self.sel.caret),
            goal_col: goal,
        };
        for e in &mut self.extra {
            *e = Selection {
                anchor: map(e.anchor),
                caret: map(e.caret),
                goal_col: e.goal_col,
            };
        }
        // The column selection under way is of the old text.
        self.column = None;
        if let Some(at) = top_at
            && self.top.is_finite()
            && self.top >= 0.0
        {
            let line = buf.line_of(change.map_offset(at).min(len));
            self.top = line as f64 + (self.top - self.top.floor());
        }
        let rel = change.at.saturating_sub(buf.line_start(change.first_line));
        self.colors.edited(change, rel);
        self.map_colors.edited(change, rel);
        self.folds.shift(change);
        if let Some(scope) = self.replace_scope.take() {
            self.replace_scope = Some(map_scope(scope, change));
        }
        self.unfold_carets(buf);
    }

    fn new() -> ViewState {
        ViewState {
            slot: 0,
            sel: Selection::at(0),
            extra: Vec::new(),
            column: None,
            folds: Folds::default(),
            top: 0.0,
            top_row: 0,
            row_rest: 0.0,
            fit_top: false,
            left: 0.0,
            rows: Lru::new(crate::view::wrap::ROW_CACHE),
            rows_stamp: (0, 0, 0, 0),
            colors: LineColors::default(),
            map_colors: LineColors::default(),
            find_current: None,
            replace_scope: None,
            scope_on: false,
            bracket: std::cell::Cell::new(None),
            widest: 0.0,
            view_lines: 30.0,
            view_w: 800.0,
            advance: 7.7,
            wide_advance: 14.0,
            bar_lines: 0.0,
            bar_own: false,
            bar_peer: false,
            align: None,
        }
    }
}

pub struct Ready {
    pub buffer: Buffer,
    /// The document revision this text was loaded at. A reload bumps the document's revision at
    /// once but keeps drawing this text until the new one arrives, so layouts are keyed by this.
    pub revision: u64,
    /// The most recent document revision that changed the text or installed a load.
    pub text_revision: u64,
    pub info: FileInfo,
    /// Undo and redo, and whether the text differs from the file.
    pub history: History,
    pub language: Option<Language>,
    /// The language was chosen for this file (the status bar's language field) over the one its
    /// name and first line give; kept with the file's place ([`crate::places`]).
    pub language_set: bool,
    /// The AI made this document Markdown (`App::ai_made_markdown`): the undo state from before
    /// that change and the language it had then. Undone back to that state, the switch goes
    /// ([`Docs::drop_undone_switches`]).
    pub ai_switch: Option<(u64, Option<Language>)>,
    /// The language exists and the file is within its limits: the service colours it.
    pub colourable: bool,
    /// The view of the pane that has the keyboard (or the only one).
    pub view: ViewState,
    /// The view of the pane without the keyboard, when the document is shown in both panes.
    /// Moving the keyboard to that pane swaps the two.
    pub twin: Option<Box<ViewState>>,
    /// Bookmarked lines, sorted. They follow edits and a reload, and are gone when the tab
    /// closes.
    pub bookmarks: Vec<usize>,
    /// The bookmarks that "Cut bookmarked lines" and "Delete bookmarked lines" took away, with the
    /// id of the undo step that did it ([`History::state`] after it): undoing that step brings
    /// them back. The newest last, a few kept.
    pub bookmark_undo: Vec<(u64, Vec<usize>)>,
    /// The typing help for this document's language, the preferences and `detected`.
    pub assist: Assist,
    /// The indentation the text shows ([`mdedit_core::indent::detect`]), found when the text was
    /// loaded or put back, never while typing. `assist.indent` is this when the preferences ask
    /// for detection, else their own unit.
    pub detected: Option<typing::Indent>,
    /// Word wrap is on (`Docs::wrap`, copied here before each frame).
    pub wrap: bool,
    pub find: FindState,
    /// Chunk indexes of long lines, per line, the most recently used
    /// [`CHUNK_INDEXES`](crate::view::CHUNK_INDEXES). A reload makes a new `Ready`, so they are
    /// per revision.
    pub chunks: Lru<usize, ChunkIndex>,
    /// The text cannot be edited (the saved copy of a comparison).
    pub read_only: bool,
}

impl Ready {
    /// Every selection in document order, and which of them is the primary.
    pub fn all_sels(&self) -> (Vec<Selection>, usize) {
        let at = self
            .view
            .extra
            .partition_point(|s| s.range().start < self.view.sel.range().start);
        let mut v = self.view.extra.clone();
        v.insert(at, self.view.sel);
        (v, at)
    }

    /// Takes selections in document order: the primary and the others.
    pub fn set_sels(&mut self, mut list: Vec<Selection>, primary: usize) {
        if list.is_empty() {
            return;
        }
        self.view.sel = list.remove(primary.min(list.len() - 1));
        self.view.extra = list;
    }

    /// Adds a caret at `offset`, which becomes the primary.
    pub fn add_caret(&mut self, offset: usize) {
        let (mut list, _) = self.all_sels();
        list.push(Selection::at(offset));
        let (list, primary) = multi::normalize(&self.buffer, &list, list.len() - 1);
        self.set_sels(list, primary);
    }

    /// Removes the caret or selection at `offset` ([`multi::remove_at`]). `false` when there is
    /// none there or it is the only one.
    pub fn remove_caret(&mut self, offset: usize) -> bool {
        let (list, at) = self.all_sels();
        let Some((list, primary)) = multi::remove_at(&list, at, offset) else {
            return false;
        };
        self.set_sels(list, primary);
        self.view.column = None;
        true
    }

    /// "Select next occurrence": see [`multi::select_next`]. `false` when there is nothing to select.
    pub fn select_next(&mut self) -> bool {
        let (list, at) = self.all_sels();
        let Some((list, primary)) = multi::select_next(&self.buffer, &list, at) else {
            return false;
        };
        self.set_sels(list, primary);
        self.view.column = None;
        crate::view::reveal(self, self.view.sel.caret, false);
        true
    }

    /// The column selection between two (line, visual column) corners; the caret's is the
    /// primary.
    pub fn select_column(&mut self, anchor: (usize, usize), caret: (usize, usize)) {
        let (list, primary) = multi::column(
            &self.buffer,
            anchor.0,
            anchor.1,
            caret.0,
            caret.1,
            crate::live::tab_width(),
        );
        self.set_sels(list, primary);
        self.view.column = Some((
            anchor.0,
            anchor.1,
            caret.0,
            caret.1,
            self.view.sel,
            self.view.extra.len(),
        ));
    }

    /// The line and visual column of an offset (a wide character is two columns), the corners a
    /// column selection is made of. Lines are the document's, wrapped or not.
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        (
            self.buffer.line_of(offset),
            multi::visual_col(&self.buffer, offset, crate::live::tab_width()),
        )
    }

    /// Extends the column selection by keys: `lines` down and `cols` right. It starts from the
    /// primary selection when no column selection is being made.
    pub fn extend_column(&mut self, lines: isize, cols: isize) {
        let going = self
            .view
            .column
            .filter(|c| (c.4, c.5) == (self.view.sel, self.view.extra.len()));
        let (al, ac, cl, cc) = match going {
            Some(c) => (c.0, c.1, c.2, c.3),
            None => {
                let (a, c) = (
                    self.line_col(self.view.sel.anchor),
                    self.line_col(self.view.sel.caret),
                );
                (a.0, a.1, c.0, c.1)
            }
        };
        let last = self.buffer.len_lines().saturating_sub(1);
        let cl = cl.saturating_add_signed(lines).min(last);
        let cc = cc.saturating_add_signed(cols);
        self.select_column((al, ac), (cl, cc));
    }

    /// Lines show wrapped: word wrap is on and no line is too long for it.
    pub fn wrapped(&self) -> bool {
        self.wrap && self.info.longest_line_chars <= crate::view::wrap::WRAP_LINE_MAX
    }

    /// The bracket at the caret and its partner, as byte offsets, when nothing is selected.
    pub fn brackets(&self) -> Option<(usize, usize)> {
        self.view.brackets(&self.buffer, self.revision)
    }

    /// The selection when it is one whole word on one line: its other occurrences are marked.
    pub fn twin_word(&self) -> Option<String> {
        let sel = self.view.sel.range();
        if sel.is_empty() || sel.len() > mdedit_core::limits::TWIN_WORD_MAX {
            return None;
        }
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        let mut word = String::new();
        self.buffer.text(sel.clone(), &mut word);
        if !word.chars().all(word_char) {
            return None;
        }
        // Whole: no word character touches it on either side.
        let rope = self.buffer.rope();
        let (a, b) = (rope.byte_to_char(sel.start), rope.byte_to_char(sel.end));
        let before = a.checked_sub(1).map(|i| rope.char(i));
        let after = (b < rope.len_chars()).then(|| rope.char(b));
        (!before.is_some_and(word_char) && !after.is_some_and(word_char)).then_some(word)
    }

    /// Puts unsaved text back over the text just read, as one edit: Undo gives the file's text.
    fn put_back(&mut self, text: &str) {
        if self.info.lossy {
            return;
        }
        let all = mdedit_core::selection::select_all(&self.buffer);
        let out = edit::insert(&mut self.buffer, &mut self.history, all, text);
        if let Some(change) = out.change {
            self.info.eol.apply(&change.eol_removed, &change.eol_added);
        }
        self.history.seal();
        self.view.sel = Selection::at(0);
        self.detected = mdedit_core::indent::detect(&self.buffer);
    }

    /// Takes the encoding a recovery copy names, when it differs from the one the file was read
    /// in and the text can be written in it. True when it changed (the tab is then modified).
    pub fn recovered_encoding(&mut self, label: &str) -> bool {
        let Some(encoding) = mdedit_core::recovery::encoding_from_label(label) else {
            return false;
        };
        if self.info.lossy
            || self.info.encoding == encoding
            || save::first_unencodable(self.buffer.rope(), encoding).is_some()
        {
            return false;
        }
        self.info.encoding = encoding;
        true
    }

    /// Keeps what hangs on the text in step with an edit.
    fn changed(&mut self, change: &Change, twin_top: Option<usize>) {
        self.info.eol.apply(&change.eol_removed, &change.eol_added);
        let rel = change
            .at
            .saturating_sub(self.buffer.line_start(change.first_line));
        self.view.colors.edited(change, rel);
        self.view.map_colors.edited(change, rel);
        let mut none = None;
        let twin_current = self
            .twin
            .as_deref_mut()
            .map_or(&mut none, |t| &mut t.find_current);
        self.find
            .edited(change, &mut self.view.find_current, twin_current);
        self.chunks.clear();
        lines::shift_marks(&mut self.bookmarks, change);
        self.view.folds.shift(change);
        if let Some(scope) = self.view.replace_scope.take() {
            self.view.replace_scope = Some(map_scope(scope, change));
        }
        // The other view only follows: its carets, its top line and what hangs on them move
        // with the text.
        if let Some(twin) = self.twin.as_deref_mut() {
            twin.follow(change, &self.buffer, twin_top);
        }
    }

    /// Keeps the bookmarks of the lines that Cut and Delete bookmarked lines remove: the step
    /// that did it remembers them, undoing it puts them back beside any set since, and redoing it
    /// takes them away again. `state_before` is the history's state before the edit.
    fn bookmarks_after(
        &mut self,
        op: &EditOp,
        state_before: u64,
        marks_before: Option<Vec<usize>>,
    ) {
        const KEPT: usize = 16;
        let now = self.history.state();
        match op {
            EditOp::DeleteBookmarked => {
                if let Some(marks) = marks_before {
                    self.bookmark_undo.push((now, marks));
                    if self.bookmark_undo.len() > KEPT {
                        self.bookmark_undo.remove(0);
                    }
                }
            }
            EditOp::Undo => {
                if let Some((_, marks)) = self
                    .bookmark_undo
                    .iter()
                    .find(|(id, _)| *id == state_before)
                {
                    self.bookmarks.extend(marks.iter().copied());
                    self.bookmarks.sort_unstable();
                    self.bookmarks.dedup();
                    let last = self.buffer.len_lines().saturating_sub(1);
                    self.bookmarks.retain(|&m| m <= last);
                }
            }
            EditOp::Redo if self.bookmark_undo.iter().any(|(id, _)| *id == now) => {
                self.bookmarks.clear();
            }
            _ => {}
        }
    }

    /// Where the other view's top line starts in the text as it is now, before an edit.
    fn twin_top_offset(&self) -> Option<usize> {
        let t = self.twin.as_deref()?;
        Some(self.buffer.line_start(t.top.max(0.0).floor() as usize))
    }

    /// Swaps the view of the pane that has the keyboard with the other pane's, when there is one.
    /// True when it did. Anything that works on the other pane swaps before and after.
    pub fn swap_views(&mut self) -> bool {
        match self.twin.as_deref_mut() {
            Some(twin) => {
                std::mem::swap(&mut self.view, twin);
                true
            }
            None => false,
        }
    }

    /// The matches that count: indexes into `find.matches` of all of them, or, with "in
    /// selection" on, of those inside the kept range. Everything the strip shows (the counter,
    /// the marks, the current match, the minimap's marks) goes by this window.
    pub fn match_window(&self) -> Range<usize> {
        let m = &self.find.matches;
        match self.scope() {
            None => 0..m.len(),
            Some(s) => {
                let lo = m.partition_point(|x| x.start < s.start);
                let hi = m.partition_point(|x| x.end <= s.end).max(lo);
                lo..hi
            }
        }
    }

    /// The counter beside the find box, for the matches that count.
    pub fn find_label(&self) -> String {
        let f = &self.find;
        if self.scope().is_none() || f.text.is_empty() || f.error.is_some() || f.searching {
            return f.label(self.view.find_current);
        }
        let w = self.match_window();
        if w.is_empty() {
            return strings::FIND_NO_MATCHES_IN_SELECTION.to_string();
        }
        let at = self
            .view
            .find_current
            .filter(|k| w.contains(k))
            .map_or(0, |k| k - w.start + 1);
        strings::find_label(false, at, w.len(), f.capped)
    }

    /// With a range on, the current match is one inside it: when it is not, the first inside
    /// the range from the caret (or the first of the range).
    pub fn fit_current_to_scope(&mut self) {
        if self.scope().is_none() {
            return;
        }
        let w = self.match_window();
        if self.view.find_current.is_some_and(|k| w.contains(&k)) {
            return;
        }
        let from = self.view.sel.range().start;
        let k = find::first_at_or_after(&self.find.matches, from);
        self.view.find_current = if w.is_empty() {
            None
        } else if w.contains(&k) {
            Some(k)
        } else {
            Some(w.start)
        };
        self.find.generation += 1;
    }

    /// The range Replace is limited to now: the kept selection while its toggle is on.
    pub fn scope(&self) -> Option<Range<usize>> {
        self.view.scope()
    }

    /// Opens the folds a caret is in: a caret is never on a line that does not show.
    pub fn unfold_carets(&mut self) {
        self.view.unfold_carets(&self.buffer);
    }

    /// After folding: one caret, on a line that shows (the end of the fold's first line when
    /// it was inside), and in view.
    fn caret_out_of_folds(&mut self) {
        let line = self.buffer.line_of(self.view.sel.caret);
        let inside = self.view.folds.is_hidden(line);
        if inside || !self.view.extra.is_empty() {
            self.history.seal();
            self.view.extra.clear();
            self.view.column = None;
        }
        if inside {
            let at = self.buffer.line_range(self.view.folds.shown(line)).end;
            self.view.sel = Selection::at(at);
        }
        let caret = self.view.sel.caret;
        crate::view::reveal(self, caret, false);
    }

    /// Opens the fold the caret's line heads, or else folds the block the line heads or is
    /// in. False when the line is in no block.
    pub fn toggle_fold(&mut self) -> bool {
        let line = self.buffer.line_of(self.view.sel.caret);
        if self.view.folds.unfold(line) {
            return true;
        }
        let Some((header, end)) = fold::block_at(&self.buffer, line, crate::live::tab_width())
        else {
            return false;
        };
        if !self.view.folds.fold(header, end) {
            return false;
        }
        self.caret_out_of_folds();
        true
    }

    /// A click on a line's fold chevron or box: opens the fold the line heads, or else folds
    /// the block it heads (not the block around it). False when it does neither.
    pub fn toggle_fold_at(&mut self, line: usize) -> bool {
        if line >= self.buffer.len_lines() {
            return false;
        }
        if self.view.folds.unfold(line) {
            return true;
        }
        let Some(end) = fold::block_end(&self.buffer, line, crate::live::tab_width()) else {
            return false;
        };
        if !self.view.folds.fold(line, end) {
            return false;
        }
        self.caret_out_of_folds();
        true
    }

    /// Folds every block that starts at the left margin. The number folded, and whether the
    /// document has more lines than were looked at.
    pub fn fold_all(&mut self) -> (usize, bool) {
        let (blocks, more) = fold::top_blocks(&self.buffer, crate::live::tab_width());
        let mut n = 0;
        for (header, end) in blocks {
            n += self.view.folds.fold(header, end) as usize;
        }
        self.caret_out_of_folds();
        (n, more)
    }

    /// Opens every fold, keeping the caret in view.
    pub fn unfold_all(&mut self) {
        self.view.folds.clear();
        let caret = self.view.sel.caret;
        crate::view::reveal(self, caret, false);
    }

    /// Sets or removes the bookmark of the caret's line.
    pub fn toggle_bookmark(&mut self) {
        let line = self.buffer.line_of(self.view.sel.caret);
        self.toggle_bookmark_at(line);
    }

    /// Sets or removes the bookmark of `line` (a click in the gutter).
    pub fn toggle_bookmark_at(&mut self, line: usize) {
        match self.bookmarks.binary_search(&line) {
            Ok(k) => {
                self.bookmarks.remove(k);
            }
            Err(k) => self.bookmarks.insert(k, line),
        }
    }

    /// The bookmarked line after the caret's (before it when not `forward`), going round at
    /// the document's ends.
    pub fn bookmark_from_caret(&self, forward: bool) -> Option<usize> {
        let line = self.buffer.line_of(self.view.sel.caret);
        let marks = &self.bookmarks;
        if forward {
            let k = marks.partition_point(|&m| m <= line);
            marks.get(k).or(marks.first()).copied()
        } else {
            let k = marks.partition_point(|&m| m < line);
            k.checked_sub(1).map(|k| marks[k]).or(marks.last().copied())
        }
    }

    fn new(loaded: Loaded, language: Option<Language>, revision: u64) -> Ready {
        let detected = mdedit_core::indent::detect(&loaded.buffer);
        Ready {
            buffer: loaded.buffer,
            revision,
            text_revision: revision,
            info: loaded.info,
            history: History::new(),
            language,
            language_set: false,
            ai_switch: None,
            colourable: false,
            view: ViewState::new(),
            twin: None,
            bookmarks: Vec::new(),
            bookmark_undo: Vec::new(),
            assist: Prefs::default().assist_for(language.map_or("", Language::name), detected),
            detected,
            wrap: false,
            find: FindState::default(),
            chunks: Lru::new(crate::view::CHUNK_INDEXES),
            read_only: false,
        }
    }

    /// Makes the typing help from `prefs`, this language and the detected indentation.
    fn set_assist(&mut self, prefs: &Prefs) {
        let name = self.language.map_or("", Language::name);
        self.assist = prefs.assist_for(name, self.detected);
    }

    /// Puts the caret at a line and column, both from 1 and clamped to the text, and shows it.
    pub fn go_to(&mut self, line: usize, col: usize) {
        let line = line.clamp(1, self.buffer.len_lines().max(1)) - 1;
        let range = self.buffer.line_range(line);
        let at = (range.start + col.saturating_sub(1)).min(range.end);
        let at = self.buffer.snap_to_grapheme(at).min(range.end);
        self.history.seal();
        self.view.extra.clear();
        self.view.sel = Selection::at(at);
        crate::view::reveal(self, at, true);
    }

    /// Where the caret is and which line is at the top of the view, for the next time the
    /// file is read ([`crate::places`]).
    pub fn place(&self) -> crate::places::Place {
        let pos = self.buffer.position(self.view.sel.caret);
        crate::places::Place {
            line: pos.line,
            col: pos.col,
            top: self.view.top.max(0.0) as usize,
            lang: self
                .language_set
                .then(|| crate::languages::name_of(self.language)),
        }
    }

    /// Puts the caret and the scroll back where the file was left, as far as the text still
    /// has them (it may have changed since). The view keeps the caret in sight when it is laid
    /// out, so a top that no longer shows the caret gives way to it.
    pub fn restore_place(&mut self, place: crate::places::Place) {
        let last = self.buffer.len_lines().saturating_sub(1);
        let pos = mdedit_core::buffer::Position {
            line: place.line.min(last),
            col: place.col,
        };
        let at = self.buffer.snap_to_grapheme(self.buffer.offset(pos));
        self.view.extra.clear();
        self.view.sel = Selection::at(at);
        self.view.top = place.top.min(last) as f64;
        self.view.top_row = 0;
        self.view.row_rest = 0.0;
        self.view.fit_top = true;
    }

    /// Selects `range` as far as the text has it: a range found in the file as it was read
    /// some time ago, which the text may no longer reach.
    pub fn select_clamped(&mut self, range: Range<usize>) {
        let len = self.buffer.len_bytes();
        let start = self.buffer.snap_to_grapheme(range.start.min(len));
        let end = self.buffer.snap_to_grapheme(range.end.min(len)).max(start);
        self.history.seal();
        self.select_and_reveal(start..end);
    }

    /// Selects `range` (caret at its end) and brings it into view, centred if it was off screen.
    pub fn select_and_reveal(&mut self, range: Range<usize>) {
        self.view.extra.clear();
        self.view.sel = Selection {
            anchor: range.start,
            caret: range.end,
            goal_col: None,
        };
        crate::view::reveal(self, range.start, true);
        crate::view::reveal(self, range.end, true);
    }
}

/// A new draft id: different from every other with all the likelihood of 64 bits of the clock
/// and a counter mixed.
pub fn new_draft_id() -> u64 {
    use std::sync::atomic::AtomicU64;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    // SplitMix64 over the clock and the count; never 0.
    let mut z = nanos ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(std::process::id()) << 32;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)).max(1)
}

/// The unsaved text a `restore` file holds: a backup is the text itself, a recovery copy has a
/// header before it. `Ok(None)` when there is no such text (the file is gone, or is not a whole
/// copy); `Err` when the file is there and cannot be read now (another program has it open).
fn read_restore(path: &Path) -> std::io::Result<Option<String>> {
    if path
        .extension()
        .is_some_and(|e| e == mdedit_core::recovery::EXTENSION)
    {
        mdedit_core::recovery::read_checked(path).map(|r| r.map(|(_, text)| text))
    } else {
        match std::fs::read(path) {
            Ok(bytes) => Ok(String::from_utf8(bytes).ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

pub enum DocState {
    /// A restored tab not shown yet.
    Pending,
    Loading,
    Ready(Box<Ready>),
    Failed(String),
}

/// What a recovery copy says about the file it came from, kept until the text is put back.
pub struct Recovered {
    /// The file's size and time when the copy was made; the file now being different keeps both.
    pub base: Option<FileStamp>,
    /// The encoding the copy names.
    pub encoding: String,
}

/// How to check the range of a search result once the document has loaded.
pub(crate) enum MatchSource {
    Disk(mdedit_core::search::FileText),
    Buffer(Box<Query>),
}

pub struct Doc {
    pub id: DocId,
    /// The file, or `None` for a new document that has not been saved yet.
    pub path: Option<PathBuf>,
    /// The number in the name of a new document ("Untitled 2"); 0 once it has a file.
    pub untitled: u32,
    pub revision: u64,
    pub state: DocState,
    /// The file is not on disk: gone since it was read (the tab keeps the text last read), or
    /// never there (the tab shows why it could not be opened).
    pub missing: bool,
    /// The file changed on disk while the text had unsaved changes, so it was not reloaded.
    pub changed_on_disk: bool,
    /// The user chose not to save these changes while closing; cleared by the next edit or when
    /// the close is cancelled.
    pub discard: bool,
    /// A range to select once the text is read: a result of "Find in files" was opened.
    pending_select: Option<(Range<usize>, Option<MatchSource>)>,
    /// A line and column (from 1) to put the caret at once the text is read: a request from the
    /// other application arrived before it was.
    pub pending_goto: Option<(usize, usize)>,
    /// The file holding the unsaved text this tab had when the window last closed; it replaces
    /// the file's text once that is read.
    pub restore: Option<PathBuf>,
    /// Set with `restore` when that file is a recovery copy.
    pub recovered: Option<Recovered>,
    /// The session backup of the same draft, older than the recovery copy in `restore`: put back
    /// in its place when the copy's text cannot be read, and kept until one of them is.
    pub fallback: Option<PathBuf>,
    /// The draft's id: the same in its session backup and its recovery copy, whatever the tab is
    /// called by then (a file gone, an untitled number taken).
    pub draft: u64,
    /// The encoding the user chose to read the file as; every load of this tab uses it.
    pub forced: Option<Encoding>,
    /// The encoding to save in was changed since the file was read or written.
    pub encoding_changed: bool,
    /// The lossy- or binary-file toast was shown for this document.
    lossy_toasted: bool,
    /// Bytes read and total, written by the load thread.
    progress: Arc<(AtomicU64, AtomicU64)>,
    cancel: Option<Arc<AtomicBool>>,
    /// A name that stands for the file's (a read-only copy made for a comparison).
    pub title: Option<String>,
    /// Pinned: kept at the left with the other pinned tabs, and closed only once unpinned
    /// (Close other tabs and Close all tabs pass it by). Kept in the session.
    pub pinned: bool,
    /// The day of use the tab was last shown on ([`mdshared_ui::stale`]).
    pub seen: u32,
    /// How long the tab has shown in a focused window, in milliseconds, added up across runs
    /// (`focus` in the session); `None` for a file the session has no count for (from before
    /// the count, so never left out for it). See [`Docs::focus_tick`].
    pub focus_ms: Option<u64>,
}

impl pins::Pinnable for Doc {
    fn pinned(&self) -> bool {
        self.pinned
    }
    fn set_pinned(&mut self, on: bool) {
        self.pinned = on;
    }
}

impl Doc {
    /// How the session names this tab: its file, or the number of a new document.
    pub fn pin(&self) -> Option<crate::session::Pin> {
        use crate::session::Pin;
        match &self.path {
            Some(path) => Some(Pin::File(path.clone())),
            None => (self.untitled > 0).then_some(Pin::Untitled(self.untitled)),
        }
    }

    fn new(id: DocId, path: PathBuf) -> Doc {
        Doc {
            id,
            path: Some(path),
            untitled: 0,
            revision: 0,
            state: DocState::Pending,
            missing: false,
            changed_on_disk: false,
            discard: false,
            pending_select: None,
            pending_goto: None,
            restore: None,
            recovered: None,
            fallback: None,
            draft: new_draft_id(),
            forced: None,
            encoding_changed: false,
            lossy_toasted: false,
            progress: Arc::new((AtomicU64::new(0), AtomicU64::new(0))),
            cancel: None,
            title: None,
            pinned: false,
            seen: 0,
            focus_ms: Some(0),
        }
    }

    pub fn progress(&self) -> (u64, u64) {
        (
            self.progress.0.load(Ordering::Relaxed),
            self.progress.1.load(Ordering::Relaxed),
        )
    }

    /// A load job is running (the first load, or a reload behind a `Ready` text).
    pub fn is_loading(&self) -> bool {
        self.cancel.is_some()
    }

    pub fn ready(&self) -> Option<&Ready> {
        match &self.state {
            DocState::Ready(r) => Some(r),
            _ => None,
        }
    }

    pub fn ready_mut(&mut self) -> Option<&mut Ready> {
        match &mut self.state {
            DocState::Ready(r) => Some(r),
            _ => None,
        }
    }

    /// The text is read and its language is Markdown.
    pub fn is_markdown(&self) -> bool {
        self.ready().is_some_and(|r| r.assist.markdown)
    }

    /// The "deleted or moved, showing the text last read" banner: only over text that was read.
    pub fn shows_gone_banner(&self) -> bool {
        self.missing && self.ready().is_some()
    }

    /// The name of the session backup this tab still waits to put back, if it is one.
    pub fn waiting_backup(&self) -> Option<String> {
        // The backup itself, or the one held as the fallback of a recovery copy.
        let name = |p: &PathBuf| {
            let f = p.file_name()?.to_str()?;
            Unsaved::is_file_name(f).then(|| f.to_string())
        };
        self.restore
            .as_ref()
            .and_then(name)
            .or_else(|| self.fallback.as_ref().and_then(name))
    }

    /// What the session's pruning of stale backups needs to know of this tab.
    pub fn tab_state(&self) -> TabState<'_> {
        TabState {
            path: self.path.as_deref(),
            untitled: self.untitled,
            modified: self.has_changes(),
            waiting: self.waiting_backup(),
            draft: self.draft,
        }
    }

    /// The text has changes that are not in the file (also unsaved text still to be put back),
    /// and they were not given up ("Don't save" in a close or exit that is still asking).
    pub fn modified(&self) -> bool {
        !self.discard && self.has_changes()
    }

    /// The text has changes that are not in the file, given up on or not. What keeps them safe
    /// (the recovery copy, the session's backup, no reload over them) goes by this: a "Don't
    /// save" holds only once the close or exit it answered goes through, and a Cancel after it
    /// takes it back (audit 2).
    pub fn has_changes(&self) -> bool {
        self.restore.is_some()
            || self.encoding_changed
            || self.ready().is_some_and(|r| r.history.is_modified())
    }

    /// The banner over the text, if any.
    pub fn banner(&self) -> Option<&'static str> {
        if self.shows_gone_banner() {
            Some(strings::FILE_GONE)
        } else if self.changed_on_disk && self.ready().is_some() {
            Some(strings::FILE_CHANGED)
        } else {
            None
        }
    }

    /// The name with the unsaved mark, for the window title.
    pub fn title(&self) -> String {
        if self.modified() {
            format!("{}{}", strings::MODIFIED_MARK, self.name())
        } else {
            self.name()
        }
    }

    pub fn name(&self) -> String {
        if let Some(title) = &self.title {
            return title.clone();
        }
        let Some(path) = &self.path else {
            return strings::untitled(self.untitled);
        };
        path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    fn cancel_load(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
    }
}

pub struct LoadDone {
    pub doc: DocId,
    pub revision: u64,
    pub result: Result<(Loaded, Option<Language>), LoadError>,
}

pub enum FindKind {
    All(Matches),
    /// One match from `find_next`, past the kept ones.
    Next(Option<Range<usize>>),
}

pub struct FindDone {
    pub doc: DocId,
    pub revision: u64,
    pub text: String,
    pub options: FindOptions,
    pub kind: FindKind,
}

/// Moves `from` to `to`, never replacing a file at `to` (`AlreadyExists` then): a file that
/// appears there between a look and the move is not lost.
#[cfg(windows)]
pub(crate) fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let (f, t) = (wide(from), wide(to));
    // No MOVEFILE_REPLACE_EXISTING: the move fails when `to` exists.
    // SAFETY: both are NUL-terminated wide strings that live across the call.
    if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Let the filesystem arbitrate collisions, including on case-sensitive volumes.
#[cfg(unix)]
pub(crate) fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live across the call.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileIdentity(u64, u64);

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileIdentity(u64, [u8; 16]);

#[cfg(unix)]
pub(crate) fn file_identity(file: &std::fs::File) -> std::io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(FileIdentity(meta.dev(), meta.ino()))
}

#[cfg(windows)]
pub(crate) fn file_identity(file: &std::fs::File) -> std::io::Result<FileIdentity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
    };
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the open handle and the correctly sized output remain valid across the call.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(FileIdentity(
        info.VolumeSerialNumber,
        info.FileId.Identifier,
    ))
}

pub(crate) fn path_identity(path: &Path) -> std::io::Result<FileIdentity> {
    file_identity(&crate::library_pane::open_regular(path)?.0)
}

pub(crate) fn same_file_identity(a: &Path, b: &Path) -> std::io::Result<bool> {
    Ok(path_identity(a)? == path_identity(b)?)
}

/// A name that says Markdown: `.md` or `.markdown`.
pub(crate) fn is_markdown_name(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// How much of the first line the language lookup sees: enough for a shebang or a mode line.
const FIRST_LINE_BYTES: usize = 1024;

/// The document's language from its path and the start of its first line, worked out on the
/// load thread. Only the first `FIRST_LINE_BYTES` are copied, so a file that is one long line is
/// not copied whole beside its rope, and syntect's first-line patterns run over that much only.
fn language_of(path: &Path, buffer: &Buffer) -> Option<Language> {
    let mut first = String::new();
    if buffer.len_lines() > 0 {
        let range = buffer.line_range(0);
        let end = buffer.snap_to_grapheme(range.end.min(range.start + FIRST_LINE_BYTES));
        buffer.text(range.start..end, &mut first);
    }
    Language::for_path(path, &first)
}

/// Runs one load. Shared by the thread and the synchronous `--shot` path.
fn run_load(
    path: &Path,
    opts: &LoadOptions,
    progress: &(AtomicU64, AtomicU64),
    cancel: &AtomicBool,
    report: &dyn Fn(),
) -> Result<(Loaded, Option<Language>), LoadError> {
    let loaded = load::load_path(
        path,
        opts,
        &|done, total| {
            progress.0.store(done, Ordering::Relaxed);
            progress.1.store(total, Ordering::Relaxed);
            report();
        },
        cancel,
    )?;
    let language = language_of(path, &loaded.buffer);
    Ok((loaded, language))
}

/// One editing command for [`Docs::edit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditOp<'a> {
    /// Replaces the selection (typing; empty text deletes the selection).
    Insert(&'a str),
    /// Clipboard text: its line breaks become the document's.
    Paste(&'a str),
    Newline,
    Backspace,
    Delete,
    WordLeft,
    WordRight,
    Indent,
    Outdent,
    Undo,
    Redo,
    DuplicateLines,
    /// Down when true.
    MoveLines(bool),
    DeleteLines,
    /// Removes the bookmarked lines.
    DeleteBookmarked,
    /// With the language's line comment.
    ToggleComment,
    /// Upper case when true.
    Case(bool),
    TrimTrailing,
    TabsToSpaces,
    SortLines(lines::SortOrder),
    ReverseLines,
    UniqueLines,
    JoinLines,
    /// Markdown: wraps the selection in this marker, or takes it off.
    MdWrap(&'static str),
    /// Markdown: one heading level up (none, 1 to 6, none) for the lines.
    MdHeading,
    /// Markdown: `[text](url)` from the selection.
    MdLink,
    /// Markdown: lines up the pipe table the caret is in.
    MdTable,
    /// Markdown: a row or column command on the pipe table the caret is in.
    MdTableOp(table::TableOp),
    /// Markdown: the lines become headings of this level, or stop being ones.
    MdHeadingLevel(u8),
    /// Markdown: the lines become items of this list, or stop being ones.
    MdList(blocks::ListKind),
    /// Markdown: the lines go in a block quote, or out of one.
    MdQuote,
    /// Markdown: the alert around the caret steps to its next kind.
    MdAlert,
    /// Markdown: the lines go between a fence's lines.
    MdFence(blocks::Fence),
    /// Markdown: a horizontal rule after the caret's line.
    MdRule,
    /// Markdown: a numbered footnote at the caret, its text at the end.
    MdFootnote,
    /// Markdown: `![alt](url)` from the selection.
    MdImage,
    /// Markdown: a task box ticked on the preview: the mark at this byte (between the brackets)
    /// becomes this one, `x` or a space. The view stays where it is.
    SetTask(usize, char),
    /// The save options of the preferences (trailing spaces, final line break).
    SaveOptions(&'a Prefs),
    /// Makes every line break this one.
    LineEndings(&'static str),
    /// Replaces the selection by this template when the selection is a match of the document's
    /// query.
    ReplaceOne(&'a str),
    /// Replaces every match of the document's query by this template, as one undo step.
    ReplaceAll(&'a str),
    /// Compare: puts the lines of the other side's block in place of this side's block, as one
    /// undo step.
    CopyLines(&'a merge::Splice),
    /// An AI rewrite: the bytes from start to end become this text, as one undo step, the new text selected.
    ReplaceRange(usize, usize, &'a str),
}

/// The largest text Replace all takes. It runs on the UI thread at about 1.4 to 2.2 s per
/// 100 MB when matches are dense, so this keeps the worst case near half a second.
pub const REPLACE_ALL_MAX_BYTES: usize = 24 * 1024 * 1024;

/// The largest text the two every-line commands (trim trailing spaces, tabs to spaces) take.
/// They run on the UI thread at about 4 to 7 s per 100 MB when every line changes, so this
/// keeps the worst case near half a second.
pub const ALL_LINES_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Why a save did not happen.
#[derive(Debug)]
pub enum SaveFailed {
    /// Nothing to save to or from (no ready document, or one with bytes that could not be read).
    NotSavable,
    /// A new document: it needs a file name first (Save as).
    Untitled,
    Error(SaveError),
}

/// What taking in a load result means for the shell.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The active document became ready (first load or reload).
    pub active_ready: bool,
}

pub(crate) type TrackedPath = (DocId, u64, PathBuf);
pub(crate) type DiskStamp = (TrackedPath, FileStamp);

pub(crate) fn read_disk_stamps(tracked: Vec<TrackedPath>) -> Vec<DiskStamp> {
    tracked
        .into_iter()
        .map(|item| {
            let current = stamp(&item.2);
            (item, current)
        })
        .collect()
}

pub struct Docs {
    /// The update on offer, downloading or installed, as the bar and About show it.
    pub updates: crate::updater::Updates,
    /// The report of last time's crash, while its bar offers it.
    pub crash: Option<PathBuf>,
    /// The setting: look for a newer version at launch.
    pub check_updates: bool,
    /// The preferences: the typing help, the save options and what new documents start with.
    pub prefs: Prefs,
    /// The saved AI prompts, as the palette and the AI menu list them.
    pub ai_prompts: Vec<mdedit_core::ai::SavedPrompt>,
    /// The saved prompts of the kind "split", which only the split panel lists (5.2).
    pub ai_split_prompts: Vec<mdedit_core::ai::SavedPrompt>,
    /// The saved prompts of the kind "file", which the AI task window lists (5.6).
    pub ai_file_prompts: Vec<mdedit_core::ai::SavedPrompt>,
    /// Write notes' saved prompts (`kind: notes`).
    pub ai_notes_prompts: Vec<mdedit_core::ai::SavedPrompt>,
    pub ai_parts_prompts: Vec<mdedit_core::ai::SavedPrompt>,
    /// The notes library, as the palette lists it: read when it is first shown and whenever a
    /// library file has been saved since ([`App::library_load`](crate::app::App)).
    pub library: mdshared_app::library::Library,
    /// What the staleness check compares: every group's file and the stamp it was read at, with
    /// no notes in it. A second whole library answering "has anything changed" earns nothing;
    /// [`mdshared_app::library::Library::changed`] is the check, unchanged, over this slim copy.
    pub library_stamp: mdshared_app::library::Library,
    /// The library's sort and its groups' dragged order, from `library.ini` in its folder, and
    /// that file's stamp when it was read: the folder watch reads it again when the stamp moves
    /// (another window, or mdview, chose a sort).
    pub library_order: mdshared_app::library::order::Order,
    pub library_order_stamp: FileStamp,
    /// Each listed note's change, creation and last-open time, taken with the library: what the
    /// time sorts go by and what the pane writes beside a note ("2 h"). No disk is read for them
    /// in a frame.
    pub library_times: mdshared_app::library::times::Times,
    /// What this window changed in the times since a read of them began, numbered: a read on a
    /// thread is a look at the disk from before, and these are put back over it when it is held,
    /// so an open or a save made meanwhile is not lost to it (review of #53, F10).
    pub library_times_log: Vec<(u64, TimesChange)>,
    pub library_times_serial: u64,
    /// The stamp of the library's `opened.ini` when its times were last read: the folder watch
    /// reads them again when another window, or mdview, wrote it (F13).
    pub library_opened_stamp: FileStamp,
    /// A listed note was saved and the library put in order again: the pane's rows are made
    /// again on the next pass of the loop.
    pub library_rearranged: bool,
    /// What a running AI rewrite has done so far, shown at the left of the status strip.
    pub ai_status: Option<String>,
    /// A result of the AI is kept (Escape closed its review): the status strip says so, and the
    /// last result can be shown again.
    pub ai_kept: bool,
    /// The step of the moving strip over the status bar while a rewrite runs.
    pub ai_phase: u32,
    pub tabs: Vec<Doc>,
    /// The bookmarks closed files left, and the session's.
    pub marks: crate::marks::Marks,
    /// Where the caret and the scroll were in files closed, and the session's.
    pub places: crate::places::Places,
    /// Session backups that could not be read at the start (another program had them open):
    /// listed in the session and kept on disk, whatever the exit, for the next start (audit 1
    /// round 5, #3).
    pub unread_backups: Vec<Unsaved>,
    active: Option<usize>,
    pub(crate) navigation_revision: u64,
    /// The pinned tab shown last, for the setting to start on it.
    last_pinned: Option<DocId>,
    /// Today's number among the days mdedit was used ([`mdshared_ui::stale`]).
    day: u32,
    /// The tabs offered for closing at start, while the bar offering them shows.
    pub stale: Vec<DocId>,
    /// The tab whose focused time is being counted, and since when ([`Docs::focus_tick`]).
    focus_clock: mdshared_app::brief::Clock<DocId>,
    /// The tab whose file the rename bar offers a `.md` name, after the AI made its text
    /// Markdown ([`Docs::rename_bar`]).
    pub rename_offer: Option<DocId>,
    next_id: DocId,
    pub recents: Recents,
    pub folder: Option<PathBuf>,
    pub theme: ThemeChoice,
    /// The text size, percent; the view draws at it and the status strip shows it.
    pub zoom: u32,
    /// Spaces, tabs and line endings show as marks.
    pub whitespace: bool,
    /// The minimap shows beside the text.
    pub minimap: bool,
    /// Split view: the tab that shows in the second pane, and whether that pane is the left
    /// one. The active tab shows in the other pane and has the keyboard.
    pub other: Option<DocId>,
    pub other_left: bool,
    /// Both panes show the active document (`other` is its id): it has a second view, its
    /// `Ready::twin`. `other()` is `None` then, as for any tab that is not a second tab.
    pub same_file: bool,
    /// The left pane's share of the text's width in a split view (0.5 = halves).
    pub split_ratio: f32,
    /// A macro is being recorded (the status strip says so).
    pub recording: bool,
    /// Lines longer than the view go on in rows below (word wrap).
    pub wrap: bool,
    opts: LoadOptions,
    waker: Waker,
    /// The loads that are done and not taken in yet, with a signal for the start's wait. As
    /// with `find_done`, not a channel.
    load_done: Arc<(std::sync::Mutex<Vec<LoadDone>>, std::sync::Condvar)>,
    /// What the find workers have done and the window has not taken in: a list under a lock, not
    /// a channel, which costs the exe some 15 KB for each type sent.
    find_done: Arc<std::sync::Mutex<Vec<FindDone>>>,
    /// The status message the window shows as a toast, until when, and whether it stacks
    /// (`confirm_toast`) or takes the place of the toasts showing (`set_toast`); its serial
    /// names it, a new one for every message (`toast_serial`).
    toast: Option<(String, Instant, bool, u64)>,
    /// The glyph the toast shows before its text: a tick (`confirm_toast`), a warning
    /// (`fail_toast`), or none.
    toast_glyph: Option<&'static str>,
    toast_serial: u64,
    /// The set of open files changed: the watcher needs the new list.
    pub watch_changed: bool,
    /// The documents previewed in mdview, and what keeps the viewer scrolled to their carets.
    pub links: crate::link::Links,
    /// mdview is installed: the previews in mdview (alone and side by side) are offered only
    /// then, and are invisible otherwise. Looked for after the start and when the window gets
    /// the focus back; on in tests, which stand in for the viewer.
    pub viewer: bool,
    /// The preview pane is offered: always in the default build, which draws it itself with
    /// the engine shipped beside mdedit; only with mdview in the build that asks mdview to draw.
    pub pane: bool,
    /// The preview pane is open (the app holds it; menus and the bar read this).
    pub pane_open: bool,
    /// Visual editing is on for the active document (`App::visual`), for the View menu's mark.
    pub visual_open: bool,
    /// The format bar shows under the command bar for Markdown documents.
    pub format_bar: bool,
}

/// `read` with its notes and headings left out: only what [`Library::changed`] looks at, which
/// is each group's file and the stamp it was read at, and how many files were left out.
/// The names, the homes and the notes are the shown library's; a second copy of them answers
/// nothing.
pub(crate) fn stamp_of(read: &mdshared_app::library::Library) -> mdshared_app::library::Library {
    mdshared_app::library::Library {
        dir: read.dir.clone(),
        groups: read
            .groups
            .iter()
            .map(|g| mdshared_app::library::Group {
                name: String::new(),
                home: None,
                file: g.file.clone(),
                stamp: g.stamp,
                sections: Vec::new(),
                entries: Vec::new(),
            })
            .collect(),
        omitted: read.omitted,
    }
}

/// A change this window made to the notes' times, kept to be put back over a read of them that
/// began before it ([`Docs::library_times_change`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimesChange {
    /// The note was saved: its file is looked at again.
    Saved(PathBuf),
    /// The note was opened at this time.
    Opened(PathBuf, std::time::SystemTime),
}

/// The most changes kept for a read under way; older ones go (a read takes a moment, not this
/// many opens and saves).
const TIMES_LOG_MAX: usize = 256;

/// Makes `change` in `times`.
fn apply_times(times: &mut mdshared_app::library::times::Times, change: &TimesChange) {
    match change {
        TimesChange::Saved(note) => times.refresh(note),
        TimesChange::Opened(note, when) => times.opened(note, *when),
    }
}

impl Docs {
    /// A change to the notes' times made here: made in the times held, and kept, numbered, for
    /// a read of them that began before it.
    pub fn library_times_change(&mut self, change: TimesChange) {
        apply_times(&mut self.library_times, &change);
        self.library_times_serial += 1;
        if self.library_times_log.len() >= TIMES_LOG_MAX {
            self.library_times_log.remove(0);
        }
        self.library_times_log
            .push((self.library_times_serial, change));
    }

    /// Times read from the disk, by a read that began when the serial was `since`: held, with
    /// every change made here since put back over them.
    fn take_times(&mut self, mut times: mdshared_app::library::times::Times, since: u64) {
        for (_, change) in self.library_times_log.iter().filter(|(n, _)| *n > since) {
            apply_times(&mut times, change);
        }
        self.library_times = times;
    }

    /// Nothing of the notes library is held: it is read when it is next listed.
    pub fn forget_library(&mut self) {
        self.library = mdshared_app::library::Library::default();
        self.library_stamp = mdshared_app::library::Library::default();
        self.library_order = Default::default();
        self.library_order_stamp = FileStamp::Missing;
        self.library_times = Default::default();
        self.library_times_log.clear();
        self.library_opened_stamp = FileStamp::Missing;
    }

    /// Holds what the reader found, and the library the app shows from it, in the order the
    /// sort held now chooses ([`crate::library_pane::arrange`]). The sort and the times are kept
    /// as they are: [`Docs::hold_library_read`] is the read that brings new ones.
    pub(crate) fn hold_library(&mut self, read: mdshared_app::library::Library) {
        self.library_stamp = stamp_of(&read);
        self.library = crate::library_pane::arrange(
            crate::library_pane::without_notes(&read),
            &self.library_order,
            &self.library_times,
        );
    }

    /// Holds a read of the library: its notes, its sort and, when the read took them, its
    /// notes' times. A read without them keeps the times held, which the times read after it on
    /// a thread replace ([`Docs::hold_library_times`]).
    pub fn hold_library_read(&mut self, read: crate::library_pane::LibraryRead) {
        self.library_order = read.order;
        self.library_order_stamp = read.order_stamp;
        if let Some(times) = read.times {
            self.take_times(times, read.since);
            self.library_opened_stamp = read.opened_stamp;
        }
        self.library_stamp = read.stamp;
        self.library =
            crate::library_pane::arrange(read.library, &self.library_order, &self.library_times);
    }

    /// The times of the library in `dir`, read on a thread: held, and the library put in order
    /// again, when it is still that folder's. False when they came too late for it.
    pub fn hold_library_times(
        &mut self,
        dir: &Path,
        times: mdshared_app::library::times::Times,
        since: u64,
        opened_stamp: FileStamp,
    ) -> bool {
        if self.library.dir != dir {
            return false;
        }
        self.take_times(times, since);
        self.library_opened_stamp = opened_stamp;
        self.rearrange_library();
        true
    }

    /// The library held, put in order again after its sort or its times changed.
    pub fn rearrange_library(&mut self) {
        let held = std::mem::take(&mut self.library);
        self.library = crate::library_pane::arrange(held, &self.library_order, &self.library_times);
    }

    /// A file was saved: when the library lists it, its times are looked at again (one look at
    /// the disk) and the library is put in order again, for the age beside it and the sorts by
    /// time. A file the library does not list costs a walk over the notes' paths, no disk.
    pub fn library_note_saved(&mut self, path: &Path) {
        let Some(listed) =
            crate::library_pane::listing(&self.library, path).map(|(_, entry)| entry.path.clone())
        else {
            return;
        };
        self.library_times_change(TimesChange::Saved(listed));
        self.rearrange_library();
        self.library_rearranged = true;
    }

    pub fn new(code_page: u32, waker: Waker) -> Docs {
        Docs {
            tabs: Vec::new(),
            marks: Default::default(),
            places: Default::default(),
            unread_backups: Vec::new(),
            active: None,
            navigation_revision: 0,
            last_pinned: None,
            day: 0,
            stale: Vec::new(),
            focus_clock: Default::default(),
            rename_offer: None,
            next_id: 1,
            recents: Recents::default(),
            folder: None,
            theme: ThemeChoice::System,
            zoom: 100,
            whitespace: false,
            minimap: false,
            other: None,
            other_left: false,
            same_file: false,
            split_ratio: 0.5,
            recording: false,
            wrap: false,
            opts: LoadOptions {
                legacy: mdedit_core::encoding::legacy_for_code_page(code_page),
                max_bytes: MAX_FILE_BYTES,
                forced: None,
            },
            waker,
            load_done: Default::default(),
            find_done: Default::default(),
            toast: None,
            toast_glyph: None,
            toast_serial: 0,
            updates: crate::updater::Updates::default(),
            crash: None,
            ai_prompts: Vec::new(),
            ai_split_prompts: Vec::new(),
            ai_file_prompts: Vec::new(),
            ai_notes_prompts: Vec::new(),
            ai_parts_prompts: Vec::new(),
            library: mdshared_app::library::Library::default(),
            library_stamp: mdshared_app::library::Library::default(),
            library_order: Default::default(),
            library_order_stamp: FileStamp::Missing,
            library_times: Default::default(),
            library_times_log: Vec::new(),
            library_times_serial: 0,
            library_opened_stamp: FileStamp::Missing,
            library_rearranged: false,
            ai_status: None,
            ai_kept: false,
            ai_phase: 0,
            check_updates: true,
            prefs: Prefs::default(),
            watch_changed: true,
            links: crate::link::Links::default(),
            viewer: cfg!(test),
            pane: cfg!(test) || crate::preview_pane::STANDALONE,
            pane_open: false,
            visual_open: false,
            format_bar: true,
        }
    }

    /// Wakes the event loop, for threads the shell starts.
    /// How files are read, for a search of files that reads them the same way.
    pub fn load_options(&self) -> LoadOptions {
        LoadOptions {
            forced: None,
            ..self.opts
        }
    }

    /// Selects `range` in tab `i`, now or when its text has been read.
    pub(crate) fn select_in(&mut self, i: usize, range: Range<usize>, source: Option<MatchSource>) {
        let Some(doc) = self.tabs.get_mut(i) else {
            return;
        };
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        match doc.ready_mut() {
            Some(r) => r.select_clamped(range),
            None => doc.pending_select = Some((range, source)),
        }
    }

    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    // ---- tabs ------------------------------------------------------------------------------

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn active_doc(&self) -> Option<&Doc> {
        self.tabs.get(self.active?)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut Doc> {
        let i = self.active?;
        self.tabs.get_mut(i)
    }

    pub fn active_ready(&self) -> Option<&Ready> {
        self.active_doc()?.ready()
    }

    pub fn active_ready_mut(&mut self) -> Option<&mut Ready> {
        self.active_doc_mut()?.ready_mut()
    }

    pub fn labels(&self) -> Vec<String> {
        // A new document's label is its name; it has no folder to tell it from another.
        let paths: Vec<PathBuf> = self
            .tabs
            .iter()
            .map(|d| d.path.clone().unwrap_or_else(|| PathBuf::from(d.name())))
            .collect();
        let mut labels = tab_labels(&paths);
        for (label, doc) in labels.iter_mut().zip(&self.tabs) {
            if doc.modified() {
                label.insert_str(0, strings::MODIFIED_MARK);
            }
        }
        labels
    }

    pub fn index_of_id(&self, id: DocId) -> Option<usize> {
        self.tabs.iter().position(|d| d.id == id)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.tabs
            .iter()
            .position(|d| d.path.as_deref().is_some_and(|p| same_path(p, path)))
    }

    /// Adds a tab without loading it (a restored tab). Returns its index.
    pub fn add_pending(&mut self, path: &Path) -> usize {
        self.add_pending_resolved(canonical_or_absolute(path))
    }

    pub(crate) fn add_pending_resolved(&mut self, path: PathBuf) -> usize {
        if let Some(i) = self.index_of(&path) {
            return i;
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut doc = Doc::new(id, path);
        doc.seen = self.day;
        self.tabs.push(doc);
        self.watch_changed = true;
        self.tabs.len() - 1
    }

    /// Opens an empty document that has no file yet and makes it active. It takes the platform's
    /// line ending and is saved as UTF-8.
    pub fn new_untitled(&mut self) -> usize {
        let taken = |n: u32| {
            self.tabs
                .iter()
                .any(|d| d.path.is_none() && d.untitled == n)
        };
        let number = (1..).find(|&n| !taken(n)).unwrap_or(1);
        let id = self.next_id;
        self.next_id += 1;
        let loaded = load::load_bytes(b"", &self.opts);
        self.tabs.push(Doc {
            id,
            path: None,
            untitled: number,
            revision: 1,
            state: DocState::Ready(Box::new({
                let mut r = Ready::new(loaded, None, 1);
                r.set_assist(&self.prefs);
                r
            })),
            missing: false,
            changed_on_disk: false,
            discard: false,
            pending_select: None,
            pending_goto: None,
            restore: None,
            recovered: None,
            fallback: None,
            draft: new_draft_id(),
            forced: None,
            encoding_changed: false,
            lossy_toasted: false,
            progress: Arc::new((AtomicU64::new(0), AtomicU64::new(0))),
            cancel: None,
            title: None,
            pinned: false,
            seen: self.day,
            focus_ms: Some(0),
        });
        let i = self.tabs.len() - 1;
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        self.active = Some(i);
        i
    }

    /// Adds a read-only tab called `title` holding `bytes` read as a file would be, without
    /// making it the active one: the saved text of a file that has unsaved changes, to compare.
    pub fn open_copy(&mut self, title: String, bytes: &[u8], language: Option<Language>) -> usize {
        let before = self.active;
        let i = self.new_untitled();
        self.active = before;
        let loaded = load::load_bytes(bytes, &self.load_options());
        let doc = &mut self.tabs[i];
        doc.untitled = 0;
        doc.title = Some(title);
        let mut r = Ready::new(loaded, language, doc.revision);
        r.set_assist(&self.prefs);
        r.read_only = true;
        doc.state = DocState::Ready(Box::new(r));
        i
    }

    /// Opens a document that has no file with the unsaved text it had. `number` is the one in
    /// its name, or 0 for the next free one.
    pub fn restore_untitled(&mut self, number: u32, text: &str) -> usize {
        let i = self.new_untitled();
        let free = !self
            .tabs
            .iter()
            .any(|d| d.path.is_none() && d.untitled == number);
        let doc = &mut self.tabs[i];
        if number > 0 && free {
            doc.untitled = number;
        }
        if let Some(r) = doc.ready_mut() {
            r.put_back(text);
            r.set_assist(&self.prefs);
        }
        i
    }

    /// Writes the text of every tab with unsaved changes into `dir` and returns the list for the
    /// session. A tab whose unsaved text was never put back (it was not read yet) keeps the
    /// backup it has, and so does a backup that could not be read at the start. A new backup
    /// never takes the name of a file already there: until the session naming the new list is
    /// written, the old one still names those ([`Docs::drop_stale_backups`] removes them after,
    /// audit 1 round 5, #4).
    pub fn write_backups(&self, dir: &Path) -> std::io::Result<Vec<Unsaved>> {
        use std::io::Write;
        let mut out: Vec<Unsaved> = self.unread_backups.clone();
        let waiting = Doc::waiting_backup;
        let kept: Vec<String> = self
            .tabs
            .iter()
            .filter_map(waiting)
            .chain(self.unread_backups.iter().map(|u| u.file.clone()))
            .collect();
        let mut number = 0u32;
        for d in self.tabs.iter().filter(|d| d.modified()) {
            let file = match waiting(d) {
                Some(file) => file,
                // Its text waits in a recovery copy that could not be read, which the exit keeps.
                None if d.restore.is_some() => continue,
                None => {
                    let Some(r) = d.ready() else { continue };
                    std::fs::create_dir_all(dir)?;
                    let file = loop {
                        number += 1;
                        let name = Unsaved::file_name(number);
                        let taken =
                            dir.join(&name).exists() || dir.join(format!("{name}.tmp")).exists();
                        if !kept.contains(&name) && !taken {
                            break name;
                        }
                    };
                    // Written beside its place and renamed, so a backup is whole or absent.
                    let (tmp, path) = (dir.join(format!("{file}.tmp")), dir.join(&file));
                    let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
                    for chunk in r.buffer.rope().chunks() {
                        w.write_all(chunk.as_bytes())?;
                    }
                    w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
                    std::fs::rename(&tmp, &path)?;
                    file
                }
            };
            out.push(Unsaved {
                file,
                untitled: d.untitled,
                path: d.path.clone(),
                draft: Some(d.draft),
            });
        }
        Ok(out)
    }

    /// The entries of the session's `list` of backups still needed ([`Unsaved::prune`]), and
    /// always those that could not be read at the start (audit 1 round 5, #3).
    pub fn backups_needed(&self, list: &[Unsaved]) -> Vec<Unsaved> {
        let tabs: Vec<TabState> = self.tabs.iter().map(|d| d.tab_state()).collect();
        Unsaved::prune(list, &tabs)
            .into_iter()
            .chain(
                self.unread_backups
                    .iter()
                    .filter(|u| list.contains(u))
                    .cloned(),
            )
            .fold(Vec::new(), |mut out, u| {
                if !out.contains(&u) {
                    out.push(u);
                }
                out
            })
    }

    /// Removes from `dir` every file `list` (the session's list of backups, once written) does
    /// not name.
    pub fn drop_stale_backups(dir: &Path, list: &[Unsaved]) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !list.iter().any(|u| u.file == name) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    /// Opens `path` in a tab (or shows the tab that has it) and makes it active.
    pub fn open(&mut self, path: &Path) -> usize {
        let i = self.add_pending(path);
        self.activate(i);
        i
    }

    /// Installs the checked bytes from the Split worker without opening the path again.
    pub(crate) fn open_split_note(
        &mut self,
        path: PathBuf,
        loaded: Loaded,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> bool {
        if let Some(i) = self.index_of(&path) {
            let doc = &self.tabs[i];
            if doc.path.as_ref() != Some(&path)
                || doc.modified()
                || doc.restore.is_some()
                || doc.fallback.is_some()
                || doc.recovered.is_some()
            {
                return false;
            }
        }
        let language = language_of(&path, &loaded.buffer);
        let i = self.add_pending_resolved(path);
        let doc = &mut self.tabs[i];
        doc.cancel_load();
        doc.revision += 1;
        let done = LoadDone {
            doc: doc.id,
            revision: doc.revision,
            result: Ok((loaded, language)),
        };
        self.apply_load(done, service, dark);
        self.activate(i);
        true
    }

    /// The tab in the second pane of a split view: one that is still open and is not the
    /// active one.
    pub fn other(&self) -> Option<usize> {
        let i = self.index_of_id(self.other?)?;
        (Some(i) != self.active).then_some(i)
    }

    /// The tab shown in the second pane, the active one itself when both panes show it.
    pub fn pane1(&self) -> Option<usize> {
        if self.same_file {
            self.active
        } else {
            self.other()
        }
    }

    /// Runs `f` on the tab shown in pane 0 (the one with the keyboard) or pane 1 (the second).
    /// For the second pane of a document shown in both, the document's second view is in place
    /// of the first for the length of the call.
    pub fn with_pane<T>(&mut self, pane: usize, f: impl FnOnce(&mut Doc) -> T) -> Option<T> {
        let i = if pane == 0 { self.active } else { self.pane1() }?;
        let swap = pane != 0 && self.same_file;
        let doc = self.tabs.get_mut(i)?;
        let swapped = swap && doc.ready_mut().is_some_and(Ready::swap_views);
        let out = f(doc);
        if swapped && let Some(r) = doc.ready_mut() {
            r.swap_views();
        }
        Some(out)
    }

    /// The document of pane 0 or 1 with the view that pane shows, to look at.
    pub fn pane_view(&self, pane: usize) -> Option<(&Doc, &Ready, &ViewState)> {
        let i = if pane == 0 { self.active } else { self.pane1() }?;
        let doc = self.tabs.get(i)?;
        let r = doc.ready()?;
        let v = match (pane != 0 && self.same_file, r.twin.as_deref()) {
            (true, Some(t)) => t,
            _ => &r.view,
        };
        Some((doc, r, v))
    }

    /// Ends the same-file split's second view, keeping the one that has the keyboard as the
    /// document's.
    fn drop_twin(&mut self) {
        if std::mem::take(&mut self.same_file)
            && let Some(r) = self.active_ready_mut()
        {
            r.twin = None;
        }
    }

    /// Puts tab `id` in the second pane, at the left when `left`.
    pub fn set_other(&mut self, id: DocId, left: bool) {
        self.drop_twin();
        self.other = Some(id);
        self.other_left = left;
    }

    /// Splits the view, with the tab after the active one in the second pane at the right, or
    /// ends the split. False when there is no second tab to show.
    pub fn toggle_split(&mut self) -> bool {
        if self.other.take().is_some() {
            self.drop_twin();
            return true;
        }
        let Some(a) = self.active.filter(|_| self.tabs.len() > 1) else {
            return false;
        };
        let i = (a + 1) % self.tabs.len();
        self.other = Some(self.tabs[i].id);
        self.other_left = false;
        if matches!(self.tabs[i].state, DocState::Pending) {
            self.start_load(i);
        }
        true
    }

    /// Shows the active document in both panes: opens the split on it, or, with a split open on
    /// another tab, puts it in the second pane too. The second view starts where the first is.
    /// False when the active document is not read yet.
    pub fn show_in_other_pane(&mut self) -> bool {
        let Some(i) = self.active else { return false };
        let doc = &mut self.tabs[i];
        let id = doc.id;
        let Some(r) = doc.ready_mut() else {
            return false;
        };
        if self.same_file {
            return true;
        }
        r.twin = Some(Box::new(r.view.twin_of()));
        if self.other.is_none() {
            self.other_left = false;
        }
        self.other = Some(id);
        self.same_file = true;
        true
    }

    /// Puts the tab of `path` in the second pane (at the left when `left`) with the left pane's
    /// share of the width `ratio`, for a restored session. The active tab's own file makes a
    /// split of one document in both panes. False when no tab has the file.
    pub fn restore_split(&mut self, path: &Path, left: bool, ratio: f32) -> bool {
        let Some(i) = self.index_of(path) else {
            return false;
        };
        self.drop_twin();
        self.other = Some(self.tabs[i].id);
        self.other_left = left;
        self.same_file = Some(i) == self.active;
        if self.same_file
            && let Some(r) = self.tabs[i].ready_mut()
        {
            r.twin = Some(Box::new(r.view.twin_of()));
        }
        self.split_ratio = if ratio.is_finite() {
            ratio.clamp(0.1, 0.9)
        } else {
            0.5
        };
        if matches!(self.tabs[i].state, DocState::Pending) {
            self.start_load(i);
        }
        true
    }

    /// Gives the keyboard to the second pane. False without one.
    pub fn focus_other(&mut self) -> bool {
        if self.same_file {
            // One document in both panes: the views change places, and the panes' sides with
            // them, as for two tabs.
            if let Some(r) = self.active_ready_mut() {
                r.swap_views();
            }
            self.other_left = !self.other_left;
            return true;
        }
        let Some(i) = self.other() else {
            return false;
        };
        self.activate(i);
        true
    }

    /// Makes tab `i` active; its first activation starts its load.
    pub fn activate(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        // Another tab for the pane with the keyboard while both panes show one document: that
        // document stays in the other pane, with that pane's view.
        if self.same_file && self.other != Some(self.tabs[i].id) {
            if let Some(r) = self.active_ready_mut()
                && let Some(twin) = r.twin.take()
            {
                r.view = *twin;
            }
            self.same_file = false;
        }
        // The tab of the second pane: the panes change roles, each keeping its tab.
        if self.other == Some(self.tabs[i].id)
            && let Some(a) = self.active.filter(|&a| a != i && a < self.tabs.len())
        {
            self.other = Some(self.tabs[a].id);
            self.other_left = !self.other_left;
        }
        if self.active != Some(i) {
            self.navigation_revision = self.navigation_revision.wrapping_add(1);
        }
        self.active = Some(i);
        self.tabs[i].seen = self.day;
        if self.tabs[i].pinned {
            self.last_pinned = Some(self.tabs[i].id);
        }
        if matches!(self.tabs[i].state, DocState::Pending) {
            self.start_load(i);
        }
        self.toast_lossy(i);
    }

    pub fn close(&mut self, i: usize, service: Option<&HighlightService>) {
        if i >= self.tabs.len() {
            return;
        }
        // Closing the document shown in both panes closes both views.
        if self.same_file && self.other == Some(self.tabs[i].id) {
            self.same_file = false;
            self.other = None;
        }
        let mut doc = self.tabs.remove(i);
        // A file read and closed leaves its bookmarks for the next time it is opened.
        if let (Some(path), Some(r)) = (&doc.path, doc.ready()) {
            self.marks.put(path, &r.bookmarks);
            self.places.put(path, r.place());
        }
        doc.cancel_load();
        if let Some(r) = doc.ready_mut() {
            r.find.cancel();
        }
        if let Some(s) = service {
            s.close(doc.id);
        }
        self.watch_changed = true;
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
            other => other,
        };
        if let Some(a) = self.active {
            self.activate(a);
        }
    }

    /// Closes every tab but `keep` and the pinned ones.
    pub fn close_others(&mut self, keep: usize, service: Option<&HighlightService>) {
        let Some(id) = self.tabs.get(keep).map(|d| d.id) else {
            return;
        };
        while let Some(i) = self.tabs.iter().position(|d| d.id != id && !d.pinned) {
            self.close(i, service);
        }
    }

    /// Closes every tab but the pinned ones.
    pub fn close_all(&mut self, service: Option<&HighlightService>) {
        while let Some(i) = self.tabs.iter().rposition(|d| !d.pinned) {
            self.close(i, service);
        }
    }

    /// Pins or unpins tab `i` ([`pins::set`]); the active tab stays active. False when nothing
    /// changed.
    pub fn set_pinned(&mut self, i: usize, on: bool) -> bool {
        let Some(id) = self.tabs.get(i).map(|d| d.id) else {
            return false;
        };
        if !pins::set(&mut self.tabs, i, on, &mut self.active) {
            return false;
        }
        if on && self.active_doc().is_some_and(|d| d.id == id) {
            self.last_pinned = Some(id);
        } else if !on && self.last_pinned == Some(id) {
            self.last_pinned = None;
        }
        true
    }

    /// The pinned tab shown last, as the session keeps it.
    pub fn last_pinned(&self) -> Option<crate::session::Pin> {
        let id = self.last_pinned?;
        self.tabs
            .iter()
            .find(|d| d.id == id && d.pinned)
            .and_then(Doc::pin)
    }

    /// The tab showing, as the session keeps it.
    pub fn active_pin(&self) -> Option<crate::session::Pin> {
        self.active_doc().and_then(Doc::pin)
    }

    /// The tab a session's `pin` names.
    pub fn find_pin(&self, pin: &crate::session::Pin) -> Option<usize> {
        self.tabs
            .iter()
            .position(|d| pin_place(std::slice::from_ref(pin), d).is_some())
    }

    /// The pinned tabs, as the session keeps them.
    pub fn pins(&self) -> Vec<crate::session::Pin> {
        self.tabs
            .iter()
            .filter(|d| d.pinned)
            .filter_map(Doc::pin)
            .collect()
    }

    /// Marks the tabs the session names as pinned (without moving them: see
    /// [`pinned_first`](Self::pinned_first)).
    pub fn mark_pinned(&mut self, pins: &[crate::session::Pin]) {
        for d in &mut self.tabs {
            d.pinned = pin_place(pins, d).is_some();
        }
    }

    /// Puts the pinned tabs first, in the order `pins` names them; the others keep theirs
    /// (after a session is read). The active tab stays active.
    /// At start, after the session's tabs are made: counts today among the days mdedit was used
    /// and gives each tab the day it was last shown (one the session has none for: today).
    pub fn start_day(&mut self, session: &mut crate::session::Session) {
        let (count, date) = session.use_days;
        let used = stale::UseDays { count, date }.start(stale::today());
        session.use_days = (used.count, used.date);
        self.day = used.count;
        for doc in &mut self.tabs {
            let seen = doc
                .pin()
                .and_then(|p| session.seen.iter().find(|(q, _)| *q == p));
            doc.seen = seen.map_or(used.count, |&(_, day)| day);
        }
    }

    /// Counts focused time: `showing` is the tab in front while the window has the focus
    /// (`None` while it has not, or is minimized). The tab counted until now gets the time since
    /// the last call; the clock then runs for `showing`. Called on every turn of the loop.
    pub fn focus_tick(&mut self, showing: Option<DocId>, now: std::time::Instant) {
        let mut clock = self.focus_clock;
        clock.tick(showing, now, |id, ms| self.add_focus(id, ms));
        self.focus_clock = clock;
    }

    /// Adds the time counted so far to its tab, the clock still running (before a session
    /// write).
    pub fn focus_flush(&mut self, now: std::time::Instant) {
        let mut clock = self.focus_clock;
        clock.flush(now, |id, ms| self.add_focus(id, ms));
        self.focus_clock = clock;
    }

    fn add_focus(&mut self, id: DocId, ms: u64) {
        if let Some(i) = self.index_of_id(id) {
            let d = &mut self.tabs[i];
            d.focus_ms = Some(d.focus_ms.unwrap_or(0).saturating_add(ms));
        }
    }

    /// At start: each file tab's focused time from the session.
    pub fn start_focus(&mut self, session: &crate::session::Session) {
        for d in &mut self.tabs {
            if let Some(path) = &d.path {
                d.focus_ms = session
                    .focus
                    .iter()
                    .find(|(p, _)| mdshared_app::paths::same_path(p, path))
                    .map(|&(_, s)| s.saturating_mul(1000));
            }
        }
    }

    /// Each file tab's focused time in seconds, for the session; a tab with no count from
    /// before and none since has none.
    pub fn focus(&self) -> Vec<(PathBuf, u64)> {
        (self.tabs.iter())
            .filter_map(|d| Some((d.path.clone()?, d.focus_ms? / 1000)))
            .collect()
    }

    /// Each tab's day of use, for the session.
    pub fn seen(&self) -> Vec<(crate::session::Pin, u32)> {
        (self.tabs.iter())
            .filter_map(|d| Some((d.pin()?, d.seen)))
            .collect()
    }

    /// The tabs to offer for closing: not opened in the last `prefs.stale_days` days of use, and neither pinned, showing,
    /// in the other pane, nor holding changes or text without a file.
    pub fn offer_stale_tabs(&mut self) {
        let active = self.active.map(|i| self.tabs[i].id);
        self.stale = (self.tabs.iter())
            .filter(|d| {
                !d.pinned
                    && d.path.is_some()
                    && !d.modified()
                    && Some(d.id) != active
                    && Some(d.id) != self.other
                    && self.day.saturating_sub(d.seen) >= self.prefs.stale_days
            })
            .map(|d| d.id)
            .collect();
    }

    /// The bar's Keep: the tabs it offered count from today.
    pub fn keep_stale(&mut self) {
        let offered = std::mem::take(&mut self.stale);
        let day = self.day;
        for d in self.tabs.iter_mut().filter(|d| offered.contains(&d.id)) {
            d.seen = day;
        }
    }

    pub fn pinned_first(&mut self, list: &[crate::session::Pin]) {
        pins::restore(&mut self.tabs, |d| pin_place(list, d), &mut self.active);
    }

    /// At start, once the session's tabs are open and marked pinned: the tab to show. The one
    /// that was showing, found by what it is (a new document has no place among the files
    /// `Session::active` counts, so `fallback`, from that count, is only for older sessions);
    /// with the setting, the pinned tab used last. Remembers that pinned tab.
    pub fn start_tab(
        &mut self,
        session: &crate::session::Session,
        fallback: Option<usize>,
    ) -> Option<usize> {
        let was = session
            .active_tab
            .as_ref()
            .and_then(|p| self.find_pin(p))
            .or(fallback);
        let last = session
            .last_pinned
            .as_ref()
            .and_then(|p| self.find_pin(p))
            .filter(|&i| self.tabs[i].pinned);
        self.last_pinned = last.map(|i| self.tabs[i].id);
        pins::start_tab(session.prefs.start_on_pinned, last, was)
    }

    /// Moves tab `from` to `to`; the active tab stays active. A pinned tab stays among the
    /// pinned ones and any other after them.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        pins::move_tab(&mut self.tabs, from, to, &mut self.active)
    }

    pub fn step_tab(&mut self, forward: bool) {
        let n = self.tabs.len();
        if let Some(a) = self.active.filter(|_| n > 1) {
            self.activate(if forward {
                (a + 1) % n
            } else {
                (a + n - 1) % n
            });
        }
    }

    /// The files of the tabs that have one, in tab order.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.tabs.iter().filter_map(|d| d.path.clone()).collect()
    }

    /// The active tab's place in [`Docs::paths`]. With a new document active, the nearest tab
    /// before it that has a file.
    pub fn active_among_paths(&self) -> usize {
        let Some(a) = self.active else { return 0 };
        self.tabs[..=a.min(self.tabs.len().saturating_sub(1))]
            .iter()
            .filter(|d| d.path.is_some())
            .count()
            .saturating_sub(1)
    }

    // ---- loading ---------------------------------------------------------------------------

    /// Starts a load (or reload) of tab `i` on a thread.
    pub fn start_load(&mut self, i: usize) {
        // A new document has nothing to read.
        let Some(path) = self.tabs[i].path.clone() else {
            return;
        };
        let opts = LoadOptions {
            forced: self.tabs[i].forced,
            ..self.opts
        };
        let tx = self.load_done.clone();
        let waker = self.waker.clone();
        let doc = &mut self.tabs[i];
        doc.cancel_load();
        doc.revision += 1;
        doc.progress.0.store(0, Ordering::Relaxed);
        doc.progress.1.store(0, Ordering::Relaxed);
        if matches!(doc.state, DocState::Pending | DocState::Failed(_)) {
            doc.state = DocState::Loading;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        doc.cancel = Some(cancel.clone());
        let (id, revision, progress) = (doc.id, doc.revision, doc.progress.clone());
        std::thread::spawn(move || {
            let w = waker.clone();
            let result = run_load(&path, &opts, &progress, &cancel, &move || w(Wake::Loaded));
            if matches!(result, Err(LoadError::Cancelled)) {
                return;
            }
            tx.0.lock().unwrap().push(LoadDone {
                doc: id,
                revision,
                result,
            });
            tx.1.notify_all();
            waker(Wake::Loaded);
        });
    }

    /// Loads tab `i` on this thread (for `--shot`) and takes the result in.
    pub fn load_now(&mut self, i: usize, service: Option<&HighlightService>, dark: bool) {
        let doc = &mut self.tabs[i];
        let Some(path) = doc.path.clone() else {
            return;
        };
        doc.cancel_load();
        doc.revision += 1;
        let cancel = AtomicBool::new(false);
        let opts = LoadOptions {
            forced: doc.forced,
            ..self.opts
        };
        let result = run_load(&path, &opts, &doc.progress, &cancel, &|| {});
        let done = LoadDone {
            doc: doc.id,
            revision: doc.revision,
            result,
        };
        doc.cancel = Some(Arc::new(AtomicBool::new(false)));
        self.apply_load(done, service, dark);
    }

    /// Waits up to `deadline` for a load result and takes in everything that has arrived.
    pub fn wait_load(
        &mut self,
        deadline: Instant,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> Applied {
        {
            let shared = self.load_done.clone();
            let (list, signal) = &*shared;
            let mut done = list.lock().unwrap();
            loop {
                // A result for a load that was replaced since (or for a closed tab) is dropped
                // here, as `apply_load` would: it must not end the wait for the load that
                // replaced it, which is still running.
                done.retain(|d| {
                    self.tabs
                        .iter()
                        .any(|t| t.id == d.doc && t.revision == d.revision)
                });
                if !done.is_empty() {
                    break;
                }
                // No load running (a start with no file): nothing to wait for.
                if !self.tabs.iter().any(|t| t.is_loading()) {
                    break;
                }
                let now = Instant::now();
                if deadline <= now {
                    break;
                }
                done = signal.wait_timeout(done, deadline - now).unwrap().0;
            }
        }
        self.drain_loads(service, dark)
    }

    /// Takes in every finished load.
    pub fn drain_loads(&mut self, service: Option<&HighlightService>, dark: bool) -> Applied {
        let mut out = Applied::default();
        let all = std::mem::take(&mut *self.load_done.0.lock().unwrap());
        for done in all {
            out.active_ready |= self.apply_load(done, service, dark).active_ready;
        }
        out
    }

    fn apply_load(
        &mut self,
        done: LoadDone,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> Applied {
        let Some(i) = self.tabs.iter().position(|d| d.id == done.doc) else {
            return Applied::default();
        };
        if self.tabs[i].revision != done.revision {
            return Applied::default();
        }
        let active = self.active == Some(i);
        let doc = &mut self.tabs[i];
        doc.cancel = None;
        match done.result {
            Ok((loaded, language)) => {
                let mut r = Ready::new(loaded, language, done.revision);
                r.set_assist(&self.prefs);
                // A reload keeps the caret's line and column, the scroll and the find query, in
                // each of the document's views.
                let mut query = None;
                let waits = doc.restore.is_some();
                // Read for the first time in this window: the caret goes back where the file
                // was left (below, once any unsaved text from the last run is in).
                let place = doc
                    .ready()
                    .is_none()
                    .then(|| doc.path.as_deref().and_then(|p| self.places.get(p)))
                    .flatten();
                if let Some(old) = doc.ready_mut() {
                    r.view = ViewState::carried(&mut old.view, &old.buffer, &r.buffer);
                    r.twin = old
                        .twin
                        .as_deref_mut()
                        .map(|t| Box::new(ViewState::carried(t, &old.buffer, &r.buffer)));
                    let last = r.buffer.len_lines().saturating_sub(1);
                    r.bookmarks = old.bookmarks.iter().map(|&m| m.min(last)).collect();
                    r.bookmarks.dedup();
                    r.wrap = old.wrap;
                    // A language chosen for the file outlasts a reload.
                    if old.language_set {
                        r.language = old.language;
                        r.language_set = true;
                        r.set_assist(&self.prefs);
                    }
                    // Read-only only while its text waited (below): set again only if it still
                    // cannot be read, so a reload that puts it back leaves the tab editable and
                    // its copy kept by the recovery look (audit 1 round 6).
                    r.read_only = old.read_only && !waits;
                    old.find.cancel();
                    if !old.find.text.is_empty() {
                        query = Some((old.find.text.clone(), old.find.options));
                    }
                } else if let Some(lines) = doc.path.as_deref().and_then(|p| self.marks.lines(p)) {
                    // Read for the first time in this window: the bookmarks the file had when
                    // it was last open, those that are still lines of it.
                    r.bookmarks = crate::marks::applied(lines, r.buffer.len_lines());
                }
                if r.twin.is_none() && self.same_file && self.other == Some(doc.id) {
                    r.twin = Some(Box::new(r.view.twin_of()));
                }
                // Unsaved text from the last run goes back over what was read.
                let mut recovered = doc.recovered.take();
                let mut recovered_flags = (false, false);
                let (source, fallback) = (doc.restore.take(), doc.fallback.take());
                // The copy, else the older backup of the same draft (audit 1 round 4, #2). The
                // backup takes the copy's place only when the copy holds no text (gone, or not
                // whole), never when it cannot be read now: its text is the newer (round 5, #1).
                // The text, and whether the file is there but cannot be read now.
                let read = |p: &Path| match read_restore(p) {
                    Ok(text) => (text, false),
                    Err(e) => {
                        eprintln!("mdedit: unsaved text cannot be read now ({e}); kept");
                        (None, true)
                    }
                };
                let (mut text, mut unreadable) = source.as_deref().map_or((None, false), read);
                if text.is_none() && !unreadable {
                    recovered = None;
                    (text, unreadable) = fallback.as_deref().map_or((None, false), read);
                }
                if unreadable {
                    // The text waits, kept on disk for the next start: the tab stays modified and
                    // read-only, so nothing typed into it can be lost behind the text that waits
                    // (round 5, #2).
                    doc.restore = source;
                    doc.fallback = fallback;
                    doc.recovered = recovered.take();
                    r.read_only = true;
                    text = None;
                }
                let restored = text.is_some();
                if let Some(text) = text {
                    r.put_back(&text);
                    if let Some(rec) = &recovered {
                        // The file is not the one the copy was made from: both are kept, the
                        // text as modified with the changed-on-disk banner.
                        if let Some(base) = rec.base.as_ref().filter(|b| **b != r.info.stamp) {
                            // The stamp of the file the text grew from: Save sees the
                            // difference and asks before it overwrites.
                            r.info.stamp = *base;
                            recovered_flags.0 = true;
                        }
                        recovered_flags.1 = r.recovered_encoding(&rec.encoding);
                    }
                }
                // The language chosen for the file when it was last open.
                if let Some(lang) = place
                    .and_then(|p| p.lang)
                    .and_then(crate::languages::by_name)
                {
                    r.language = lang;
                    r.language_set = lang != language;
                    r.set_assist(&self.prefs);
                }
                if let (Some(lang), Some(s)) = (r.language, service)
                    && lang.limits().allows_file(r.buffer.len_bytes())
                {
                    s.open(doc.id, doc.revision, r.buffer.snapshot(), lang, dark);
                    r.colourable = true;
                }
                if let Some(place) = place {
                    r.restore_place(place);
                }
                let mut stale_match = false;
                if let Some((range, source)) = doc.pending_select.take() {
                    let current = match source {
                        Some(MatchSource::Disk(disk)) => !restored && disk == (&r.info).into(),
                        Some(MatchSource::Buffer(query)) => {
                            find::is_match(r.buffer.rope(), &query, range.clone())
                        }
                        None => false,
                    };
                    if current {
                        r.select_clamped(range);
                    } else {
                        stale_match = true;
                    }
                }
                if let Some((line, col)) = doc.pending_goto.take() {
                    r.go_to(line, col);
                }
                doc.state = DocState::Ready(Box::new(r));
                doc.missing = false;
                doc.changed_on_disk = false;
                doc.discard = false;
                doc.encoding_changed = recovered_flags.1;
                doc.changed_on_disk = recovered_flags.0;
                if let Some(path) = doc.path.clone() {
                    // macOS: the Dock icon's menu and Recent Items list it too.
                    mdshared_ui::platform::note_recent_document(&path);
                    self.recents.add(path);
                }
                if let Some((text, case)) = query {
                    self.find_in(i, &text, case, false, false);
                }
                if active {
                    self.toast_lossy(i);
                }
                if unreadable {
                    let name = self.tabs[i].name();
                    self.set_toast(&strings::waiting_text_toast(&name));
                } else if stale_match {
                    self.set_toast(strings::RESULT_CHANGED_ON_OPEN);
                }
                Applied {
                    active_ready: active,
                }
            }
            Err(e) => {
                let gone = matches!(e, LoadError::NotFound);
                let was_ready = matches!(doc.state, DocState::Ready(_));
                if was_ready && gone {
                    // A file that is gone keeps its text, marked missing.
                    doc.missing = true;
                } else if was_ready {
                    let text = format!("{}: {e}", doc.name());
                    self.fail_toast(&text);
                } else {
                    doc.missing = gone;
                    doc.state = DocState::Failed(e.to_string());
                }
                Applied::default()
            }
        }
    }

    /// The file watcher saw a change: reload changed files, mark gone ones.
    pub fn check_changed(&mut self) {
        self.apply_disk_stamps(read_disk_stamps(self.tracked_paths()));
    }

    pub(crate) fn tracked_paths(&self) -> Vec<TrackedPath> {
        self.tabs
            .iter()
            .filter_map(|doc| Some((doc.id, doc.revision, doc.path.clone()?)))
            .collect()
    }

    pub(crate) fn apply_disk_stamps(&mut self, stamps: Vec<DiskStamp>) {
        for ((id, revision, path), now) in stamps {
            let Some(i) = self.index_of_id(id) else {
                continue;
            };
            let doc = &self.tabs[i];
            if doc.revision != revision || doc.path.as_ref() != Some(&path) {
                continue;
            }
            match (&doc.state, now) {
                (DocState::Ready(_), FileStamp::Missing) => self.tabs[i].missing = true,
                (DocState::Ready(r), s) if s != r.info.stamp || doc.missing => {
                    let changed = s != r.info.stamp;
                    if doc.has_changes() {
                        // Unsaved changes, an unsaved encoding choice among them, are never
                        // replaced behind the user's back.
                        self.tabs[i].changed_on_disk = changed;
                        self.tabs[i].missing = false;
                    } else {
                        self.tabs[i].missing = false;
                        if !self.tabs[i].is_loading() {
                            self.start_load(i);
                        }
                    }
                }
                (DocState::Failed(_), FileStamp::Present { .. }) if doc.missing => {
                    self.tabs[i].missing = false;
                    self.start_load(i);
                }
                _ => {}
            }
        }
    }

    pub fn reload_active(&mut self) {
        if let Some(i) = self.active
            && !matches!(self.tabs[i].state, DocState::Pending)
            && self.tabs[i].path.is_some()
        {
            self.start_load(i);
        }
    }

    // ---- editing ---------------------------------------------------------------------------

    /// Applies an editing command to the active document. True when the text changed.
    pub fn edit(&mut self, op: EditOp, service: Option<&HighlightService>) -> bool {
        let Some(i) = self.active else { return false };
        self.edit_in(i, op, service)
    }

    /// Applies an editing command to tab `i`.
    pub fn edit_in(&mut self, i: usize, op: EditOp, service: Option<&HighlightService>) -> bool {
        let doc = &mut self.tabs[i];
        // A reload in flight would replace the text the edit went into.
        if doc.is_loading() {
            return false;
        }
        let name = doc.name();
        let waiting = doc.restore.is_some();
        let Doc {
            id,
            revision,
            state,
            discard,
            ..
        } = doc;
        let DocState::Ready(r) = state else {
            return false;
        };
        if r.info.lossy {
            self.set_toast(&strings::read_only_toast(&name));
            return false;
        }
        if r.read_only {
            self.set_toast(&if waiting {
                strings::waiting_text_toast(&name)
            } else {
                strings::read_only_copy_toast(&name)
            });
            return false;
        }
        let comment = r.language.and_then(Language::line_comment);
        let refused = match op {
            EditOp::ToggleComment if comment.is_none() => Some(strings::NO_LINE_COMMENT),
            EditOp::TrimTrailing | EditOp::TabsToSpaces | EditOp::LineEndings(_)
                if r.buffer.len_bytes() > ALL_LINES_MAX_BYTES =>
            {
                Some(strings::TOO_LARGE_FOR_ALL_LINES)
            }
            EditOp::MdWrap(_)
            | EditOp::MdHeading
            | EditOp::MdLink
            | EditOp::MdTable
            | EditOp::MdTableOp(_)
            | EditOp::MdHeadingLevel(_)
            | EditOp::MdList(_)
            | EditOp::MdQuote
            | EditOp::MdAlert
            | EditOp::MdFence(_)
            | EditOp::MdRule
            | EditOp::MdFootnote
            | EditOp::MdImage
                if !r.assist.markdown =>
            {
                Some(strings::NOT_MARKDOWN)
            }
            EditOp::MdTableOp(t) if !table::can(&r.buffer, r.view.sel, t) => {
                if table::in_table(&r.buffer, r.view.sel) {
                    Some(strings::NOT_HERE_IN_TABLE)
                } else {
                    Some(strings::NOT_IN_TABLE)
                }
            }
            EditOp::SortLines(_) | EditOp::ReverseLines | EditOp::UniqueLines
                if !r.view.extra.is_empty() =>
            {
                line_op(&op, "", 0, "", typing::Indent::Tab)
                    .filter(|o| {
                        let (list, at) = selections(r);
                        multiline::too_large(&r.buffer, &list, at, *o)
                    })
                    .map(|_| strings::BLOCK_TOO_LARGE)
            }
            EditOp::JoinLines if !r.view.extra.is_empty() => {
                let (list, at) = selections(r);
                multiline::too_large(&r.buffer, &list, at, LineOp::Join)
                    .then_some(strings::BLOCK_TOO_LARGE)
            }
            EditOp::SortLines(_) | EditOp::ReverseLines | EditOp::UniqueLines
                if lines::block_too_large(&r.buffer, r.view.sel, true) =>
            {
                Some(strings::BLOCK_TOO_LARGE)
            }
            EditOp::JoinLines if lines::block_too_large(&r.buffer, r.view.sel, false) => {
                Some(strings::BLOCK_TOO_LARGE)
            }
            EditOp::ReplaceAll(_)
                if r.scope().map_or(r.buffer.len_bytes(), |s| s.len()) > REPLACE_ALL_MAX_BYTES =>
            {
                Some(strings::TOO_LARGE_FOR_REPLACE_ALL)
            }
            _ => None,
        };
        if let Some(text) = refused {
            self.set_toast(text);
            return false;
        }
        let twin_top = r.twin_top_offset();
        let eol = r.info.eol.dominant();
        let query = match op {
            EditOp::ReplaceOne(_) | EditOp::ReplaceAll(_) => {
                match Query::new(&r.find.text, r.find.options) {
                    Some(q) => Some(q),
                    None => return false,
                }
            }
            _ => None,
        };
        // How many matches Replace all found.
        let mut replaced = None;
        // The range of "in selection" after a Replace all, as the core mapped it.
        let mut new_scope = None;
        // With several carets, typing and removing happen at each of them; anything else
        // goes on with the primary alone.
        let pasted;
        let pieces: Vec<&str>;
        // Tab at several carets inserts one unit of the document's indentation at each.
        let unit_text = r.assist.indent.text();
        // A column selection made by mouse or keys and not changed since.
        let on_column = r
            .view
            .column
            .is_some_and(|c| (c.4, c.5) == (r.view.sel, r.view.extra.len()));
        let column_text =
            on_column && (!r.view.sel.is_empty() || r.view.extra.iter().any(|s| !s.is_empty()));
        // Typing on a column selection that reaches past the end of short lines pads them with
        // spaces up to the rectangle's left edge (virtual space).
        let padded: Option<Vec<String>> = match (&op, r.view.column) {
            (EditOp::Insert(text), Some(c)) if on_column => {
                let mut list = r.view.extra.clone();
                let at = list.partition_point(|s| s.range().start < r.view.sel.range().start);
                list.insert(at, r.view.sel);
                multi::column_pads(&r.buffer, &list, c.1.min(c.3), crate::live::tab_width()).map(
                    |pads| {
                        pads.iter()
                            .map(|&n| format!("{}{text}", " ".repeat(n)))
                            .collect()
                    },
                )
            }
            _ => None,
        };
        let padded_refs: Vec<&str> = padded.iter().flatten().map(String::as_str).collect();
        let multi_op = if padded.is_some() {
            Some(MultiOp::InsertEach(&padded_refs))
        } else if r.view.extra.is_empty() {
            None
        } else {
            match op {
                EditOp::Insert(text) => Some(MultiOp::Insert(text)),
                EditOp::Newline => Some(MultiOp::Insert(eol)),
                EditOp::Indent => Some(MultiOp::Insert(&unit_text)),
                // On a column of text the rows that are only a caret (a short line) are left
                // alone: Backspace and Delete remove what is selected.
                EditOp::Backspace | EditOp::Delete | EditOp::WordLeft | EditOp::WordRight
                    if column_text =>
                {
                    Some(MultiOp::Insert(""))
                }
                EditOp::Backspace => Some(MultiOp::Backspace),
                EditOp::Delete => Some(MultiOp::Delete),
                EditOp::WordLeft => Some(MultiOp::WordLeft),
                EditOp::WordRight => Some(MultiOp::WordRight),
                EditOp::Paste(text) => {
                    pasted = normalize_eols(text, eol);
                    // As many lines as carets: one line to each.
                    // After a column copy the last row may be empty: that is a line too.
                    let carets = r.view.extra.len() + 1;
                    let rows: Vec<&str> = pasted.split(eol).collect();
                    pieces = if on_column && rows.len() == carets {
                        rows
                    } else {
                        pasted
                            .strip_suffix(eol)
                            .unwrap_or(&pasted)
                            .split(eol)
                            .collect()
                    };
                    if pieces.len() == r.view.extra.len() + 1 {
                        Some(MultiOp::InsertEach(&pieces))
                    } else {
                        Some(MultiOp::Insert(&pasted))
                    }
                }
                _ => None,
            }
        };
        if multi_op.is_none()
            && !matches!(
                op,
                EditOp::MdWrap(_) | EditOp::MdLink | EditOp::MdImage | EditOp::SaveOptions(_)
            )
            && line_op(&op, "", 0, "", typing::Indent::Tab).is_none()
        {
            r.view.extra.clear();
        }
        r.view.column = None;
        // The typing help goes first, for one character typed, Enter, Backspace and (in Markdown)
        // Tab and Shift+Tab; `None` is the plain edit below.
        let typed = if column_text && matches!(op, EditOp::Backspace) {
            None
        } else {
            table_keys(r, &op, eol)
                .or_else(|| typing_edit(r, &op, eol))
                .or_else(|| markdown_edit(r, &op))
                .or_else(|| line_edit(r, &op, eol, comment.unwrap_or_default()))
        };
        let state_before = r.history.state();
        let marks_before = matches!(op, EditOp::DeleteBookmarked).then(|| r.bookmarks.clone());
        let (buf, hist, sel) = (&mut r.buffer, &mut r.history, r.view.sel);
        let out = if let Some(out) = typed {
            out
        } else if let Some(multi_op) = multi_op {
            let at = r
                .view
                .extra
                .partition_point(|s| s.range().start < sel.range().start);
            let mut list = std::mem::take(&mut r.view.extra);
            list.insert(at, sel);
            let (out, list, primary) = multi::edit(buf, hist, &list, at, multi_op);
            let mut list = list;
            if !list.is_empty() {
                list.remove(primary.min(list.len() - 1));
            }
            r.view.extra = list;
            out
        } else {
            match op {
                EditOp::ReplaceOne(with) => {
                    let (Some(q), range) = (&query, sel.range()) else {
                        return false;
                    };
                    // In the range, only a match inside it is replaced.
                    if range.is_empty()
                        || r.view
                            .replace_scope
                            .as_ref()
                            .filter(|_| r.view.scope_on)
                            .is_some_and(|s| range.start < s.start || range.end > s.end)
                    {
                        return false;
                    }
                    replace::replace_one(buf, hist, sel, q, range, with, eol)
                }
                EditOp::ReplaceAll(with) => {
                    let Some(q) = &query else { return false };
                    let never = AtomicBool::new(false);
                    let scope = r.view.replace_scope.clone().filter(|_| r.view.scope_on);
                    match scope {
                        Some(range) => {
                            let (out, n, kept) = replace::replace_all_in(
                                buf,
                                hist,
                                sel,
                                q,
                                with,
                                eol,
                                std::slice::from_ref(&range),
                                &never,
                            );
                            replaced = Some(n);
                            // The range stays as the replacement left it.
                            new_scope = kept.into_iter().next();
                            out
                        }
                        None => {
                            let (out, n) =
                                replace::replace_all(buf, hist, sel, q, with, eol, None, &never);
                            replaced = Some(n);
                            out
                        }
                    }
                }
                EditOp::DuplicateLines => lines::duplicate_lines(buf, hist, sel, eol),
                EditOp::MoveLines(down) => lines::move_lines(buf, hist, sel, down, eol),
                EditOp::DeleteLines => lines::delete_lines(buf, hist, sel),
                EditOp::DeleteBookmarked => {
                    lines::delete_marked_lines(buf, hist, sel, &r.bookmarks)
                }
                EditOp::ToggleComment => {
                    lines::toggle_comment(buf, hist, sel, comment.unwrap_or_default())
                }
                EditOp::Case(upper) => lines::change_case(buf, hist, sel, upper),
                EditOp::TrimTrailing => lines::trim_trailing_whitespace(buf, hist, sel),
                EditOp::TabsToSpaces => {
                    lines::tabs_to_spaces(buf, hist, sel, crate::live::tab_width())
                }
                EditOp::SortLines(order) => lines::sort_lines(buf, hist, sel, order),
                EditOp::ReverseLines => lines::reverse_lines(buf, hist, sel),
                EditOp::UniqueLines => lines::unique_lines(buf, hist, sel),
                EditOp::JoinLines => lines::join_lines(buf, hist, sel),
                EditOp::CopyLines(s) => {
                    merge::replace_lines(buf, hist, sel, s.target.clone(), &s.from, eol)
                }
                EditOp::ReplaceRange(start, end, text) => {
                    edit::replace_range(buf, hist, sel, start..end, text)
                }
                EditOp::MdHeading => markdown::cycle_heading(buf, hist, sel),
                EditOp::MdTable => markdown::format_table(buf, hist, sel),
                EditOp::MdTableOp(t) => {
                    table::edit(buf, hist, sel, t, eol).unwrap_or(Outcome { sel, change: None })
                }
                // Done above, with every caret; reaching here is a selection it did not take.
                EditOp::MdWrap(_) | EditOp::MdLink | EditOp::MdImage => {
                    Outcome { sel, change: None }
                }
                EditOp::MdHeadingLevel(level) => markdown::toggle_heading(buf, hist, sel, level),
                EditOp::MdList(kind) => blocks::toggle_list(buf, hist, sel, kind),
                EditOp::MdQuote => blocks::toggle_quote(buf, hist, sel),
                EditOp::MdAlert => blocks::cycle_alert(buf, hist, sel, eol),
                EditOp::MdFence(fence) => blocks::insert_fence(buf, hist, sel, fence, eol),
                EditOp::MdRule => blocks::insert_rule(buf, hist, sel, eol),
                EditOp::SetTask(at, mark) => blocks::set_task(buf, hist, sel, at, mark),
                EditOp::MdFootnote => blocks::footnote(buf, hist, sel, eol),
                EditOp::SaveOptions(prefs) => {
                    mdedit_core::prefs::apply_on_save(buf, hist, sel, prefs, eol)
                }
                EditOp::LineEndings(to) => lines::convert_line_endings(buf, hist, sel, to),
                EditOp::Insert(text) => edit::insert(buf, hist, sel, text),
                EditOp::Paste(text) => {
                    let text = normalize_eols(text, r.info.eol.dominant());
                    edit::insert(buf, hist, sel, &text)
                }
                EditOp::Newline => edit::newline(buf, hist, sel, r.info.eol.dominant(), true),
                EditOp::Backspace => edit::backspace(buf, hist, sel),
                EditOp::Delete => edit::delete(buf, hist, sel),
                EditOp::WordLeft => edit::delete_word_left(buf, hist, sel),
                EditOp::WordRight => edit::delete_word_right(buf, hist, sel),
                EditOp::Indent => match r.assist.indent {
                    // Spaces to the next multiple of the indent size, for a caret or a selection
                    // inside one line; a block of lines gets one unit in front of each line.
                    typing::Indent::Spaces(n)
                        if buf.line_of(sel.range().start) == buf.line_of(sel.range().end) =>
                    {
                        let n = usize::from(n.max(1));
                        let col =
                            multi::display_col(buf, sel.range().start, crate::live::tab_width());
                        edit::insert(buf, hist, sel, &" ".repeat(n - col % n))
                    }
                    unit => edit::indent_with(buf, hist, sel, unit),
                },
                EditOp::Outdent => {
                    edit::outdent_with(buf, hist, sel, r.assist.indent, crate::live::tab_width())
                }
                EditOp::Undo => match edit::undo(buf, hist) {
                    Some(out) => out,
                    None => return false,
                },
                EditOp::Redo => match edit::redo(buf, hist) {
                    Some(out) => out,
                    None => return false,
                },
            }
        };
        let Outcome { sel, change } = out;
        r.view.sel = sel;
        let changed = change.is_some();
        // The extra carets were not moved by the save options: they go when the text changed.
        if changed && matches!(op, EditOp::SaveOptions(_)) {
            r.view.extra.clear();
        }
        let had_scope = new_scope.is_some();
        if let Some(change) = change {
            *revision += 1;
            *discard = false;
            r.revision = *revision;
            r.text_revision = *revision;
            r.changed(&change, twin_top);
            if had_scope {
                r.view.replace_scope = new_scope.take();
            }
            r.bookmarks_after(&op, state_before, marks_before);
            if let Some(s) = service.filter(|_| r.colourable) {
                s.edit(
                    *id,
                    *revision,
                    r.buffer.snapshot(),
                    change.first_line,
                    change.line_delta(),
                );
            }
        }
        // A box ticked on the page is not where the reader is looking in the text.
        if !matches!(op, EditOp::SetTask(..)) {
            crate::view::reveal(r, r.view.sel.caret, false);
        }
        match replaced {
            Some(0) => self.set_toast(strings::NOTHING_TO_REPLACE),
            Some(n) => self.set_toast(&strings::replaced(n)),
            None => {}
        }
        changed
    }

    /// The save options of the preferences, applied to tab `i` before it is written: one undo
    /// step, nothing when nothing differs. Not when the document's encoding cannot hold the text
    /// as it is (the save is refused then and the text must stay as the user left it), and not
    /// for a read-only (lossy) document.
    pub fn apply_save_options(&mut self, i: usize, service: Option<&HighlightService>) {
        let prefs = self.prefs.clone();
        if !prefs.trim_on_save && !prefs.final_newline_on_save {
            return;
        }
        let Some(r) = self.tabs.get(i).and_then(Doc::ready) else {
            return;
        };
        if r.info.lossy || save::first_unencodable(r.buffer.rope(), r.info.encoding).is_some() {
            return;
        }
        self.edit_in(i, EditOp::SaveOptions(&prefs), service);
    }

    /// Takes new preferences: the typing help of every document follows at once.
    pub fn set_prefs(&mut self, prefs: Prefs) {
        for doc in &mut self.tabs {
            if let Some(r) = doc.ready_mut() {
                r.set_assist(&prefs);
            }
        }
        self.prefs = prefs;
    }

    /// Gives every open document the word-wrap setting. Called before each frame, so a
    /// document that has just been read has it too.
    pub fn sync_wrap(&mut self) {
        // A document shown in both panes has its second view as long as the split says so.
        let (same, active) = (self.same_file, self.active);
        if same && self.active_doc().map(|d| d.id) != self.other {
            self.same_file = false;
        }
        for (k, doc) in self.tabs.iter_mut().enumerate() {
            let Some(r) = doc.ready_mut() else { continue };
            let twinned = self.same_file && active == Some(k);
            if twinned && r.twin.is_none() {
                r.twin = Some(Box::new(r.view.twin_of()));
            } else if !twinned && r.twin.is_some() {
                r.twin = None;
            }
            // A compared document shows every line, unwrapped; its folds wait.
            let compared = r.view.align.is_some();
            if r.view.folds.suspended() != compared {
                r.view.folds.suspend(compared);
            }
            // Visual editing wraps the open block to the page's column.
            let visual = self.visual_open && active == Some(k);
            let wrap = (self.wrap || visual) && !compared;
            if r.wrap != wrap {
                r.wrap = wrap;
                // Each of the document's views starts its rows over, with its caret's line in
                // view.
                let start_over = |r: &mut Ready| {
                    r.view.top_row = 0;
                    r.view.left = 0.0;
                    let caret = r.view.sel.caret;
                    crate::view::reveal(r, caret, false);
                };
                start_over(r);
                if r.swap_views() {
                    start_over(r);
                    r.swap_views();
                }
            }
        }
    }

    /// The system's code page, as the encoding menus offer it.
    pub fn legacy(&self) -> Encoding {
        Encoding::Legacy(self.opts.legacy)
    }

    /// Saves the active document in `encoding` from now on. Nothing is written yet: the tab
    /// shows as modified. Refused, with a toast naming the first of them, when the text has a
    /// character the encoding cannot hold. True when the encoding changed.
    pub fn save_in(&mut self, encoding: Encoding) -> bool {
        let Some(doc) = self.active_doc_mut() else {
            return false;
        };
        let Some(r) = doc.ready_mut().filter(|r| !r.info.lossy) else {
            return false;
        };
        if r.info.encoding == encoding {
            return false;
        }
        if let Some((ch, offset)) = save::first_unencodable(r.buffer.rope(), encoding) {
            let line = r.buffer.line_of(offset) + 1;
            let text = strings::cannot_encode(ch, line, &encoding.label());
            self.set_toast(&text);
            return false;
        }
        r.info.encoding = encoding;
        doc.encoding_changed = true;
        doc.discard = false;
        true
    }

    /// Puts the caret of the active document at a line and column, both from 1 and clamped to
    /// the text, and shows it. False without a document.
    pub fn go_to(&mut self, line: usize, col: usize) -> bool {
        let Some(r) = self.active_ready_mut() else {
            return false;
        };
        r.go_to(line, col);
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        true
    }

    /// [`go_to`](Self::go_to) for a request from the other application: when the document's text
    /// is not read yet, the caret goes there as soon as it is.
    pub fn go_to_or_wait(&mut self, line: usize, col: usize) {
        if !self.go_to(line, col)
            && let Some(doc) = self.active_doc_mut()
        {
            doc.pending_goto = Some((line, col));
        }
    }

    /// Goes to the next or the previous bookmark. False when the document has none.
    pub fn go_to_bookmark(&mut self, forward: bool) -> bool {
        let Some(line) = self
            .active_ready()
            .and_then(|r| r.bookmark_from_caret(forward))
        else {
            return false;
        };
        self.go_to(line + 1, 1)
    }

    /// Ends the current undo step of the active document (the caret moved, the focus left).
    pub fn seal(&mut self) {
        if let Some(r) = self.active_ready_mut() {
            r.history.seal();
        }
    }

    // ---- saving ----------------------------------------------------------------------------

    /// Writes tab `i` to its file. `overwrite` skips the check that the file is still the one
    /// that was read. The text is written on this thread: about 0.1 s per 100 MB.
    pub fn save(&mut self, i: usize, overwrite: bool) -> Result<(), SaveFailed> {
        let Some(doc) = self.tabs.get_mut(i) else {
            return Err(SaveFailed::NotSavable);
        };
        let Some(path) = doc.path.clone() else {
            return Err(SaveFailed::Untitled);
        };
        let Some(r) = doc.ready_mut().filter(|r| !r.info.lossy) else {
            return Err(SaveFailed::NotSavable);
        };
        let expected = (!overwrite).then_some(&r.info.stamp);
        let saved = save::save_path(
            &path,
            r.buffer.rope(),
            r.info.encoding,
            expected,
            &AtomicBool::new(false),
        )
        .map_err(SaveFailed::Error)?;
        r.info.stamp = saved.stamp;
        r.info.file_bytes = saved.bytes;
        r.history.mark_saved();
        doc.missing = false;
        doc.changed_on_disk = false;
        doc.discard = false;
        doc.encoding_changed = false;
        self.library_note_saved(&path);
        Ok(())
    }

    /// Writes tab `i` to `path` and makes that its file: the language follows the new name.
    pub fn save_as(
        &mut self,
        i: usize,
        path: &Path,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> Result<(), SaveFailed> {
        let path = canonical_or_absolute(path);
        // Another tab already shows that file: it would then show stale text.
        if let Some(other) = self.index_of(&path).filter(|&o| o != i) {
            let name = self.tabs[other].name();
            return Err(SaveFailed::Error(SaveError::Io(format!(
                "{name} is open in another tab"
            ))));
        }
        let Some(doc) = self.tabs.get_mut(i) else {
            return Err(SaveFailed::NotSavable);
        };
        let old_ext = doc
            .path
            .as_deref()
            .and_then(Path::extension)
            .map(|e| e.to_ascii_lowercase());
        let Some(r) = doc.ready_mut().filter(|r| !r.info.lossy) else {
            return Err(SaveFailed::NotSavable);
        };
        let saved = save::save_path(
            &path,
            r.buffer.rope(),
            r.info.encoding,
            None,
            &AtomicBool::new(false),
        )
        .map_err(SaveFailed::Error)?;
        r.info.stamp = saved.stamp;
        r.info.file_bytes = saved.bytes;
        r.history.mark_saved();
        // The file may have been created just now: its real name is known only after that.
        let path = canonical_or_absolute(&path);
        // A language chosen for the file stays while the extension does (a copy under another
        // name); a new extension, or one that gives that language anyway, takes over.
        let own = language_of(&path, &r.buffer);
        let new_ext = path.extension().map(|e| e.to_ascii_lowercase());
        if !r.language_set || r.language == own || new_ext != old_ext {
            r.language = own;
            r.language_set = false;
        }
        r.ai_switch = None;
        r.set_assist(&self.prefs);
        r.view.colors = LineColors::default();
        r.view.map_colors = LineColors::default();
        if let Some(t) = r.twin.as_deref_mut() {
            t.colors = LineColors::default();
            t.map_colors = LineColors::default();
        }
        r.colourable = false;
        doc.revision += 1;
        let (id, revision) = (doc.id, doc.revision);
        if let Some(s) = service {
            s.close(id);
        }
        let r = doc.ready_mut().expect("checked above");
        r.revision = revision;
        if let (Some(lang), Some(s)) = (r.language, service)
            && lang.limits().allows_file(r.buffer.len_bytes())
        {
            s.open(id, revision, r.buffer.snapshot(), lang, dark);
            r.colourable = true;
        }
        doc.path = Some(path.clone());
        doc.untitled = 0;
        doc.missing = false;
        doc.changed_on_disk = false;
        doc.discard = false;
        doc.encoding_changed = false;
        mdshared_ui::platform::note_recent_document(&path);
        self.library_note_saved(&path);
        self.recents.add(path);
        self.watch_changed = true;
        Ok(())
    }

    /// Tabs with unsaved changes.
    pub fn modified_ids(&self) -> Vec<DocId> {
        self.tabs
            .iter()
            .filter(|d| d.modified())
            .map(|d| d.id)
            .collect()
    }

    // ---- toast -----------------------------------------------------------------------------

    /// The language tab `i`'s name and first line give it, whatever was chosen.
    pub fn own_language(&self, i: usize) -> Option<Language> {
        let doc = self.tabs.get(i)?;
        let r = doc.ready()?;
        let path = doc
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from(doc.name()));
        language_of(&path, &r.buffer)
    }

    /// Makes `language` (`None`: plain text) tab `i`'s, for its typing help, its colours, its
    /// preview and its Markdown tools. Kept as chosen for the file unless it is the one the name
    /// gives, which clears the choice. Nothing is written to the file. Whether it changed.
    pub fn set_language(
        &mut self,
        i: usize,
        language: Option<Language>,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> bool {
        let own = self.own_language(i);
        let Some(doc) = self.tabs.get_mut(i) else {
            return false;
        };
        let Some(r) = doc.ready_mut() else {
            return false;
        };
        // A language set any way but by the AI is not taken back by an undo.
        r.ai_switch = None;
        let set = language != own;
        if r.language == language && r.language_set == set {
            return false;
        }
        let recolour = r.language != language;
        r.language = language;
        r.language_set = set;
        r.set_assist(&self.prefs);
        if !recolour {
            return true;
        }
        // Coloured again from the start, as after Save as gave the file another name.
        r.view.colors = LineColors::default();
        r.view.map_colors = LineColors::default();
        if let Some(t) = r.twin.as_deref_mut() {
            t.colors = LineColors::default();
            t.map_colors = LineColors::default();
        }
        r.colourable = false;
        doc.revision += 1;
        let (id, revision) = (doc.id, doc.revision);
        if let Some(s) = service {
            s.close(id);
        }
        let r = doc.ready_mut().expect("checked above");
        r.revision = revision;
        if let (Some(lang), Some(s)) = (r.language, service)
            && lang.limits().allows_file(r.buffer.len_bytes())
        {
            s.open(id, revision, r.buffer.snapshot(), lang, dark);
            r.colourable = true;
        }
        true
    }

    /// Takes back what the AI's switch to Markdown did, for every document undone back to the
    /// state before it: its language as it was, and the rename bar. Whether anything changed.
    pub fn drop_undone_switches(&mut self, service: Option<&HighlightService>, dark: bool) -> bool {
        let mut changed = false;
        for i in 0..self.tabs.len() {
            let Some((_, language)) = self.tabs[i]
                .ready()
                .and_then(|r| r.ai_switch.filter(|s| r.history.state() == s.0))
            else {
                continue;
            };
            self.set_language(i, language, service, dark);
            if self.rename_offer == Some(self.tabs[i].id) {
                self.rename_offer = None;
            }
            changed = true;
        }
        changed
    }

    /// A file was moved by "Move the notes…" from `from` to `to`: a tab open on it follows it,
    /// so it does not read as gone. Its text, changes and history are kept; nothing is read. The
    /// recent files, its place and its bookmarks follow it too, as a rename's do (audit 4, F11d).
    pub(crate) fn follow_resolved_move(&mut self, from: &Path, to: &Path) {
        self.follow_resolved_move_in(from, to, |_| true);
    }

    pub(crate) fn follow_resolved_move_in(
        &mut self,
        from: &Path,
        to: &Path,
        eligible: impl Fn(DocId) -> bool,
    ) {
        for doc in &mut self.tabs {
            if eligible(doc.id) && doc.path.as_deref().is_some_and(|p| same_path(p, from)) {
                doc.path = Some(to.to_path_buf());
                self.watch_changed = true;
            }
        }
        if let Some(place) = self.places.get(from) {
            self.places.put(from, crate::places::Place::default());
            self.places.put(to, place);
        }
        if let Some(lines) = self.marks.lines(from).map(<[usize]>::to_vec) {
            self.marks.put(from, &[]);
            self.marks.put(to, &lines);
        }
        if self.recents.paths().iter().any(|p| same_path(p, from)) {
            // In their order: each is added again, the oldest first.
            let paths = self.recents.paths().to_vec();
            self.recents.clear();
            for p in paths.iter().rev() {
                self.recents.add(if same_path(p, from) {
                    to.to_path_buf()
                } else {
                    p.clone()
                });
            }
        }
    }

    /// What the rename bar offers while it shows: the tab offered is the active one, has a file
    /// and is Markdown, but its name does not say so. Its name now and the file offered.
    pub fn rename_bar(&self) -> Option<(String, PathBuf)> {
        let doc = self
            .active_doc()
            .filter(|d| Some(d.id) == self.rename_offer)?;
        let path = doc.path.as_deref()?;
        (doc.is_markdown() && !is_markdown_name(path))
            .then(|| (doc.name(), path.with_extension("md")))
    }

    /// Renames tab `i`'s file to `to` and makes that its file, keeping the tab, its text, its
    /// unsaved changes and its undo history; the session and the recent files follow. A name
    /// that is already a file, or open in another tab, is refused and nothing changes. The
    /// language follows the new name unless one was chosen that the name does not give.
    pub fn rename(
        &mut self,
        i: usize,
        to: &Path,
        service: Option<&HighlightService>,
        dark: bool,
    ) -> Result<(), String> {
        let Some(from) = self.tabs.get(i).and_then(|d| d.path.clone()) else {
            return Err("This tab has no file to rename.".into());
        };
        let to_name = to
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if same_path(&from, to) {
            return Ok(());
        }
        let taken = || format!("{to_name} already exists. Nothing was renamed.");
        // Anything at that name, or a name that cannot be looked at, is not taken over.
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(taken());
        }
        if self.index_of(to).is_some_and(|o| o != i) {
            return Err(format!(
                "{to_name} is open in another tab. Nothing was renamed."
            ));
        }
        let on_disk = match std::fs::symlink_metadata(&from) {
            // The file is no longer on disk: only the tab's name changes (saving writes it).
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            // A move that never replaces a file, which may have appeared since the look above.
            _ => {
                move_no_replace(&from, to).map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        taken()
                    } else {
                        format!("Could not rename to {to_name}: {e}")
                    }
                })?;
                true
            }
        };
        let to = canonical_or_absolute(to);
        self.tabs[i].path = Some(to.clone());
        if !on_disk && let Some(r) = self.tabs[i].ready_mut() {
            // Nothing is there yet: what Save expects to find, so it writes without asking.
            r.info.stamp = mdshared_app::files::stamp(&to);
        }
        // The old name's place goes; the tab's own is taken from it when the session is written.
        self.places.put(&from, crate::places::Place::default());
        // Bookmarks the old name left from an earlier closing go to the new one.
        if let Some(lines) = self.marks.lines(&from).map(<[usize]>::to_vec) {
            self.marks.put(&from, &[]);
            self.marks.put(&to, &lines);
        }
        self.recents.remove(&from);
        self.recents.add(to.clone());
        mdshared_ui::platform::note_recent_document(&to);
        self.watch_changed = true;
        let own = self.own_language(i);
        if let Some((lang, set)) = self.tabs[i].ready().map(|r| (r.language, r.language_set)) {
            let keep = if set && lang != own { lang } else { own };
            self.set_language(i, keep, service, dark);
        }
        Ok(())
    }

    /// A status message: it takes the place of the toasts showing (a step, a readout, a
    /// refusal, a progress and its result), so a message said again changes in place.
    pub fn set_toast(&mut self, text: &str) {
        self.put_toast(text, false, None);
    }

    /// A status message that says something did not work: as `set_toast`, with a warning glyph.
    pub fn fail_toast(&mut self, text: &str) {
        self.put_toast(text, false, Some(crate::chrome::glyph::WARN));
    }

    /// A one-shot confirmation of an event of its own ("File path copied", "Image saved as
    /// …"): it comes in under the toasts still showing instead of taking their place. Said
    /// again it never stands twice: it keeps its own toast while it is the newest, and moves to
    /// the bottom when one above it is the toast it repeats.
    pub fn confirm_toast(&mut self, text: &str) {
        self.put_toast(text, true, Some(crate::chrome::glyph::CHECK));
    }

    fn put_toast(&mut self, text: &str, stack: bool, glyph: Option<&'static str>) {
        self.toast_glyph = glyph;
        self.toast_serial = self.toast_serial.wrapping_add(1);
        self.toast = Some((
            text.to_string(),
            Instant::now() + Duration::from_millis(strings::TOAST_MS),
            stack,
            self.toast_serial,
        ));
    }

    /// The last message as set, fresh or not, for the toasts to follow.
    pub fn toast_line(&self) -> Option<crate::motion::ToastLine<'_>> {
        self.toast
            .as_ref()
            .map(|(text, until, stack, serial)| crate::motion::ToastLine {
                serial: *serial,
                text,
                until: *until,
                stack: *stack,
                glyph: self.toast_glyph,
            })
    }

    pub fn clear_toast(&mut self) {
        self.toast = None;
    }

    /// The status message while it is fresh. The window shows it as toasts
    /// (`Motion::sync_toasts`, from `toast_line`); the tests read it here.
    #[cfg(test)]
    pub fn toast(&self, now: Instant) -> Option<&str> {
        self.toast
            .as_ref()
            .filter(|(_, until, ..)| *until > now)
            .map(|(t, ..)| t.as_str())
    }

    /// The toast for a file shown with replaced bytes, or one that holds NUL characters (most
    /// likely not text), once per document.
    fn toast_lossy(&mut self, i: usize) {
        let doc = &mut self.tabs[i];
        let Some(info) = doc.ready().map(|r| &r.info) else {
            return;
        };
        let text = if info.lossy {
            strings::lossy_toast(&doc.name())
        } else if info.has_nul {
            strings::binary_toast(&doc.name())
        } else {
            return;
        };
        if !doc.lossy_toasted {
            doc.lossy_toasted = true;
            self.set_toast(&text);
        }
    }

    // ---- colours ---------------------------------------------------------------------------

    /// Takes in colours from the highlight worker. True if the active document's changed.
    pub fn colored(&mut self, results: Vec<Colored>) -> bool {
        let active = self.active_doc().map(|d| d.id);
        let mut changed = false;
        for c in results {
            let Some(doc) = self.tabs.iter_mut().find(|d| d.id == c.doc) else {
                continue;
            };
            if doc.revision != c.revision {
                continue;
            }
            let id = doc.id;
            if let Some(r) = doc.ready_mut().filter(|r| r.colourable) {
                // The answer is for the view that asked: a document shown twice has two.
                let view = if r.view.slot == c.slot {
                    &mut r.view
                } else {
                    match r.twin.as_deref_mut().filter(|t| t.slot == c.slot) {
                        Some(t) => t,
                        None => continue,
                    }
                };
                // The minimap's window has its own store: it is not what the text view shows.
                let store = if c.map {
                    &mut view.map_colors
                } else {
                    &mut view.colors
                };
                store.first = c.first_line;
                store.lines = c.lines;
                store.dark = c.dark;
                store.partial = c.partial;
                store.generation += 1;
                changed |= Some(id) == active;
            }
        }
        changed
    }

    // ---- find ------------------------------------------------------------------------------

    /// Sets the active document's query. Searches at once up to `SYNC_FIND_BYTES`, else on a
    /// thread; then goes to the first match at or after the selection.
    pub fn find_set(&mut self, text: &str, options: FindOptions) {
        if let Some(i) = self.active {
            self.navigation_revision = self.navigation_revision.wrapping_add(1);
            self.find_in(i, text, options, true, false);
        }
    }

    /// Searches the active document again after edits (its matches were only moved along).
    pub fn refind(&mut self) {
        if let Some(i) = self.active
            && let Some(r) = self.tabs[i].ready()
            && r.find.stale
        {
            let (text, options) = (r.find.text.clone(), r.find.options);
            self.find_in(i, &text, options, false, true);
        }
    }

    /// The active document's matches are waiting for a new search.
    pub fn find_stale(&self) -> bool {
        self.active_ready().is_some_and(|r| r.find.stale)
    }

    fn find_in(&mut self, i: usize, text: &str, options: FindOptions, go: bool, force: bool) {
        let (tx, waker) = (self.find_done.clone(), self.waker.clone());
        let doc = &mut self.tabs[i];
        let (id, revision) = (doc.id, doc.revision);
        let Some(r) = doc.ready_mut() else { return };
        if r.find.text == text && r.find.options == options && !force {
            return;
        }
        r.find.cancel();
        r.find.text = text.to_string();
        r.find.options = options;
        r.find.error = Query::check(text, options).err();
        r.find.matches.clear();
        r.find.capped = false;
        r.view.find_current = None;
        if let Some(t) = r.twin.as_deref_mut() {
            t.find_current = None;
        }
        r.find.searching = false;
        r.find.stale = false;
        r.find.generation += 1;
        let Some(query) = Query::new(text, options) else {
            return;
        };
        if r.buffer.len_bytes() <= SYNC_FIND_BYTES {
            let m = find::find_all(r.buffer.rope(), &query, FIND_CAP, &AtomicBool::new(false));
            take_matches(r, m, go);
            return;
        }
        r.find.searching = true;
        let cancel = Arc::new(AtomicBool::new(false));
        r.find.cancel = Some(cancel.clone());
        let rope = r.buffer.snapshot();
        let text = text.to_string();
        std::thread::spawn(move || {
            let m = find::find_all(&rope, &query, FIND_CAP, &cancel);
            if m.cancelled {
                return;
            }
            tx.lock().unwrap().push(FindDone {
                doc: id,
                revision,
                text,
                options,
                kind: FindKind::All(m),
            });
            waker(Wake::Found);
        });
    }

    /// Goes to the next or previous match, wrapping. Past the last kept match of a capped
    /// search, `find_next` looks further from the caret.
    /// When the replace strip opens: a selection over more than one line becomes the range
    /// Replace is limited to, with its toggle on; any other leaves no range.
    ///
    /// `already_open`: the strip was open (Escape only takes the keyboard out of the find box,
    /// it does not close the strip) and Replace is asked again: a selection over several lines
    /// then becomes the range, as on opening; any other leaves what the strip has as it is.
    pub fn capture_replace_scope(&mut self, already_open: bool) {
        let Some(r) = self.active_ready_mut() else {
            return;
        };
        let range = r.view.sel.range();
        let multi = r.buffer.line_of(range.start) != r.buffer.line_of(range.end);
        if already_open && !multi {
            return;
        }
        r.view.replace_scope = multi.then_some(range);
        r.view.scope_on = multi;
        r.fit_current_to_scope();
    }

    /// The strip closed: no document keeps a range.
    pub fn clear_replace_scope(&mut self) {
        for d in &mut self.tabs {
            if let Some(r) = d.ready_mut() {
                r.view.replace_scope = None;
                r.view.scope_on = false;
                if let Some(t) = r.twin.as_deref_mut() {
                    t.replace_scope = None;
                    t.scope_on = false;
                }
            }
        }
    }

    /// Goes to the next (or previous) match inside the range Replace is limited to, round the
    /// range's ends; with no range this is `find_step`.
    pub fn find_step_scoped(&mut self, forward: bool) {
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        let Some(r) = self.active_ready_mut() else {
            return;
        };
        if r.scope().is_none() {
            return self.find_step(forward);
        };
        let m = &r.find.matches;
        let Range { start: lo, end: hi } = r.match_window();
        if r.find.text.is_empty() || lo == hi {
            return;
        }
        let sel = r.view.sel.range();
        let k = if forward {
            let k = find::first_at_or_after(m, sel.end);
            if (lo..hi).contains(&k) { k } else { lo }
        } else {
            let k = find::first_at_or_after(m, sel.start);
            if k > lo && k <= hi { k - 1 } else { hi - 1 }
        };
        r.view.find_current = Some(k);
        r.find.generation += 1;
        let range = m[k].clone();
        r.select_and_reveal(range);
    }

    pub fn find_step(&mut self, forward: bool) {
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        let (tx, waker) = (self.find_done.clone(), self.waker.clone());
        let Some(doc) = self.active_doc_mut() else {
            return;
        };
        let (id, revision) = (doc.id, doc.revision);
        let Some(r) = doc.ready_mut() else { return };
        let f = &r.find;
        if f.text.is_empty() || f.searching || f.matches.is_empty() {
            return;
        }
        let n = f.matches.len();
        let sel = r.view.sel.range();
        // The index to go to, or None to look past the kept matches from `from`.
        let (next, from) = match (r.view.find_current, forward) {
            (Some(i), true) if i + 1 < n => (Some(i + 1), 0),
            (Some(i), true) => ((!f.capped).then_some(0), f.matches[i].end),
            (Some(0), false) => ((!f.capped).then_some(n - 1), f.matches[0].start),
            (Some(i), false) => (Some(i - 1), 0),
            (None, true) => {
                let k = find::first_at_or_after(&f.matches, sel.end);
                if k < n {
                    (Some(k), 0)
                } else {
                    ((!f.capped).then_some(0), sel.end)
                }
            }
            (None, false) => {
                let k = find::first_at_or_after(&f.matches, sel.start);
                if k > 0 {
                    (Some(k - 1), 0)
                } else {
                    ((!f.capped).then_some(n - 1), sel.start)
                }
            }
        };
        if let Some(k) = next {
            r.view.find_current = Some(k);
            r.find.generation += 1;
            let range = r.find.matches[k].clone();
            r.select_and_reveal(range);
            return;
        }
        let Some(query) = Query::new(&r.find.text, r.find.options) else {
            return;
        };
        if r.buffer.len_bytes() <= SYNC_FIND_BYTES {
            let found = find::find_next(
                r.buffer.rope(),
                &query,
                from,
                forward,
                true,
                &AtomicBool::new(false),
            );
            take_next(r, found);
            return;
        }
        r.find.searching = true;
        r.find.generation += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        r.find.cancel = Some(cancel.clone());
        let rope = r.buffer.snapshot();
        let (text, options) = (r.find.text.clone(), r.find.options);
        std::thread::spawn(move || {
            let found = find::find_next(&rope, &query, from, forward, true, &cancel);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            tx.lock().unwrap().push(FindDone {
                doc: id,
                revision,
                text,
                options,
                kind: FindKind::Next(found),
            });
            waker(Wake::Found);
        });
    }

    /// Takes in finished searches. True if the active document's changed.
    pub fn drain_finds(&mut self) -> bool {
        let active = self.active_doc().map(|d| d.id);
        let mut changed = false;
        let all = std::mem::take(&mut *self.find_done.lock().unwrap());
        for done in all {
            let Some(doc) = self.tabs.iter_mut().find(|d| d.id == done.doc) else {
                continue;
            };
            if doc.revision != done.revision {
                continue;
            }
            let id = doc.id;
            let Some(r) = doc.ready_mut() else { continue };
            if r.find.text != done.text || r.find.options != done.options {
                continue;
            }
            r.find.cancel = None;
            match done.kind {
                FindKind::All(m) => take_matches(r, m, Some(id) == active),
                FindKind::Next(found) => take_next(r, found),
            }
            changed |= Some(id) == active;
        }
        changed
    }

    /// Clears the query of every document.
    pub fn find_clear(&mut self) {
        for d in &mut self.tabs {
            if let Some(r) = d.ready_mut()
                && !r.find.text.is_empty()
            {
                r.find.cancel();
                let generation = r.find.generation + 1;
                r.find = FindState {
                    generation,
                    ..FindState::default()
                };
            }
        }
    }
}

fn take_matches(r: &mut Ready, m: Matches, go: bool) {
    r.find.searching = false;
    r.find.matches = m.ranges;
    r.find.capped = m.capped;
    r.find.generation += 1;
    if r.find.matches.is_empty() {
        r.view.find_current = None;
        if let Some(t) = r.twin.as_deref_mut() {
            t.find_current = None;
        }
        return;
    }
    // Each view's current match is the first from its own caret.
    let first_from = |matches: &[Range<usize>], from: usize| {
        let k = find::first_at_or_after(matches, from);
        if k >= matches.len() { 0 } else { k }
    };
    r.view.find_current = Some(first_from(&r.find.matches, r.view.sel.range().start));
    if let Some(t) = r.twin.as_deref_mut() {
        t.find_current = Some(first_from(&r.find.matches, t.sel.range().start));
    }
    r.fit_current_to_scope();
    if r.swap_views() {
        r.fit_current_to_scope();
        r.swap_views();
    }
    if go && let Some(k) = r.view.find_current {
        let range = r.find.matches[k].clone();
        r.select_and_reveal(range);
    }
}

fn take_next(r: &mut Ready, found: Option<Range<usize>>) {
    r.find.searching = false;
    r.find.generation += 1;
    let Some(range) = found else { return };
    r.view.find_current = r.find.matches.iter().position(|m| *m == range);
    r.select_and_reveal(range);
}

/// One typed character, Enter, Backspace or (in Markdown) Tab through the typing help, for the
/// primary caret and the others alike. `None` when the help has nothing to do (or is off): the
/// plain edit follows. On `Some` the selections are already set (`r.sel` and `r.extra`).
fn typing_edit(r: &mut Ready, op: &EditOp, eol: &str) -> Option<Outcome> {
    let cfg = r.assist;
    if !cfg.auto_pair && !cfg.auto_indent {
        return None;
    }
    enum Key {
        Char(char),
        Enter,
        Backspace,
        Tab(bool),
    }
    let key = match op {
        EditOp::Insert(t) => {
            let mut chars = t.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Char(c),
                _ => return None,
            }
        }
        EditOp::Newline => Key::Enter,
        EditOp::Backspace => Key::Backspace,
        // Tab is a list's only with one caret, and only in Markdown.
        EditOp::Indent if r.view.extra.is_empty() => Key::Tab(false),
        EditOp::Outdent if r.view.extra.is_empty() => Key::Tab(true),
        _ => return None,
    };
    if let Key::Tab(outdent) = key {
        let out = typing::list_indent(&mut r.buffer, &mut r.history, r.view.sel, outdent, &cfg)?;
        return Some(out);
    }
    // The selections in document order, and where the primary is among them.
    let at = r
        .view
        .extra
        .partition_point(|s| s.range().start < r.view.sel.range().start);
    let mut list = r.view.extra.clone();
    list.insert(at, r.view.sel);
    let typed = match key {
        Key::Char(c) => typing::type_char(&mut r.buffer, &mut r.history, &list, at, c, &cfg),
        Key::Enter => typing::enter(&mut r.buffer, &mut r.history, &list, at, eol, &cfg),
        Key::Backspace => typing::backspace(&mut r.buffer, &mut r.history, &list, at, &cfg),
        Key::Tab(_) => None,
    };
    let (out, mut list, primary) = typed?;
    if list.is_empty() {
        return None;
    }
    let primary = primary.min(list.len() - 1);
    let sel = list.remove(primary);
    r.view.extra = list;
    Some(Outcome { sel, ..out })
}

/// The selections of `r` in document order and where the primary is among them.
fn selections(r: &Ready) -> (Vec<Selection>, usize) {
    let at = r
        .view
        .extra
        .partition_point(|s| s.range().start < r.view.sel.range().start);
    let mut list = r.view.extra.clone();
    list.insert(at, r.view.sel);
    (list, at)
}

/// The line command `op` is, for [`multiline`]; `None` for any other op.
fn line_op<'a>(
    op: &EditOp<'_>,
    eol: &'a str,
    tab: usize,
    comment: &'a str,
    indent: typing::Indent,
) -> Option<LineOp<'a>> {
    Some(match op {
        EditOp::DuplicateLines => LineOp::Duplicate(eol),
        EditOp::MoveLines(down) => LineOp::Move(*down),
        EditOp::DeleteLines => LineOp::Delete,
        EditOp::ToggleComment => LineOp::Comment(comment),
        EditOp::Case(upper) => LineOp::Case(*upper),
        EditOp::TrimTrailing => LineOp::Trim,
        EditOp::TabsToSpaces => LineOp::TabsToSpaces(tab),
        EditOp::LineEndings(to) => LineOp::LineEndings(to),
        EditOp::SortLines(order) => LineOp::Sort(*order),
        EditOp::ReverseLines => LineOp::Reverse,
        EditOp::UniqueLines => LineOp::Unique,
        EditOp::JoinLines => LineOp::Join,
        EditOp::Outdent => LineOp::Outdent(indent, tab),
        EditOp::MdHeading => LineOp::Heading,
        EditOp::MdTable => LineOp::Table,
        _ => return None,
    })
}

/// The line commands with several carets: each acts on every selection, as one undo step (the
/// rules are in `mdedit_core::multiline`). `None` with one caret, or for any other command.
fn line_edit(r: &mut Ready, op: &EditOp, eol: &str, comment: &str) -> Option<Outcome> {
    if r.view.extra.is_empty() {
        return None;
    }
    let op = line_op(op, eol, crate::live::tab_width(), comment, r.assist.indent)?;
    let (list, at) = selections(r);
    let (out, mut list, primary) = multiline::run(&mut r.buffer, &mut r.history, &list, at, op);
    let primary = primary.min(list.len().saturating_sub(1));
    if list.is_empty() {
        return None;
    }
    let sel = list.remove(primary);
    r.view.extra = list;
    Some(Outcome { sel, ..out })
}

/// Tab, Shift+Tab and Enter in a Markdown pipe table: to the next or previous cell, a new row.
/// With one caret only, and `None` (the plain keys) where the caret is not in a table, a
/// selection spans lines, or Enter is not at the end of a row.
fn table_keys(r: &mut Ready, op: &EditOp, eol: &str) -> Option<Outcome> {
    if !r.assist.markdown || !r.view.extra.is_empty() {
        return None;
    }
    let (buf, hist, sel) = (&mut r.buffer, &mut r.history, r.view.sel);
    match op {
        EditOp::Indent => table::next_cell(buf, hist, sel, false, eol),
        EditOp::Outdent => table::next_cell(buf, hist, sel, true, eol),
        EditOp::Newline => table::row_after(buf, hist, sel, eol),
        _ => None,
    }
}

/// Markdown's wrap and link commands, for every caret. `None` when they do nothing.
fn markdown_edit(r: &mut Ready, op: &EditOp) -> Option<Outcome> {
    if !matches!(op, EditOp::MdWrap(_) | EditOp::MdLink | EditOp::MdImage) {
        return None;
    }
    let at = r
        .view
        .extra
        .partition_point(|s| s.range().start < r.view.sel.range().start);
    let mut list = r.view.extra.clone();
    list.insert(at, r.view.sel);
    let typed = match op {
        EditOp::MdWrap(marker) => {
            markdown::toggle_wrap(&mut r.buffer, &mut r.history, &list, at, marker)
        }
        EditOp::MdImage => markdown::image_from_selection(&mut r.buffer, &mut r.history, &list, at),
        _ => markdown::link_from_selection(&mut r.buffer, &mut r.history, &list, at),
    };
    let (out, mut list, primary) = typed?;
    if list.is_empty() {
        return None;
    }
    let sel = list.remove(primary.min(list.len() - 1));
    r.view.extra = list;
    Some(Outcome { sel, ..out })
}

/// A range of the text after `change` replaced `at..at + removed` with `inserted` bytes: what
/// is before it stays, what is after it moves, a start inside the replaced text goes to its
/// start and an end inside it to the end of what replaced it.
fn map_scope(range: Range<usize>, change: &Change) -> Range<usize> {
    let (at, gone) = (change.at, change.removed);
    let start = if range.start <= at {
        range.start
    } else if range.start >= at + gone {
        range.start - gone + change.inserted
    } else {
        at
    };
    let end = if range.end <= at {
        range.end
    } else if range.end >= at + gone {
        range.end - gone + change.inserted
    } else {
        at + change.inserted
    };
    start..end.max(start)
}

/// Where `d` stands in the session's list of pinned tabs, if it is there.
fn pin_place(pins: &[crate::session::Pin], d: &Doc) -> Option<usize> {
    use crate::session::Pin;
    pins.iter().position(|p| match (p, &d.path) {
        (Pin::File(f), Some(path)) => f == path,
        (Pin::Untitled(n), None) => *n == d.untitled,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32, c: u8) -> Span {
        Span {
            start,
            end,
            color: [c, c, c],
        }
    }

    #[test]
    fn colour_spans_follow_an_edit() {
        // "let x = 1;" as [0,3) [3,8) [8,10)
        let base = vec![span(0, 3, 1), span(3, 8, 2), span(8, 10, 3)];
        // Typing inside the middle span grows it.
        let mut s = base.clone();
        shift_spans(&mut s, 5, 0, 2);
        assert_eq!(s, [span(0, 3, 1), span(3, 10, 2), span(10, 12, 3)]);
        // Typing at a boundary goes to the span that starts there.
        let mut s = base.clone();
        shift_spans(&mut s, 3, 0, 1);
        assert_eq!(s, [span(0, 3, 1), span(3, 9, 2), span(9, 11, 3)]);
        // Typing at the line's end grows the last span.
        let mut s = base.clone();
        shift_spans(&mut s, 10, 0, 4);
        assert_eq!(s, [span(0, 3, 1), span(3, 8, 2), span(8, 14, 3)]);
        // Removing across spans closes the gap; a span removed whole is dropped.
        let mut s = base.clone();
        shift_spans(&mut s, 2, 7, 0);
        assert_eq!(s, [span(0, 2, 1), span(2, 3, 3)]);
        // Replacing the whole line.
        let mut s = base.clone();
        shift_spans(&mut s, 0, 10, 3);
        assert_eq!(s, [span(0, 3, 1)]);
        // The rest of the line went to another line.
        let mut s = base.clone();
        shift_spans(&mut s, 4, usize::MAX / 2, 0);
        assert_eq!(s, [span(0, 3, 1), span(3, 4, 2)]);
        // Whatever the edit, spans stay sorted, contiguous and non-empty.
        for rel in 0..=10 {
            for removed in 0..=(10 - rel) {
                for inserted in 0..3 {
                    let mut s = base.clone();
                    shift_spans(&mut s, rel, removed, inserted);
                    let mut at = s.first().map_or(0, |x| x.start);
                    for x in &s {
                        assert!(
                            x.start == at && x.end > x.start,
                            "{rel} {removed} {inserted}"
                        );
                        at = x.end;
                    }
                    assert!(at as usize <= 10 - removed + inserted);
                }
            }
        }
    }

    fn file_docs(name: &str, text: &[u8]) -> (Docs, usize, PathBuf, PathBuf) {
        // One folder per call: tests of one process run in parallel (audit 1 round 3, #11).
        static CALL: AtomicU64 = AtomicU64::new(0);
        let n = CALL.fetch_add(1, Ordering::Relaxed);
        let dir = mdshared_app::paths::canonical_or_absolute(&std::env::temp_dir())
            .join(format!("mdedit-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("file.txt");
        std::fs::write(&path, text).unwrap();
        let mut d = docs();
        let i = d.open(&path);
        d.load_now(i, None, false);
        (d, i, path, dir)
    }

    fn text_of(d: &Docs, i: usize) -> String {
        let r = d.tabs[i].ready().unwrap();
        let mut s = String::new();
        r.buffer.text(0..r.buffer.len_bytes(), &mut s);
        s
    }

    #[test]
    fn a_new_document_has_no_file_until_save_as() {
        let (mut d, i, path, dir) = file_docs("new", b"one\n");
        let n = d.new_untitled();
        assert_eq!(d.active(), Some(n));
        assert_eq!(d.tabs[n].name(), "Untitled 1");
        assert_eq!(d.labels(), ["file.txt", "Untitled 1"]);
        assert!(!d.tabs[n].modified());
        // It is not a session tab or a watched file, and nothing reads it.
        assert_eq!(d.paths(), [d.tabs[i].path.clone().unwrap()]);
        assert_eq!(d.active_among_paths(), 0);
        d.reload_active();
        d.check_changed();
        assert!(!d.tabs[n].is_loading() && !d.tabs[n].missing);
        // A second one takes the next number; a closed one's number is free again.
        let m = d.new_untitled();
        assert_eq!(d.tabs[m].name(), "Untitled 2");
        d.close(m, None);
        d.activate(n);
        assert!(d.edit(EditOp::Insert("\u{15f}"), None));
        assert!(d.edit(EditOp::Newline, None));
        assert!(d.tabs[n].modified());
        assert_eq!(d.labels(), ["file.txt", "\u{2022} Untitled 1"]);
        // Save needs a name first.
        assert!(matches!(d.save(n, false), Err(SaveFailed::Untitled)));
        // A file open in another tab is refused; a new name is taken.
        assert!(d.save_as(n, &path, None, false).is_err());
        let to = dir.join("made.rs");
        d.save_as(n, &to, None, false).unwrap();
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(
            std::fs::read(&to).unwrap(),
            format!("\u{15f}{eol}").as_bytes()
        );
        assert_eq!(d.tabs[n].name(), "made.rs");
        assert!(!d.tabs[n].modified() && d.tabs[n].path.is_some());
        assert_eq!(d.paths().len(), 2);
        assert_eq!(d.active_among_paths(), 1);
        d.save(n, false).unwrap();
        // The freed number is used again.
        let k = d.new_untitled();
        assert_eq!(d.tabs[k].name(), "Untitled 1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_commands_go_through_the_document() {
        let (mut d, i, _path, dir) = file_docs("lines", b"one\r\n  two  \r\n\tthree\r\n");
        let caret = |d: &mut Docs, at: usize| {
            d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(at);
        };
        // A plain text file has no line comment: nothing changes and a toast says so.
        assert!(!d.edit(EditOp::ToggleComment, None));
        assert!(!d.tabs[i].modified());
        assert!(d.edit(EditOp::DuplicateLines, None));
        assert_eq!(text_of(&d, i), "one\r\none\r\n  two  \r\n\tthree\r\n");
        assert!(d.edit(EditOp::MoveLines(true), None));
        assert_eq!(text_of(&d, i), "one\r\n  two  \r\none\r\n\tthree\r\n");
        assert!(d.edit(EditOp::DeleteLines, None));
        assert_eq!(text_of(&d, i), "one\r\n  two  \r\n\tthree\r\n");
        assert!(d.edit(EditOp::TrimTrailing, None));
        assert_eq!(text_of(&d, i), "one\r\n  two\r\n\tthree\r\n");
        assert!(d.edit(EditOp::TabsToSpaces, None));
        assert_eq!(text_of(&d, i), "one\r\n  two\r\n    three\r\n");
        // Case needs a selection.
        caret(&mut d, 0);
        assert!(!d.edit(EditOp::Case(true), None));
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 3,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Case(true), None));
        assert_eq!(text_of(&d, i), "ONE\r\n  two\r\n    three\r\n");
        // Each was one undo step, and the line-ending counts followed.
        let eol = d.tabs[i].ready().unwrap().info.eol;
        assert_eq!((eol.crlf, eol.lf, eol.cr), (3, 0, 0));
        for _ in 0..6 {
            assert!(d.edit(EditOp::Undo, None));
        }
        assert_eq!(text_of(&d, i), "one\r\n  two  \r\n\tthree\r\n");
        assert!(!d.tabs[i].modified());
        // With a language, the comment is its own.
        let rs = dir.join("a.rs");
        std::fs::write(&rs, "fn a() {}\n").unwrap();
        let k = d.open(&rs);
        d.load_now(k, None, false);
        assert!(d.edit(EditOp::ToggleComment, None));
        assert_eq!(text_of(&d, k), "// fn a() {}\n");
        assert!(d.edit(EditOp::ToggleComment, None));
        assert_eq!(text_of(&d, k), "fn a() {}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_commands_sort_reverse_dedupe_and_join_in_one_undo_step_each() {
        let (mut d, i, _path, dir) = file_docs("linecmds", b"b\nA\nb\nc\n");
        // Whole document when nothing is selected.
        assert!(d.edit(EditOp::SortLines(lines::SortOrder::Ascending), None));
        assert_eq!(text_of(&d, i), "A\nb\nb\nc\n");
        assert!(d.edit(EditOp::UniqueLines, None));
        assert_eq!(text_of(&d, i), "A\nb\nc\n");
        assert!(d.edit(EditOp::ReverseLines, None));
        assert_eq!(text_of(&d, i), "c\nb\nA\n");
        assert!(d.edit(EditOp::SortLines(lines::SortOrder::IgnoreCase), None));
        assert_eq!(text_of(&d, i), "A\nb\nc\n");
        assert!(d.edit(EditOp::SortLines(lines::SortOrder::Descending), None));
        assert_eq!(text_of(&d, i), "c\nb\nA\n");
        // Join: the caret's line with the next; one Undo takes each back.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(0);
        assert!(d.edit(EditOp::JoinLines, None));
        assert_eq!(text_of(&d, i), "c b\nA\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "c\nb\nA\n");
        // Nothing to change: no change, no history entry.
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "A\nb\nc\n");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn typing_help_pairs_undoes_in_one_step_and_works_at_every_caret() {
        let (mut d, i, _path, dir) = file_docs("typing", b"");
        // An empty file takes the platform's line ending (CRLF on Windows), by design.
        let eol = d.tabs[i].ready().unwrap().info.eol.dominant();
        let type_ = |d: &mut Docs, s: &str| {
            for c in s.chars() {
                d.edit(EditOp::Insert(&c.to_string()), None);
            }
        };
        // "(" pairs; "a" and "b" go inside; the whole run is one Undo.
        type_(&mut d, "(ab");
        assert_eq!(text_of(&d, i), "(ab)");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "");
        // Typing the closer steps over it; Backspace between an empty pair takes both.
        type_(&mut d, "(a)");
        assert_eq!(text_of(&d, i), "(a)");
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.caret, 3);
        d.edit(EditOp::Undo, None);
        d.edit(EditOp::Undo, None);
        type_(&mut d, "[");
        assert_eq!(text_of(&d, i), "[]");
        assert!(d.edit(EditOp::Backspace, None));
        assert_eq!(text_of(&d, i), "");
        // Enter between braces opens a block: the caret on the middle line, the closer below.
        type_(&mut d, "{");
        assert!(d.edit(EditOp::Newline, None));
        assert_eq!(text_of(&d, i), format!("{{{eol}\t{eol}}}"));
        d.edit(EditOp::Undo, None);
        d.edit(EditOp::Undo, None);
        // Two carets: each gets its pair, in one step.
        d.edit(EditOp::Insert(&format!("a{eol}b")), None);
        {
            let r = d.tabs[i].ready_mut().unwrap();
            r.view.sel = Selection::at(1);
            r.view.extra = vec![Selection::at(1 + eol.len() + 1)];
        }
        d.edit(EditOp::Insert("("), None);
        assert_eq!(text_of(&d, i), format!("a(){eol}b()"));
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), format!("a{eol}b"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn typing_help_off_leaves_the_plain_edits() {
        let (mut d, i, _path, dir) = file_docs("typingoff", b"");
        for doc in &mut d.tabs {
            if let Some(r) = doc.ready_mut() {
                r.assist.auto_pair = false;
                r.assist.auto_indent = false;
            }
        }
        d.edit(EditOp::Insert("("), None);
        assert_eq!(text_of(&d, i), "(");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn indent_with_spaces_applies_to_a_block_and_outdent_takes_one_unit() {
        let (mut d, i, _path, dir) = file_docs("indentspaces", b"aa\nbb\n\ncc\n");
        d.tabs[i].ready_mut().unwrap().assist.indent = typing::Indent::Spaces(2);
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 8,
            goal_col: None,
        };
        // Several lines: spaces, not tabs, one undo step.
        assert!(d.edit(EditOp::Indent, None));
        assert_eq!(text_of(&d, i), "  aa\n  bb\n\n  cc\n");
        // One line: to the next multiple of the size.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(3);
        assert!(d.edit(EditOp::Indent, None));
        assert_eq!(text_of(&d, i), "  a a\n  bb\n\n  cc\n");
        // Shift+Tab: one unit (2 spaces) from every touched line, whatever the tab width is.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 12,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Outdent, None));
        assert_eq!(text_of(&d, i), "a a\nbb\n\n  cc\n");
        // With tabs as the unit, a block gets tabs again.
        d.tabs[i].ready_mut().unwrap().assist.indent = typing::Indent::Tab;
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 8,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Indent, None));
        assert_eq!(text_of(&d, i), "\ta a\n\tbb\n\n  cc\n");
        std::fs::remove_dir_all(dir).ok();
    }

    const FOUR: &[u8] = b"fn a() {\n    if x {\n        y();\n    }\n}\nfn b() {\n    z();\n}\n";
    const TABBED: &[u8] = b"fn a() {\n\tif x {\n\t\ty();\n\t}\n}\nfn b() {\n\tz();\n}\n";

    #[test]
    fn indentation_follows_the_file_and_the_setting_applies_without_a_style() {
        // A four-space file, the setting on its default (a tab): Enter after `{` gives eight
        // spaces, Tab on a block gives spaces.
        let (mut d, i, _path, dir) = file_docs("detect4", FOUR);
        assert_eq!(
            d.tabs[i].ready().unwrap().detected,
            Some(typing::Indent::Spaces(4))
        );
        let end_of_if = FOUR.iter().position(|&b| b == b'{').unwrap();
        let at = FOUR[end_of_if + 1..]
            .iter()
            .position(|&b| b == b'{')
            .unwrap()
            + end_of_if
            + 1;
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(at + 1);
        assert!(d.edit(EditOp::Newline, None));
        assert!(text_of(&d, i).contains("    if x {\n        \n        y();"));
        assert!(d.edit(EditOp::Undo, None));
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 10,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("    fn a() {\n        if x {"));
        // Detection off: the setting (a tab) again.
        assert!(d.edit(EditOp::Undo, None));
        let mut p = d.prefs.clone();
        p.detect_indent = false;
        d.set_prefs(p.clone());
        assert_eq!(
            d.tabs[i].ready().unwrap().assist.indent,
            typing::Indent::Tab
        );
        // (On the line that has no indent yet: where the line has one, it is continued.)
        let b = text_of(&d, i).find("fn b() {").unwrap() + "fn b() {".len();
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(b);
        assert!(d.edit(EditOp::Newline, None));
        assert!(text_of(&d, i).contains("fn b() {\n\t\n    z();"));
        assert!(d.edit(EditOp::Undo, None));
        // On again: back to the file's, at once.
        p.detect_indent = true;
        d.set_prefs(p);
        assert_eq!(
            d.tabs[i].ready().unwrap().assist.indent,
            typing::Indent::Spaces(4)
        );
        std::fs::remove_dir_all(dir).ok();

        // A tab file, the setting on spaces: Tab on a block gives tabs.
        let (mut d, i, _path, dir) = file_docs("detecttab", TABBED);
        let mut p = d.prefs.clone();
        p.indent_with_spaces = true;
        d.set_prefs(p);
        assert_eq!(
            d.tabs[i].ready().unwrap().assist.indent,
            typing::Indent::Tab
        );
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 10,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("\tfn a() {\n\t\tif x {"));
        std::fs::remove_dir_all(dir).ok();

        // A file with no style: the setting applies.
        let (d, i, _path, dir) = file_docs("detectnone", b"a\n  b\nc\n");
        assert_eq!(d.tabs[i].ready().unwrap().detected, None);
        assert_eq!(
            d.tabs[i].ready().unwrap().assist.indent,
            typing::Indent::Tab
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_document_made_after_the_settings_follows_them_and_restored_text_is_detected() {
        let mut d = docs();
        let mut p = d.prefs.clone();
        p.indent_with_spaces = true;
        p.indent_size = 3;
        d.set_prefs(p);
        let n = d.new_untitled();
        assert_eq!(
            d.tabs[n].ready().unwrap().assist.indent,
            typing::Indent::Spaces(3)
        );
        let m = d.restore_untitled(0, "a {\n\tb;\n\tc;\n\td;\n}\n");
        assert_eq!(
            d.tabs[m].ready().unwrap().assist.indent,
            typing::Indent::Tab
        );
    }

    #[test]
    fn a_markdown_list_item_in_a_tab_file_keeps_its_kind_when_indented() {
        let (mut d, i, _path, dir) = file_docs("mdkind", b"- a\n    - b\n    - c\n    - d\n- e\n");
        {
            let r = d.tabs[i].ready_mut().unwrap();
            r.assist = Prefs::default().assist("Markdown");
            assert_eq!(r.assist.indent, typing::Indent::Tab);
            // The line has spaces, the unit is a tab: the item goes in by spaces.
            r.view.sel = Selection::at(5);
        }
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("- a\n        - b\n"));
        std::fs::remove_dir_all(dir).ok();
    }

    fn r_sel_to_start(d: &mut Docs, i: usize) {
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(0);
    }

    #[test]
    fn markdown_commands_wrap_heading_link_and_table_only_for_markdown() {
        let (mut d, i, _path, dir) = file_docs("mdcmds", b"hello\n");
        // Not a Markdown document: refused with a toast, text untouched.
        assert!(!d.edit(EditOp::MdWrap("**"), None));
        assert_eq!(d.toast.as_ref().unwrap().0, strings::NOT_MARKDOWN);
        d.tabs[i].ready_mut().unwrap().assist = Prefs::default().assist("Markdown");
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 5,
            goal_col: None,
        };
        assert!(d.edit(EditOp::MdWrap("**"), None));
        assert_eq!(text_of(&d, i), "**hello**\n");
        // The same command takes it off again; each is one Undo.
        assert!(d.edit(EditOp::MdWrap("**"), None));
        assert_eq!(text_of(&d, i), "hello\n");
        assert!(d.edit(EditOp::MdHeading, None));
        assert_eq!(text_of(&d, i), "# hello\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "hello\n");
        // A table is lined up; Enter on a list item continues it, Tab indents it.
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(0);
        d.edit(EditOp::Insert("- a"), None);
        assert!(d.edit(EditOp::Newline, None));
        assert_eq!(text_of(&d, i), "- a\n- hello\n");
        // Tab on the new item moves it in one level; Shift+Tab brings it back.
        assert!(d.edit(EditOp::Indent, None));
        assert_eq!(text_of(&d, i), "- a\n\t- hello\n");
        assert!(d.edit(EditOp::Outdent, None));
        assert_eq!(text_of(&d, i), "- a\n- hello\n");
        // A pipe table lines up.
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(0);
        d.edit(EditOp::Insert("| a | bb |\n|-|-|\n| ccc | d |\n\n"), None);
        r_sel_to_start(&mut d, i);
        assert!(d.edit(EditOp::MdTable, None));
        assert!(text_of(&d, i).starts_with("| a   | bb  |\n| --- | --- |\n| ccc | d   |\n"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn tab_enter_and_the_table_commands_work_in_a_markdown_table_only() {
        let (mut d, i, _path, dir) =
            file_docs("mdtable", b"| a | bb |\n|-|-|\n| 1 | 2 |\n\ntext\n");
        // Not Markdown: Tab is the plain indent, the commands are refused.
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("\t| a | bb |"));
        assert!(d.edit(EditOp::Undo, None));
        assert!(!d.edit(EditOp::MdTableOp(table::TableOp::RowBelow), None));
        assert_eq!(d.toast.as_ref().unwrap().0, strings::NOT_MARKDOWN);
        d.tabs[i].ready_mut().unwrap().assist = Prefs::default().assist("Markdown");
        let at =
            |d: &mut Docs, p: usize| d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(p);
        // Tab lines the table up and moves to the next cell; it is one undo step.
        at(&mut d, 2);
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("| a   | bb  |\n| --- | --- |\n| 1   | 2   |\n"));
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.caret, 8);
        assert!(d.edit(EditOp::Undo, None));
        assert!(text_of(&d, i).starts_with("| a | bb |\n|-|-|"));
        // Outside the table, and with a selection across lines, Tab indents as before.
        let end = text_of(&d, i).len() - 2;
        at(&mut d, end);
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).ends_with("tex\tt\n"));
        assert!(d.edit(EditOp::Undo, None));
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 2,
            caret: 14,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Indent, None));
        assert!(text_of(&d, i).starts_with("\t| a | bb |\n\t|-|-|"));
        assert!(d.edit(EditOp::Undo, None));
        // Enter at the end of the last row adds a row.
        let row_end = text_of(&d, i).find("| 2 |").unwrap() + 5;
        at(&mut d, row_end);
        assert!(d.edit(EditOp::Newline, None));
        assert!(text_of(&d, i).contains("| 1   | 2   |\n|     |     |\n\ntext"));
        assert!(d.edit(EditOp::Undo, None));
        // A command: delete the row, then a column moves.
        at(&mut d, row_end - 2);
        assert!(d.edit(EditOp::MdTableOp(table::TableOp::MoveColumnLeft), None));
        assert!(text_of(&d, i).starts_with("| bb  | a   |"));
        // Outside a table: refused with a toast.
        let end = text_of(&d, i).len() - 2;
        at(&mut d, end);
        assert!(!d.edit(EditOp::MdTableOp(table::TableOp::DeleteRow), None));
        assert_eq!(d.toast.as_ref().unwrap().0, strings::NOT_IN_TABLE);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_table_in_a_list_item_and_the_row_commands_work_through_the_editor() {
        let src = "- | n | s |\n  |-|-|\n  | 10 | b |\n  | 9 | a |\n\ntext\n";
        let (mut d, i, _path, dir) = file_docs("mdlisttable", src.as_bytes());
        d.tabs[i].ready_mut().unwrap().assist = Prefs::default().assist("Markdown");
        let at =
            |d: &mut Docs, p: usize| d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(p);
        // Align table keeps the marker and the indentation.
        at(&mut d, 4);
        assert!(d.edit(EditOp::MdTable, None));
        assert_eq!(
            text_of(&d, i),
            "- | n   | s   |\n  | --- | --- |\n  | 10  | b   |\n  | 9   | a   |\n\ntext\n"
        );
        assert!(d.edit(EditOp::Undo, None));
        // Tab goes to the next cell.
        at(&mut d, 4);
        assert!(d.edit(EditOp::Indent, None));
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.caret, 10);
        assert!(d.edit(EditOp::Undo, None));
        // Sort by the first column: numbers, ascending; again, descending. One step each.
        at(&mut d, 4);
        assert!(d.edit(EditOp::MdTableOp(table::TableOp::SortColumn), None));
        assert!(text_of(&d, i).contains("  | 9   | a   |\n  | 10  | b   |\n"));
        assert!(d.edit(EditOp::MdTableOp(table::TableOp::SortColumn), None));
        assert!(text_of(&d, i).contains("  | 10  | b   |\n  | 9   | a   |\n"));
        assert!(d.edit(EditOp::Undo, None));
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), src);
        // Move a row down from the first body row.
        let row = text_of(&d, i).find("| 10").unwrap();
        at(&mut d, row + 3);
        assert!(d.edit(EditOp::MdTableOp(table::TableOp::MoveRowDown), None));
        assert!(text_of(&d, i).contains("  | 9   | a   |\n  | 10  | b   |\n"));
        assert!(!d.edit(EditOp::MdTableOp(table::TableOp::MoveRowDown), None));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_save_options_are_one_undo_step_and_do_nothing_when_nothing_differs() {
        let (mut d, i, _path, dir) = file_docs("saveopts", b"a  \nb\t\nc");
        // Off by default: nothing changes.
        d.apply_save_options(i, None);
        assert_eq!(text_of(&d, i), "a  \nb\t\nc");
        d.prefs.trim_on_save = true;
        d.prefs.final_newline_on_save = true;
        d.apply_save_options(i, None);
        assert_eq!(text_of(&d, i), "a\nb\nc\n");
        // A second save has nothing to do and adds no history entry; one Undo undoes the first.
        d.apply_save_options(i, None);
        assert!(d.edit_in(i, EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "a  \nb\t\nc");
        assert!(!d.edit_in(i, EditOp::Undo, None));
        // A document whose encoding cannot hold its text is left as the user wrote it.
        let legacy = d.legacy();
        d.tabs[i].ready_mut().unwrap().info.encoding = legacy;
        d.edit_in(i, EditOp::Insert("\u{6f22}"), None);
        let before = text_of(&d, i);
        d.apply_save_options(i, None);
        assert_eq!(text_of(&d, i), before);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn replace_in_the_selection_stays_inside_it_and_follows_edits() {
        let (mut d, i, _path, dir) = file_docs("scope", b"a\na\na\na\n");
        // Lines 2 and 3 selected: the range is kept when the strip opens, with its toggle on.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 2,
            caret: 6,
            goal_col: None,
        };
        d.capture_replace_scope(false);
        let r = d.tabs[i].ready().unwrap();
        assert_eq!(
            (r.view.replace_scope.clone(), r.view.scope_on),
            (Some(2..6), true)
        );
        d.find_set("a", FindOptions::default());
        assert!(d.edit(EditOp::ReplaceAll("bb"), None));
        assert_eq!(text_of(&d, i), "a\nbb\nbb\na\n");
        assert_eq!(d.toast.as_ref().unwrap().0, "Replaced 2 matches.");
        // The range grew with the replacement; one undo puts it all back.
        assert_eq!(d.tabs[i].ready().unwrap().view.replace_scope, Some(2..8));
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "a\na\na\na\n");
        // Toggled off, every match goes.
        d.tabs[i].ready_mut().unwrap().view.scope_on = false;
        assert!(d.edit(EditOp::ReplaceAll("c"), None));
        assert_eq!(text_of(&d, i), "c\nc\nc\nc\n");
        // A selection within one line keeps no range; closing the strip drops it.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 1,
            goal_col: None,
        };
        d.capture_replace_scope(false);
        assert_eq!(d.tabs[i].ready().unwrap().view.replace_scope, None);
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 0,
            caret: 4,
            goal_col: None,
        };
        d.capture_replace_scope(false);
        d.clear_replace_scope();
        assert_eq!(d.tabs[i].ready().unwrap().view.replace_scope, None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn in_selection_governs_the_counter_the_current_match_and_the_marks() {
        let (mut d, i, _path, dir) = file_docs("scopecount", b"a\na\na\na\na\n");
        d.find_set("a", FindOptions::default());
        // Lines 2 and 3 selected (bytes 2..6) as the strip opens.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 2,
            caret: 6,
            goal_col: None,
        };
        d.capture_replace_scope(false);
        let r = d.tabs[i].ready().unwrap();
        assert_eq!(r.find.matches.len(), 5);
        assert_eq!(r.match_window(), 1..3);
        // The counter counts only those inside, and the current one is among them.
        assert_eq!(r.find_label(), "1 of 2");
        // Next and Previous wrap inside the range: from past its end, back to its first.
        d.find_step_scoped(true);
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.range(), 2..3);
        d.find_step_scoped(true);
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.range(), 4..5);
        assert_eq!(d.tabs[i].ready().unwrap().find_label(), "2 of 2");
        d.find_step_scoped(true);
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.range(), 2..3);
        d.find_step_scoped(false);
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.range(), 4..5);
        // A query with no match inside says so; the toggle off is the whole file again.
        d.find_set("zz", FindOptions::default());
        assert_eq!(
            d.tabs[i].ready().unwrap().find_label(),
            "No matches in selection"
        );
        d.find_set("a", FindOptions::default());
        {
            let r = d.tabs[i].ready_mut().unwrap();
            r.view.replace_scope = Some(0..1);
            r.find.matches = std::iter::once(2..3).collect();
            r.view.find_current = Some(0);
            assert_eq!(r.find_label(), "No matches in selection");
            r.view.scope_on = false;
            r.fit_current_to_scope();
            assert_eq!(r.find_label(), "1 of 1");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_range_is_mapped_through_an_edit_before_inside_and_after_it() {
        let change = |at, removed, inserted| Change {
            at,
            removed,
            inserted,
            first_line: 0,
            ..Change::default()
        };
        // Before the range: it moves. After it: it stays. Over its start: it starts at the edit.
        assert_eq!(map_scope(10..20, &change(0, 0, 3)), 13..23);
        assert_eq!(map_scope(10..20, &change(25, 2, 9)), 10..20);
        assert_eq!(map_scope(10..20, &change(8, 5, 1)), 8..16);
        // Inside: the end follows.
        assert_eq!(map_scope(10..20, &change(12, 2, 6)), 10..24);
    }

    #[test]
    fn replace_goes_through_the_document() {
        let (mut d, i, _path, dir) = file_docs("replace", b"cat Cat concat\r\ncat\r\n");
        let word = FindOptions {
            whole_word: true,
            ..FindOptions::default()
        };
        // The query selected the first match: Replace changes it, and the caret is after it.
        d.find_set("cat", word);
        assert_eq!(d.tabs[i].ready().unwrap().find.matches.len(), 3);
        assert!(d.edit(EditOp::ReplaceOne("dog"), None));
        assert_eq!(text_of(&d, i), "dog Cat concat\r\ncat\r\n");
        // The marks moved with the edit, so the next step selects the next match.
        d.find_step(true);
        assert_eq!(d.tabs[i].ready().unwrap().view.sel.range(), 4..7);
        // A selection that is not a match is left alone.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection {
            anchor: 8,
            caret: 11,
            goal_col: None,
        };
        assert!(!d.edit(EditOp::ReplaceOne("dog"), None));
        // Replace all is one undo step and says how many.
        assert!(d.edit(EditOp::ReplaceAll("bird\n"), None));
        assert_eq!(text_of(&d, i), "dog bird\r\n concat\r\nbird\r\n\r\n");
        assert_eq!(d.toast.as_ref().unwrap().0, "Replaced 2 matches.");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "dog Cat concat\r\ncat\r\n");
        // A regular expression with groups; one that does not compile changes nothing.
        let regex = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        d.find_set(r"(\w+) (\w+)", regex);
        assert!(d.edit(EditOp::ReplaceAll("$2 $1"), None));
        assert_eq!(text_of(&d, i), "Cat dog concat\r\ncat\r\n");
        d.find_set("(", regex);
        let r = d.tabs[i].ready().unwrap();
        assert!(r.find.error.is_some() && r.find.matches.is_empty());
        assert_eq!(r.find.label(None), strings::BAD_PATTERN);
        assert!(!d.edit(EditOp::ReplaceAll("x"), None));
        // No match: nothing changes and a toast says so.
        d.find_set("zebra", FindOptions::default());
        assert!(!d.edit(EditOp::ReplaceAll("x"), None));
        assert_eq!(d.toast.as_ref().unwrap().0, strings::NOTHING_TO_REPLACE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// As an exit does: the backups, then (the session written) the removal of the others.
    fn kept(d: &Docs, dir: &Path) -> Vec<Unsaved> {
        let list = d.write_backups(dir).unwrap();
        Docs::drop_stale_backups(dir, &list);
        list
    }

    #[test]
    fn unsaved_text_survives_a_restart() {
        let (mut d, i, path, dir) = file_docs("unsaved", b"one\r\ntwo\r\n");
        let backup = dir.join("backup");
        // Nothing unsaved: no list, and stray files in the folder go.
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("9.txt"), "old").unwrap();
        assert!(kept(&d, &backup).is_empty());
        assert!(!backup.join("9.txt").exists());
        // An edited file and an edited new document are both kept.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(0);
        assert!(d.edit(EditOp::Insert("zero\n"), None));
        let n = d.new_untitled();
        d.new_untitled();
        d.activate(n);
        assert!(d.edit(EditOp::Insert("note"), None));
        let list = kept(&d, &backup);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].path.as_ref(), list[0].untitled), (Some(&path), 0));
        assert_eq!((list[1].path.as_ref(), list[1].untitled), (None, 1));
        assert_eq!(std::fs::read_dir(&backup).unwrap().count(), 2);

        // The next run: the file's tab waits for its text, the new document has it at once.
        let mut e = docs();
        let k = e.add_pending(&path);
        e.tabs[k].restore = Some(backup.join(&list[0].file));
        // As the start does: each tab takes the draft id its entry names.
        e.tabs[k].draft = list[0].draft.unwrap();
        assert!(e.tabs[k].modified());
        let text = std::fs::read_to_string(backup.join(&list[1].file)).unwrap();
        let u = e.restore_untitled(list[1].untitled, &text);
        e.tabs[u].draft = list[1].draft.unwrap();
        assert_eq!((text_of(&e, u).as_str(), e.tabs[u].untitled), ("note", 1));
        assert!(e.tabs[u].modified());
        // Closing again before the file's tab was read keeps its backup as it is.
        let again = kept(&e, &backup);
        assert_eq!(again.len(), 2);
        assert_eq!(again[0], list[0]);
        assert!(backup.join(&list[0].file).is_file());
        assert_ne!(again[1].file, list[0].file);
        // Read: the unsaved text is back, the tab is modified, and Undo gives the file's text.
        e.load_now(k, None, false);
        assert_eq!(text_of(&e, k), "zero\none\r\ntwo\r\n");
        assert!(e.tabs[k].modified() && e.tabs[k].restore.is_none());
        let eol = e.tabs[k].ready().unwrap().info.eol;
        assert_eq!((eol.crlf, eol.lf), (2, 1));
        e.activate(k);
        assert!(e.edit(EditOp::Undo, None));
        assert_eq!(text_of(&e, k), "one\r\ntwo\r\n");
        assert!(!e.tabs[k].modified());
        // Saved or undone, nothing is left to keep.
        e.close(u, None);
        assert!(kept(&e, &backup).is_empty());
        assert_eq!(std::fs::read_dir(&backup).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn brackets_and_twin_words_come_from_the_selection() {
        let (mut d, i, _path, dir) = file_docs("aids", b"foo(bar) foo_bar foo\n");
        let set = |d: &mut Docs, a: usize, c: usize| {
            d.tabs[i].ready_mut().unwrap().view.sel = Selection {
                anchor: a,
                caret: c,
                goal_col: None,
            };
        };
        let r = |d: &Docs| d.tabs[i].ready().unwrap().brackets();
        set(&mut d, 3, 3);
        assert_eq!(r(&d), Some((3, 7)));
        set(&mut d, 8, 8);
        assert_eq!(r(&d), Some((7, 3)));
        set(&mut d, 0, 0);
        assert_eq!(r(&d), None);
        // An edit moves the pair: the answer is found again.
        set(&mut d, 4, 4);
        assert!(d.edit(EditOp::Insert("("), None));
        assert_eq!(r(&d), Some((4, 8)));
        assert!(d.edit(EditOp::Undo, None));
        // A selection has no bracket pair, and marks its twins when it is a whole word.
        set(&mut d, 0, 3);
        assert_eq!(r(&d), None);
        let w = |d: &Docs| d.tabs[i].ready().unwrap().twin_word();
        assert_eq!(w(&d).as_deref(), Some("foo"));
        set(&mut d, 0, 2);
        assert_eq!(w(&d), None);
        set(&mut d, 9, 12);
        assert_eq!(w(&d), None);
        set(&mut d, 3, 8);
        assert_eq!(w(&d), None);
        set(&mut d, 17, 20);
        assert_eq!(w(&d).as_deref(), Some("foo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_endings_and_encodings_change_from_the_status_strip() {
        let (mut d, i, path, dir) = file_docs("status", "çay\r\nsu\n".as_bytes());
        // Every break becomes the chosen one, as one undo step.
        assert!(d.edit(EditOp::LineEndings("\n"), None));
        assert_eq!(text_of(&d, i), "çay\nsu\n");
        let eol = d.tabs[i].ready().unwrap().info.eol;
        assert_eq!((eol.crlf, eol.lf, eol.cr), (0, 2, 0));
        assert!(!d.edit(EditOp::LineEndings("\n"), None));
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "çay\r\nsu\n");
        assert!(!d.tabs[i].modified());
        // Saving in another encoding marks the tab and writes those bytes.
        assert!(!d.save_in(Encoding::Utf8));
        assert!(d.save_in(Encoding::Utf16Le));
        assert!(d.tabs[i].modified());
        d.save(i, false).unwrap();
        assert!(!d.tabs[i].modified());
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], [0xFF, 0xFE, 0xE7, 0x00]);
        // An encoding that cannot hold the text is refused with a toast.
        assert!(d.edit(EditOp::Insert("\u{4E2D}"), None));
        let latin = Encoding::Legacy(mdedit_core::encoding::legacy_for_code_page(1254));
        assert!(!d.save_in(latin));
        assert!(
            d.toast
                .as_ref()
                .unwrap()
                .0
                .contains("Windows-1254 cannot hold")
        );
        assert_eq!(d.tabs[i].ready().unwrap().info.encoding, Encoding::Utf16Le);
        assert!(d.edit(EditOp::Undo, None));
        // Reading the file again as another encoding: the bytes are the same, the text is not.
        d.tabs[i].forced = Some(latin);
        d.load_now(i, None, false);
        let r = d.tabs[i].ready().unwrap();
        assert_eq!(r.info.encoding, latin);
        assert!(text_of(&d, i).starts_with("\u{FF}\u{15F}\u{E7}\u{0}"));
        // The choice stays for the next load of this tab.
        d.load_now(i, None, false);
        assert_eq!(d.tabs[i].ready().unwrap().info.encoding, latin);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_split_comes_back_from_the_session_only_when_both_files_did() {
        let (mut d, i, path, dir) = file_docs("splitback", b"a\n");
        let other = dir.join("b.txt");
        std::fs::write(&other, b"b\n").unwrap();
        let j = d.add_pending(&other);
        d.activate(i);
        // The second file is open and not the active one: the split is back, at the left.
        assert!(d.restore_split(&other, true, 0.3));
        assert_eq!(d.other(), Some(j));
        assert!(d.other_left && (d.split_ratio - 0.3).abs() < 1e-6);
        // A hostile share is held inside the layout's range.
        assert!(d.restore_split(&other, false, f32::NAN));
        assert_eq!(d.split_ratio, 0.5);
        assert!(d.restore_split(&other, false, 77.0));
        assert_eq!(d.split_ratio, 0.9);
        // The active tab's own file is a split of one document in both panes; an unknown file
        // is no split.
        assert!(d.restore_split(&path, false, 0.5));
        assert!(d.same_file && d.other().is_none() && d.pane1() == Some(i));
        assert!(d.active_ready().unwrap().twin.is_some());
        // A split on another tab takes it back, and the second view goes.
        assert!(d.restore_split(&other, false, 0.5));
        assert!(!d.same_file && d.active_ready().unwrap().twin.is_none());
        assert!(!d.restore_split(&dir.join("gone.txt"), false, 0.5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A document in both panes: the focused view and the other, as (caret, caret).
    fn carets(d: &Docs) -> (usize, usize) {
        let r = d.active_ready().unwrap();
        (r.view.sel.caret, r.twin.as_ref().unwrap().sel.caret)
    }

    fn twinned(name: &str, text: &[u8]) -> (Docs, usize, PathBuf) {
        let (mut d, i, _path, dir) = file_docs(name, text);
        assert!(d.show_in_other_pane());
        (d, i, dir)
    }

    #[test]
    fn both_views_have_their_own_caret_and_follow_each_others_edits_through_undo_and_redo() {
        let (mut d, i, dir) = twinned("twin-map", b"line0\nline1\nline2\nline3\n");
        assert!(d.same_file && d.other().is_none() && d.pane1() == Some(i));
        // Focused view at line 3, the other at line 1 column 2.
        d.active_ready_mut().unwrap().view.sel = Selection::at(18);
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(8);
        assert_eq!(carets(&d), (18, 8));
        // The focused view types at the top: both move down by what was typed.
        d.active_ready_mut().unwrap().view.sel = Selection::at(0);
        assert!(d.edit(EditOp::Insert("ZZ\n"), None));
        assert_eq!(carets(&d), (3, 11));
        // The other view takes the keyboard (the views change places) and undoes it.
        assert!(d.focus_other());
        assert_eq!(carets(&d), (11, 3));
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "line0\nline1\nline2\nline3\n");
        // The one that undid has the caret the edit was made from; the other's moved back.
        assert_eq!(carets(&d), (0, 0));
        // Redo from the first view again.
        assert!(d.focus_other());
        assert!(d.edit(EditOp::Redo, None));
        assert_eq!(text_of(&d, i), "ZZ\nline0\nline1\nline2\nline3\n");
        // Redo puts the caret after the typing; the other view's, at the very place of it, stays.
        assert_eq!(carets(&d), (3, 0));
        // A caret inside what an edit removed goes to where it was cut.
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(6);
        d.active_ready_mut().unwrap().view.sel = Selection {
            anchor: 3,
            caret: 9,
            goal_col: None,
        };
        assert!(d.edit(EditOp::Insert("-"), None));
        assert_eq!(carets(&d).1, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_all_and_several_carets_in_one_view_move_the_other_views_carets() {
        let (mut d, i, dir) = twinned("twin-multi", b"ab ab\nab\ncd\n");
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(12);
        d.find_set("ab", FindOptions::default());
        assert!(d.edit(EditOp::ReplaceAll("xyz"), None));
        assert_eq!(text_of(&d, i), "xyz xyz\nxyz\ncd\n");
        // Three matches grew by one each; the other view's caret was after all of them.
        assert_eq!(
            d.active_ready().unwrap().twin.as_ref().unwrap().sel.caret,
            15
        );
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(
            d.active_ready().unwrap().twin.as_ref().unwrap().sel.caret,
            12
        );
        // Several carets in the other view are all kept in step.
        {
            let r = d.active_ready_mut().unwrap();
            let t = r.twin.as_mut().unwrap();
            t.sel = Selection::at(3);
            t.extra = vec![Selection::at(6), Selection::at(9)];
            r.view.sel = Selection::at(0);
        }
        assert!(d.edit(EditOp::Insert("++"), None));
        let t = d.active_ready().unwrap().twin.as_ref().unwrap();
        assert_eq!(
            (
                t.sel.caret,
                t.extra.iter().map(|e| e.caret).collect::<Vec<_>>()
            ),
            (5, vec![8, 11])
        );
        // Several carets in the focused view type once each, and the other view follows all.
        {
            let r = d.active_ready_mut().unwrap();
            r.view.sel = Selection::at(2);
            r.add_caret(8);
        }
        assert!(d.edit(EditOp::Insert("#"), None));
        assert_eq!(text_of(&d, i), "++#ab ab\n#ab\ncd\n");
        let t = d.active_ready().unwrap().twin.as_ref().unwrap();
        // Carets at 5, 8, 11 before; the typing at 2 and 8 moved them by 1, 1 and 2.
        assert_eq!(
            (
                t.sel.caret,
                t.extra.iter().map(|e| e.caret).collect::<Vec<_>>()
            ),
            (6, vec![9, 13])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folds_belong_to_a_view_and_follow_edits_made_in_the_other() {
        let (mut d, i, dir) = twinned("twin-fold", b"top\na {\n  b\n  c\n}\ne\n");
        {
            let r = d.active_ready_mut().unwrap();
            assert!(r.toggle_fold_at(1));
            assert_eq!(r.view.folds.ranges(), [(1, 3)]);
            // The other view has no fold.
            assert!(r.twin.as_ref().unwrap().folds.is_empty());
            r.view.sel = Selection::at(r.buffer.len_bytes());
        }
        // The other view takes the keyboard and adds a line at the top.
        assert!(d.focus_other());
        assert!(d.active_ready().unwrap().view.folds.is_empty());
        d.active_ready_mut().unwrap().view.sel = Selection::at(0);
        assert!(d.edit(EditOp::Insert("new\n"), None));
        assert_eq!(text_of(&d, i), "new\ntop\na {\n  b\n  c\n}\ne\n");
        // The fold in the other view moved down with its text, and the first still has none.
        let r = d.active_ready().unwrap();
        assert!(r.view.folds.is_empty());
        assert_eq!(r.twin.as_ref().unwrap().folds.ranges(), [(2, 4)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_view_steps_through_the_finds_matches_from_its_own_place() {
        let (mut d, i, dir) = twinned("twin-find", b"x\nfoo\nx\nfoo\nx\nfoo\n");
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(8);
        d.active_ready_mut().unwrap().view.sel = Selection::at(0);
        d.find_set("foo", FindOptions::default());
        let current = |d: &Docs| {
            let r = d.active_ready().unwrap();
            (r.view.find_current, r.twin.as_ref().unwrap().find_current)
        };
        assert_eq!(d.active_ready().unwrap().find.matches.len(), 3);
        assert_eq!(current(&d), (Some(0), Some(1)));
        // Next in the focused view leaves the other where it was.
        d.find_step(true);
        assert_eq!(current(&d), (Some(1), Some(1)));
        d.find_step(true);
        assert_eq!(current(&d), (Some(2), Some(1)));
        // The other view takes the keyboard and steps from its own match.
        assert!(d.focus_other());
        assert_eq!(current(&d), (Some(1), Some(2)));
        d.find_step(true);
        assert_eq!(current(&d), (Some(2), Some(2)));
        d.find_step(false);
        d.find_step(false);
        assert_eq!(current(&d), (Some(0), Some(2)));
        assert!(d.active_ready().unwrap().view.sel.range() == (2..5));
        // An edit that moves the matches moves each view's mark with them.
        d.active_ready_mut().unwrap().view.sel = Selection::at(0);
        assert!(d.edit(EditOp::Insert("yy"), None));
        assert_eq!(text_of(&d, i), "yyx\nfoo\nx\nfoo\nx\nfoo\n");
        assert_eq!(current(&d), (Some(0), Some(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_tab_closes_both_views_and_unsplitting_keeps_the_view_with_the_keyboard() {
        let (mut d, i, dir) = twinned("twin-close", b"one\ntwo\nthree\n");
        d.active_ready_mut().unwrap().view.sel = Selection::at(2);
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(9);
        // Unsplit with the first view focused: its caret stays.
        assert!(d.toggle_split());
        assert!(!d.same_file && d.other.is_none() && d.pane1().is_none());
        let r = d.active_ready().unwrap();
        assert!(r.twin.is_none() && r.view.sel.caret == 2);
        // Again, but with the keyboard in the other view: that view stays.
        assert!(d.show_in_other_pane());
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(9);
        assert!(d.focus_other());
        assert!(d.toggle_split());
        let r = d.active_ready().unwrap();
        assert!(r.twin.is_none() && r.view.sel.caret == 9);
        // Showing it twice is idempotent, and closing the tab takes both views.
        assert!(d.show_in_other_pane() && d.show_in_other_pane());
        d.close(i, None);
        assert!(d.tabs.is_empty() && !d.same_file && d.other.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_tab_for_the_keyboard_leaves_the_document_in_the_other_pane_with_its_view() {
        let (mut d, i, _path, dir) = file_docs("twin-other", b"one\ntwo\n");
        let other = dir.join("b.txt");
        std::fs::write(&other, b"b\n").unwrap();
        let j = d.open(&other);
        d.load_now(j, None, false);
        d.activate(i);
        assert!(d.show_in_other_pane());
        d.active_ready_mut().unwrap().twin.as_mut().unwrap().sel = Selection::at(5);
        d.activate(j);
        // The document of the second pane is now an ordinary split with the view it showed.
        assert!(!d.same_file);
        assert_eq!(d.other(), Some(i));
        let r = d.tabs[i].ready().unwrap();
        assert!(r.twin.is_none() && r.view.sel.caret == 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_on_a_chevron_folds_the_block_that_line_heads_and_opens_it_again() {
        let text = b"a {\n  b\n  c {\n    d\n  }\n}\ne\n";
        let (mut d, i, _path, dir) = file_docs("foldclick", text);
        let r = d.tabs[i].ready_mut().unwrap();
        // A line that heads no block does nothing, even inside one (unlike F9).
        assert!(!r.toggle_fold_at(1) && !r.toggle_fold_at(6) && !r.toggle_fold_at(99));
        assert!(r.view.folds.is_empty());
        // The inner block first, then the outer one takes it in.
        assert!(r.toggle_fold_at(2));
        assert_eq!(r.view.folds.ranges(), [(2, 3)]);
        r.view.sel = Selection::at(r.buffer.line_start(1));
        assert!(r.toggle_fold_at(0));
        assert_eq!(r.view.folds.ranges(), [(0, 4)]);
        // The caret was inside: it is at the end of the header, in view.
        assert_eq!(r.view.sel, Selection::at(3));
        // The same click opens it; the inner fold went with the outer one.
        assert!(r.toggle_fold_at(0));
        assert!(r.view.folds.is_empty());
        // The cheap test the gutter uses agrees with what a click would do.
        for line in 0..r.buffer.len_lines() {
            assert_eq!(
                fold::heads_block(&r.buffer, line, crate::live::tab_width()),
                fold::block_end(&r.buffer, line, crate::live::tab_width()).is_some()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folds_hide_lines_from_the_view_and_open_for_the_caret() {
        use crate::view::wrap::{self, Pos};
        let text = b"a {\n  b\n  c {\n    d\n  }\n}\ne\nf\ng\nh\n";
        let (mut d, i, _path, dir) = file_docs("fold", text);
        let r = d.tabs[i].ready_mut().unwrap();
        (
            r.view.advance,
            r.view.wide_advance,
            r.view.view_w,
            r.view.view_lines,
        ) = (10.0, 20.0, 400.0, 3.0);
        // On a line in no block nothing folds.
        r.view.sel = Selection::at(r.buffer.line_start(6));
        assert!(!r.toggle_fold());
        // Inside the outer block, on a line that heads none: the block around it folds and
        // the caret goes to the end of its first line.
        r.view.sel = Selection::at(r.buffer.line_start(1));
        assert!(r.toggle_fold());
        assert_eq!(r.view.folds.ranges(), [(0, 4)]);
        assert_eq!(r.view.sel, Selection::at(3));
        // Six rows are left: lines 0, 5, 6, 7, 8, 9 (the last is empty).
        assert_eq!(crate::view::shown_lines(r), 0..8);
        crate::view::scroll_rows(r, 2.0);
        assert_eq!(r.view.top, 6.0);
        crate::view::scroll_rows(r, -1.5);
        assert_eq!(r.view.top, 0.5);
        r.view.top = 0.0;
        crate::view::reveal(r, r.buffer.line_start(8), false);
        // Line 8 is row 4: with a row of margin, row 3 (line 7) is at the top.
        assert_eq!(r.view.top, 7.0);
        // With word wrap the rows of hidden lines are not walked.
        r.wrap = true;
        let at = |line, row| Pos { line, row };
        assert_eq!(wrap::step(r, at(0, 0), 2), at(6, 0));
        assert_eq!(wrap::step(r, at(6, 0), -1), at(5, 0));
        assert_eq!(wrap::step(r, at(5, 0), -9), at(0, 0));
        assert_eq!(wrap::rows_between(r, at(0, 0), at(7, 0), 10), Some(3));
        assert_eq!(wrap::vertical(r, 1, None, 1).0, r.buffer.line_start(5) + 1);
        r.wrap = false;
        // The fold's own line opens it again; a fold inside is taken in by one around it.
        assert!(r.toggle_fold());
        assert!(r.view.folds.is_empty());
        r.view.sel = Selection::at(r.buffer.line_start(2));
        assert!(r.toggle_fold());
        assert_eq!(r.view.folds.ranges(), [(2, 3)]);
        assert_eq!(r.fold_all(), (1, false));
        assert_eq!(r.view.folds.ranges(), [(0, 4)]);
        assert_eq!(r.view.sel, Selection::at(3));
        // Bringing a hidden place into view opens its fold, and so does a caret put there.
        crate::view::reveal(r, r.buffer.line_start(3), false);
        assert!(r.view.folds.is_empty());
        r.fold_all();
        r.view.sel = Selection::at(r.buffer.line_start(4));
        r.unfold_carets();
        assert!(r.view.folds.is_empty());
        // A line typed below leaves the fold; a line break in its first line opens it.
        r.view.sel = Selection::at(r.buffer.line_start(6));
        r.fold_all();
        d.edit(
            EditOp::Insert(
                "x
",
            ),
            None,
        );
        let r = d.tabs[i].ready_mut().unwrap();
        assert_eq!(r.view.folds.ranges(), [(0, 4)]);
        r.view.sel = Selection::at(0);
        d.edit(
            EditOp::Insert(
                "x
",
            ),
            None,
        );
        let r = d.tabs[i].ready_mut().unwrap();
        assert!(r.view.folds.is_empty());
        // A fold below an edit moves with its lines.
        r.view.sel = Selection::at(r.buffer.line_start(7));
        assert_eq!(r.fold_all(), (1, false));
        assert_eq!(r.view.folds.ranges(), [(1, 5)]);
        r.view.sel = Selection::at(0);
        d.edit(
            EditOp::Insert(
                "y
",
            ),
            None,
        );
        let r = d.tabs[i].ready_mut().unwrap();
        assert_eq!(r.view.folds.ranges(), [(2, 6)]);
        r.unfold_all();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn wrapped_rows_are_walked_from_where_the_view_is() {
        use crate::view::wrap::{self, Pos};
        let text = b"aaaa bbbb cccc dddd\nx\n0123456789abcdefghij\n";
        let (mut d, i, _path, dir) = file_docs("wrap", text);
        let r = d.tabs[i].ready_mut().unwrap();
        // Ten columns of 10 px fit beside the pad; four rows show.
        r.wrap = true;
        (
            r.view.advance,
            r.view.wide_advance,
            r.view.view_w,
            r.view.view_lines,
        ) = (10.0, 20.0, 116.0, 4.0);
        assert!(r.wrapped());
        let at = |line, row| Pos { line, row };
        let starts = |r: &mut Ready, line| -> Vec<usize> {
            wrap::rows(r, line).iter().map(|s| s.offset).collect()
        };
        assert_eq!(starts(r, 0), [0, 10]);
        assert_eq!(starts(r, 1), [20]);
        assert_eq!(starts(r, 2), [22, 32]);
        assert_eq!(starts(r, 3), [43]);
        assert_eq!(wrap::pos_of(r, 9), at(0, 0));
        assert_eq!(wrap::pos_of(r, 10), at(0, 1));
        assert_eq!(wrap::pos_of(r, 42), at(2, 1));
        assert_eq!(wrap::row(r, at(0, 1)).1, 19);
        assert_eq!(wrap::step(r, at(0, 0), 3), at(2, 0));
        assert_eq!(wrap::step(r, at(2, 1), -4), at(0, 0));
        assert_eq!(wrap::step(r, at(0, 0), 99), at(3, 0));
        assert_eq!(wrap::step(r, at(3, 0), -99), at(0, 0));
        assert_eq!(wrap::rows_between(r, at(0, 1), at(2, 1), 10), Some(3));
        assert_eq!(wrap::rows_between(r, at(0, 1), at(2, 1), 2), None);
        assert_eq!(wrap::rows_between(r, at(2, 1), at(0, 1), 10), None);
        // Down and up keep the column in the row.
        let mut caret = (3, None);
        let mut seen = Vec::new();
        for _ in 0..6 {
            let (o, goal) = wrap::vertical(r, caret.0, caret.1, 1);
            caret = (o, Some(goal));
            seen.push(o);
        }
        assert_eq!(seen, [13, 21, 25, 35, 43, 43]);
        assert_eq!(caret.1, Some(3));
        assert_eq!(wrap::vertical(r, 25, None, -1), (21, 3));
        assert_eq!(wrap::vertical(r, 3, None, -1), (0, 3));
        // The end of a row that goes on shows on the next row: the caret stays before it.
        assert_eq!(wrap::vertical(r, 42, None, -1), (31, 10));
        // Keeping an offset in view scrolls by rows, with a row of margin in a view of four.
        crate::view::reveal(r, 43, false);
        assert_eq!((r.view.top, r.view.top_row), (2.0, 0));
        crate::view::reveal(r, 12, false);
        assert_eq!((r.view.top, r.view.top_row), (0.0, 0));
        crate::view::reveal(r, 35, false);
        assert_eq!((r.view.top, r.view.top_row), (1.0, 0));
        // Parts of a row add up.
        wrap::set_top(r, at(0, 0));
        crate::view::scroll_rows(r, 0.5);
        assert_eq!((r.view.top, r.view.top_row), (0.0, 0));
        crate::view::scroll_rows(r, 0.5);
        assert_eq!((r.view.top, r.view.top_row), (0.0, 1));
        crate::view::scroll_rows(r, -5.0);
        assert_eq!((r.view.top, r.view.top_row), (0.0, 0));
        // An edit makes the rows anew.
        assert!(d.edit(EditOp::Insert("zz "), None));
        let r = d.tabs[i].ready_mut().unwrap();
        assert_eq!(starts(r, 0), [0, 8, 18]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_carets_type_remove_and_paste_together() {
        let (mut d, i, _path, dir) = file_docs("multi", b"one\ntwo\nthree\n");
        let r = d.tabs[i].ready_mut().unwrap();
        // A caret at the start of each of the three lines; the last added is the primary.
        r.view.sel = Selection::at(0);
        r.add_caret(4);
        r.add_caret(8);
        assert_eq!((r.view.sel.caret, r.view.extra.len()), (8, 2));
        assert_eq!(r.all_sels().1, 2);
        assert!(d.edit(EditOp::Insert("- "), None));
        assert_eq!(text_of(&d, i), "- one\n- two\n- three\n");
        let r = d.tabs[i].ready().unwrap();
        assert_eq!((r.view.sel.caret, r.view.extra.len()), (14, 2));
        assert!(d.edit(EditOp::Backspace, None));
        assert_eq!(text_of(&d, i), "-one\n-two\n-three\n");
        // As many pasted lines as carets: one each. Otherwise the whole text at each.
        assert!(d.edit(EditOp::Paste("1\r\n2\r\n3"), None));
        assert_eq!(text_of(&d, i), "-1one\n-2two\n-3three\n");
        assert!(d.edit(EditOp::Paste("ab"), None));
        assert_eq!(text_of(&d, i), "-1abone\n-2abtwo\n-3abthree\n");
        // One undo step each, and Undo leaves one caret.
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "-1one\n-2two\n-3three\n");
        assert!(d.tabs[i].ready().unwrap().view.extra.is_empty());
        // A column selection by keys: two lines down, three columns right, then typed over.
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(1);
        r.extend_column(2, 0);
        r.extend_column(0, 1);
        let (list, primary) = r.all_sels();
        let ranges: Vec<_> = list.iter().map(|s| s.range()).collect();
        assert_eq!(ranges, [1..2, 7..8, 13..14]);
        assert_eq!(primary, 2);
        assert!(d.edit(EditOp::Insert("#"), None));
        assert_eq!(text_of(&d, i), "-#one\n-#two\n-#three\n");
        // A line command acts at every caret, as one undo step, and the carets stay.
        assert!(d.edit(EditOp::DuplicateLines, None));
        assert_eq!(d.tabs[i].ready().unwrap().view.extra.len(), 2);
        assert_eq!(
            text_of(&d, i),
            "-#one\n-#one\n-#two\n-#two\n-#three\n-#three\n"
        );
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "-#one\n-#two\n-#three\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn select_next_occurrence_grows_the_selections_and_typing_follows() {
        let (mut d, i, _path, dir) = file_docs("selnext", b"foo bar foo\nfoo\n");
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(1);
        // A caret first selects its word, then each call adds the next match.
        assert!(r.select_next());
        assert_eq!(r.view.sel.range(), 0..3);
        assert!(r.select_next());
        assert_eq!((r.view.sel.range(), r.view.extra.len()), (8..11, 1));
        assert!(r.select_next());
        assert_eq!((r.view.sel.range(), r.view.extra.len()), (12..15, 2));
        // All three are selected: nothing more to add.
        assert!(!r.select_next());
        assert!(d.edit(EditOp::Insert("x"), None));
        assert_eq!(text_of(&d, i), "x bar x\nx\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "foo bar foo\nfoo\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn outdent_acts_at_every_caret_as_one_undo_step() {
        let (mut d, i, _path, dir) = file_docs("multioutdent", b"\ta\n\tb\nc\n\t\td\n");
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(2);
        r.add_caret(11);
        assert!(d.edit(EditOp::Outdent, None));
        assert_eq!(text_of(&d, i), "a\n\tb\nc\n\td\n");
        // Both carets stay, on their lines.
        let r = d.tabs[i].ready().unwrap();
        let (list, _) = r.all_sels();
        assert_eq!(list.iter().map(|s| s.caret).collect::<Vec<_>>(), [1, 9]);
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "\ta\n\tb\nc\n\t\td\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn word_removal_acts_at_every_caret_as_one_undo_step() {
        let (mut d, i, _path, dir) = file_docs("multiword", b"one two\nthree four\n");
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(7);
        r.add_caret(18);
        assert!(d.edit(EditOp::WordLeft, None));
        assert_eq!(text_of(&d, i), "one \nthree \n");
        assert_eq!(d.tabs[i].ready().unwrap().view.extra.len(), 1);
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "one two\nthree four\n");
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(4);
        r.view.extra = vec![Selection::at(8)];
        assert!(d.edit(EditOp::WordRight, None));
        assert_eq!(text_of(&d, i), "one \n four\n");
        assert_eq!(d.tabs[i].ready().unwrap().view.extra.len(), 1);
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "one two\nthree four\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_caret_is_removed_unless_it_is_the_last() {
        let (mut d, i, _path, dir) = file_docs("rmcaret", b"one\ntwo\nthree\n");
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(0);
        r.add_caret(4);
        r.add_caret(8);
        assert!(r.remove_caret(4));
        assert_eq!(
            r.all_sels().0.iter().map(|s| s.caret).collect::<Vec<_>>(),
            [0, 8]
        );
        // Not on a caret: nothing; the primary is the one removed: the one before takes over.
        assert!(!r.remove_caret(5));
        assert!(r.remove_caret(8));
        assert_eq!((r.view.sel.caret, r.view.extra.len()), (0, 0));
        // The last one stays.
        assert!(!r.remove_caret(0));
        assert!(d.edit(EditOp::Insert("#"), None));
        assert_eq!(text_of(&d, i), "#one\ntwo\nthree\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_commands_act_at_every_caret_as_one_undo_step() {
        let (mut d, i, _path, dir) = file_docs("multiline", b"b\na\nz\nd\nc\n");
        let r = d.tabs[i].ready_mut().unwrap();
        // Two carets, one on each of two lines far apart: delete both lines.
        r.view.sel = Selection::at(0);
        r.add_caret(8);
        assert!(d.edit(EditOp::DeleteLines, None));
        assert_eq!(text_of(&d, i), "a\nz\nd\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "b\na\nz\nd\nc\n");
        // Two selections over separate blocks sort each block alone.
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection {
            anchor: 0,
            caret: 4,
            goal_col: None,
        };
        r.view.extra = vec![Selection {
            anchor: 6,
            caret: 10,
            goal_col: None,
        }];
        assert!(d.edit(EditOp::SortLines(lines::SortOrder::Ascending), None));
        assert_eq!(text_of(&d, i), "a\nb\nz\nc\nd\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), "b\na\nz\nd\nc\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typing_on_a_column_past_short_lines_pads_them_with_spaces() {
        let src = "abcdef\nx\n\nabcdef\n";
        let (mut d, i, _path, dir) = file_docs("column-virtual", src.as_bytes());
        // Carets at column 4 on every line: the short ones get spaces up to it, in one step.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((0, 4), (3, 4));
        assert!(d.edit(EditOp::Insert("Z"), None));
        assert_eq!(text_of(&d, i), "abcdZef\nx   Z\n    Z\nabcdZef\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), src);
        assert!(!d.edit(EditOp::Undo, None), "one step");
        // The rectangle's left edge counts: dragged from column 6 back to 3.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((0, 6), (3, 3));
        assert!(d.edit(EditOp::Insert("Z"), None));
        assert_eq!(text_of(&d, i), "abcZ\nx  Z\n   Z\nabcZ\n");
        assert!(d.edit(EditOp::Undo, None));
        // A column inside every line adds nothing; and one line alone is padded too.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((1, 3), (1, 3));
        assert!(d.edit(EditOp::Insert("Z"), None));
        assert_eq!(text_of(&d, i), "abcdef\nx  Z\n\nabcdef\n");
        assert!(d.edit(EditOp::Undo, None));
        // Ordinary typing with carets that are not a column's is not padded.
        let r = d.tabs[i].ready_mut().unwrap();
        r.view.sel = Selection::at(8);
        r.add_caret(9);
        assert!(d.edit(EditOp::Insert("Z"), None));
        assert_eq!(text_of(&d, i), "abcdef\nxZ\nZ\nabcdef\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_column_selection_counts_wide_characters_and_short_lines() {
        let src = "abcdef\n\u{6f22}\u{5b57}ef\nx\nabcdef\n";
        let (mut d, i, _path, dir) = file_docs("column", src.as_bytes());
        let r = d.tabs[i].ready_mut().unwrap();
        // Columns 2 to 4: "cd"; the second wide character; the line's end (it is shorter);
        // "cd".
        r.select_column((0, 2), (3, 4));
        let (list, primary) = r.all_sels();
        let ranges: Vec<_> = list.iter().map(|s| s.range()).collect();
        assert_eq!(ranges, [2..4, 10..13, 17..17, 20..22]);
        assert_eq!(primary, 3);
        assert!(d.edit(EditOp::Insert("X"), None));
        assert_eq!(text_of(&d, i), "abXef\n\u{6f22}Xef\nx X\nabXef\n");
        // One undo step brings all four lines back, and one caret is left.
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), src);
        assert!(d.tabs[i].ready().unwrap().view.extra.is_empty());
        // Delete removes what is selected on every line.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((0, 2), (3, 4));
        assert!(d.edit(EditOp::Backspace, None));
        assert_eq!(text_of(&d, i), "abef\n\u{6f22}ef\nx\nabef\n");
        // A short line is left alone.
        assert!(d.edit(EditOp::Undo, None));
        // A line for every row pastes one to each.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((0, 2), (3, 4));
        assert!(d.edit(EditOp::Paste("1\n2\n3\n4"), None));
        assert_eq!(text_of(&d, i), "ab1ef\n\u{6f22}2ef\nx3\nab4ef\n");
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(text_of(&d, i), src);
        // The column copy of two carets on two lines ends with an empty row: it is a line.
        let r = d.tabs[i].ready_mut().unwrap();
        r.select_column((0, 1), (1, 1));
        assert!(d.edit(EditOp::Paste("a\n"), None));
        assert_eq!(text_of(&d, i), "aabcdef\n\u{6f22}\u{5b57}ef\nx\nabcdef\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_toggle_follow_edits_and_go_round() {
        let (mut d, i, _path, dir) = file_docs("marks", b"a\nb\nc\nd\n");
        assert!(!d.go_to_bookmark(true));
        for line in [2, 4] {
            d.go_to(line, 1);
            d.tabs[i].ready_mut().unwrap().toggle_bookmark();
        }
        assert_eq!(d.tabs[i].ready().unwrap().bookmarks, [1, 3]);
        let caret_line = |d: &Docs| {
            let r = d.tabs[i].ready().unwrap();
            r.buffer.line_of(r.view.sel.caret)
        };
        assert!(d.go_to_bookmark(true));
        assert_eq!(caret_line(&d), 1);
        assert!(d.go_to_bookmark(true));
        assert_eq!(caret_line(&d), 3);
        assert!(d.go_to_bookmark(false));
        assert_eq!(caret_line(&d), 1);
        assert!(d.go_to_bookmark(false));
        assert_eq!(caret_line(&d), 3);
        // A line typed above moves both; Undo moves them back.
        d.go_to(1, 1);
        assert!(d.edit(EditOp::Newline, None));
        assert_eq!(d.tabs[i].ready().unwrap().bookmarks, [2, 4]);
        assert!(d.edit(EditOp::Undo, None));
        assert_eq!(d.tabs[i].ready().unwrap().bookmarks, [1, 3]);
        d.go_to(2, 1);
        d.tabs[i].ready_mut().unwrap().toggle_bookmark();
        assert_eq!(d.tabs[i].ready().unwrap().bookmarks, [3]);
        // A click in the gutter's bookmark cell names the line, whatever the caret is on.
        let r = d.tabs[i].ready_mut().unwrap();
        let caret = r.view.sel;
        r.toggle_bookmark_at(0);
        r.toggle_bookmark_at(3);
        assert_eq!((r.bookmarks.clone(), r.view.sel), (vec![0], caret));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn go_to_clamps_to_the_text() {
        let (mut d, i, _path, dir) = file_docs("goto", "one\nçay two\nthree".as_bytes());
        let caret = |d: &Docs| d.tabs[i].ready().unwrap().view.sel.caret;
        assert!(d.go_to(2, 1));
        assert_eq!(caret(&d), 4);
        // A column inside a character goes to its start; one past the end, to the line's end.
        assert!(d.go_to(2, 2));
        assert_eq!(caret(&d), 4);
        assert!(d.go_to(2, 99));
        assert_eq!(caret(&d), 12);
        assert!(d.go_to(0, 0));
        assert_eq!(caret(&d), 0);
        assert!(d.go_to(99, 3));
        assert_eq!(caret(&d), 15);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typing_marks_the_tab_and_saving_clears_it() {
        let (mut d, i, path, dir) = file_docs("edit", b"one\r\ntwo\r\n");
        assert!(!d.tabs[i].modified());
        assert_eq!(d.labels(), ["file.txt"]);
        let rev = d.tabs[i].revision;
        assert!(d.edit(EditOp::Insert("X"), None));
        assert!(d.tabs[i].modified());
        assert_eq!(d.labels(), ["\u{2022} file.txt"]);
        assert_eq!(d.tabs[i].title(), "\u{2022} file.txt");
        assert!(d.tabs[i].revision > rev);
        assert_eq!(d.tabs[i].ready().unwrap().revision, d.tabs[i].revision);
        // Enter uses the file's line ending; a paste is converted to it.
        assert!(d.edit(EditOp::Newline, None));
        assert!(d.edit(EditOp::Paste("a\nb\rc"), None));
        assert_eq!(text_of(&d, i), "X\r\na\r\nb\r\ncone\r\ntwo\r\n");
        let eol = d.tabs[i].ready().unwrap().info.eol;
        assert_eq!((eol.crlf, eol.lf, eol.cr), (5, 0, 0));
        // The file is untouched until it is saved.
        assert_eq!(std::fs::read(&path).unwrap(), b"one\r\ntwo\r\n");
        d.save(i, false).unwrap();
        assert!(!d.tabs[i].modified());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"X\r\na\r\nb\r\ncone\r\ntwo\r\n"
        );
        // The save is not seen as a change on disk.
        d.check_changed();
        assert!(!d.tabs[i].is_loading() && !d.tabs[i].changed_on_disk);
        // Undo goes back past the save point: modified again; redo returns to it.
        assert!(d.edit(EditOp::Undo, None));
        assert!(d.tabs[i].modified());
        assert!(d.edit(EditOp::Redo, None));
        assert!(!d.tabs[i].modified());
        assert!(!d.edit(EditOp::Redo, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_on_disk_does_not_replace_unsaved_text() {
        let (mut d, i, path, dir) = file_docs("disk", b"one\n");
        d.edit(EditOp::Insert("mine "), None);
        std::fs::write(&path, "theirs, and longer\n").unwrap();
        d.check_changed();
        assert!(d.tabs[i].changed_on_disk && !d.tabs[i].is_loading());
        assert_eq!(d.tabs[i].banner(), Some(strings::FILE_CHANGED));
        assert_eq!(text_of(&d, i), "mine one\n");
        // Saving refuses until told to overwrite.
        assert!(matches!(
            d.save(i, false),
            Err(SaveFailed::Error(SaveError::ChangedOnDisk))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
        d.save(i, true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"mine one\n");
        assert!(!d.tabs[i].changed_on_disk && d.tabs[i].banner().is_none());
        // Without unsaved changes a change on disk reloads, as before.
        std::fs::write(&path, "theirs again, longer still\n").unwrap();
        d.check_changed();
        assert!(d.tabs[i].is_loading());
        d.wait_load(Instant::now() + Duration::from_secs(10), None, false);
        assert_eq!(text_of(&d, i), "theirs again, longer still\n");
        assert!(!d.tabs[i].modified());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_load_result_for_an_old_revision_does_not_end_the_wait() {
        // `open` starts a load on a thread, and `load_now` (as a busy machine lets it come
        // late) replaces it after that thread has finished: its result for the old revision is
        // still queued. The wait for a later reload must not return on it.
        let dir = mdshared_app::paths::canonical_or_absolute(&std::env::temp_dir())
            .join(format!("mdedit-stale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("file.txt");
        std::fs::write(&path, b"one\n").unwrap();
        let mut d = docs();
        let i = d.open(&path);
        std::thread::sleep(Duration::from_millis(300));
        d.load_now(i, None, false);
        std::fs::write(&path, "theirs again, longer still\n").unwrap();
        d.check_changed();
        assert!(d.tabs[i].is_loading());
        d.wait_load(Instant::now() + Duration::from_secs(10), None, false);
        assert_eq!(text_of(&d, i), "theirs again, longer still\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_with_replaced_bytes_is_read_only() {
        // UTF-16 with an odd final byte.
        let (mut d, i, _, dir) = file_docs("lossy", &[0xFF, 0xFE, b'a', 0, b'b']);
        assert!(d.tabs[i].ready().unwrap().info.lossy);
        d.clear_toast();
        assert!(!d.edit(EditOp::Insert("x"), None));
        assert!(
            d.toast(Instant::now())
                .is_some_and(|t| t.contains("read-only"))
        );
        assert!(matches!(d.save(i, false), Err(SaveFailed::NotSavable)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fable review #2: the rename's move never replaces a file at the new name, one that
    /// appeared after the look before it included.
    #[test]
    fn the_rename_move_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("mdedit-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("notes.txt"), dir.join("notes.md"));
        std::fs::write(&from, "mine").unwrap();
        std::fs::write(&to, "theirs").unwrap();
        let e = move_no_replace(&from, &to).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&from).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "theirs");
        std::fs::remove_file(&to).unwrap();
        move_no_replace(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_moves_the_tab_to_the_new_file() {
        let (mut d, i, path, dir) = file_docs("saveas", b"fn main() {}\n");
        d.edit(EditOp::Insert("// x\n"), None);
        let to = dir.join("copy.rs");
        d.save_as(i, &to, None, false).unwrap();
        assert_eq!(d.tabs[i].name(), "copy.rs");
        assert!(!d.tabs[i].modified());
        assert_eq!(std::fs::read(&to).unwrap(), b"// x\nfn main() {}\n");
        assert_eq!(std::fs::read(&path).unwrap(), b"fn main() {}\n");
        let r = d.tabs[i].ready().unwrap();
        assert_eq!(r.language.map(Language::name), Some("Rust"));
        // Onto a file another tab shows: refused.
        let j = d.open(&path);
        d.load_now(j, None, false);
        assert!(d.save_as(j, &to, None, false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_marks_move_with_edits() {
        let (mut d, i, _, dir) = file_docs("find", b"ab ab ab ab\n");
        d.find_set("ab", FindOptions::default());
        let marks = |d: &Docs| d.tabs[i].ready().unwrap().find.matches.clone();
        assert_eq!(marks(&d), [0..2, 3..5, 6..8, 9..11]);
        // find_set selected the first match; put the caret inside the second and type.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(4);
        d.edit(EditOp::Insert("X"), None);
        assert_eq!(marks(&d), [0..2, 7..9, 10..12]);
        assert!(d.find_stale());
        // Typing right before a match moves it; right after one leaves it.
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(7);
        d.edit(EditOp::Insert("Y"), None);
        assert_eq!(marks(&d), [0..2, 8..10, 11..13]);
        d.tabs[i].ready_mut().unwrap().view.sel = Selection::at(2);
        d.edit(EditOp::Insert("Z"), None);
        assert_eq!(marks(&d), [0..2, 9..11, 12..14]);
        // The new search finds what the text now holds.
        d.refind();
        assert!(!d.find_stale());
        assert_eq!(text_of(&d, i), "abZ aXb Yab ab\n");
        assert_eq!(marks(&d), [0..2, 9..11, 12..14]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn colours_window_follows_line_changes() {
        let mut c = LineColors {
            first: 10,
            lines: (0..5).map(|k| vec![span(0, 4, k)]).collect(),
            dark: false,
            generation: 1,
            requested: Some((0..20, false)),
            partial: false,
        };
        let change = |first_line, lines_before, lines_after| Change {
            first_line,
            lines_before,
            lines_after,
            ..Change::default()
        };
        // A line added above the window: it moves down.
        c.edited(&change(3, 1, 2), 0);
        assert_eq!((c.first, c.lines.len()), (11, 5));
        assert!(c.requested.is_none());
        // Line 12 split in two at byte 2: its start keeps its colour, the new line is plain.
        c.edited(&change(12, 1, 2), 2);
        assert_eq!(c.lines.len(), 6);
        assert_eq!(c.lines[1], [span(0, 2, 1)]);
        assert!(c.lines[2].is_empty());
        assert_eq!(c.lines[3], [span(0, 4, 2)]);
        // Three lines joined into one.
        c.edited(&change(13, 3, 1), 0);
        assert_eq!(c.lines.len(), 4);
        // Below the window: nothing moves.
        c.edited(&change(40, 1, 5), 0);
        assert_eq!((c.first, c.lines.len()), (11, 4));
        // A change that runs into the window from above drops it.
        c.edited(&change(9, 4, 1), 0);
        assert!(c.line(11, false).is_none());
    }

    #[test]
    fn line_colors_window() {
        let mut c = LineColors::default();
        assert!(c.line(0, false).is_none());
        c.first = 10;
        c.lines = vec![Vec::new(); 5];
        c.dark = true;
        c.generation = 1;
        assert!(c.line(9, true).is_none());
        assert!(c.line(10, true).is_some());
        assert!(c.line(14, true).is_some());
        assert!(c.line(15, true).is_none());
        assert!(c.line(12, false).is_none());
        assert!(c.covers(&(10..15), true));
        assert!(!c.covers(&(10..16), true));
        assert!(!c.covers(&(10..15), false));
    }

    #[test]
    fn find_labels() {
        let mut f = FindState::default();
        assert_eq!(f.label(None), "");
        f.text = "x".into();
        assert_eq!(f.label(None), "No matches");
        f.searching = true;
        assert_eq!(f.label(None), "Searching");
        f.searching = false;
        f.matches = vec![0..1, 4..5];
        assert_eq!(f.label(None), "2 matches");
        assert_eq!(f.label(Some(1)), "2 of 2");
    }

    fn docs() -> Docs {
        Docs::new(1254, Arc::new(|_| {}))
    }

    #[test]
    fn a_file_that_never_existed_has_no_gone_banner() {
        let dir = mdshared_app::paths::canonical_or_absolute(&std::env::temp_dir())
            .join(format!("mdedit-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = docs();
        let i = d.open(&dir.join("never-there.txt"));
        d.load_now(i, None, false);
        let doc = &d.tabs[i];
        assert!(matches!(doc.state, DocState::Failed(_)));
        assert!(doc.missing);
        assert!(!doc.shows_gone_banner());
        // A file read and then deleted shows the banner over its text.
        let path = dir.join("was-there.txt");
        std::fs::write(&path, "text\n").unwrap();
        let j = d.open(&path);
        d.load_now(j, None, false);
        assert!(d.tabs[j].ready().is_some());
        std::fs::remove_file(&path).unwrap();
        d.check_changed();
        assert!(d.tabs[j].shows_gone_banner());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layouts_follow_the_text_not_the_reload() {
        // A reload bumps the document's revision while the old text stays; the text's own
        // revision changes only when the new text is taken in.
        let dir = mdshared_app::paths::canonical_or_absolute(&std::env::temp_dir())
            .join(format!("mdedit-rev-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(&path, "one\ntwo\n").unwrap();
        let mut d = docs();
        let i = d.open(&path);
        d.load_now(i, None, false);
        let first = d.tabs[i].ready().unwrap().revision;
        assert_eq!(first, d.tabs[i].revision);
        std::fs::write(&path, "one\nTWO\n").unwrap();
        d.start_load(i);
        assert_ne!(d.tabs[i].revision, first);
        assert_eq!(d.tabs[i].ready().unwrap().revision, first);
        let applied = d.wait_load(Instant::now() + Duration::from_secs(10), None, false);
        assert!(applied.active_ready);
        let r = d.tabs[i].ready().unwrap();
        assert_eq!(r.revision, d.tabs[i].revision);
        assert_ne!(r.revision, first);
        let mut line = String::new();
        r.buffer.line_text(1, &mut line);
        assert_eq!(line, "TWO");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vue_and_svelte_files_open_with_their_language() {
        for (name, want) in [("App.vue", "Vue"), ("page.svelte", "Svelte")] {
            let buf = Buffer::from_text(
                "<script>
let a = 1;
</script>
",
            );
            let lang = language_of(Path::new(name), &buf);
            assert_eq!(lang.map(Language::name), Some(want), "{name}");
        }
    }

    #[test]
    fn language_lookup_reads_only_the_start_of_the_first_line() {
        let long = format!("#!/usr/bin/env python\n{}", "x".repeat(10));
        let buf = Buffer::from_text(&long);
        let lang = language_of(Path::new("script"), &buf);
        assert_eq!(lang.map(Language::name), Some("Python"));
        // One line of 3 MB: found by extension, and the first line is not copied whole (the
        // lookup sees at most FIRST_LINE_BYTES, which this checks through a mode line placed
        // past them).
        let mut one = "a".repeat(3 << 20);
        one.push_str(" -*- mode: python -*-");
        let buf = Buffer::from_text(&one);
        assert_eq!(
            language_of(Path::new("data.json"), &buf).map(Language::name),
            Some("JSON")
        );
        assert!(language_of(Path::new("data.unknown"), &buf).is_none());
    }

    #[test]
    fn tabs_open_close_move() {
        let dir = mdshared_app::paths::canonical_or_absolute(&std::env::temp_dir())
            .join(format!("mdedit-docs-{}", std::process::id()));
        let mut d = docs();
        let a = d.add_pending(&dir.join("a.txt"));
        let b = d.add_pending(&dir.join("b.txt"));
        assert_eq!((a, b), (0, 1));
        // File names compare without case on Windows and macOS: there "A.txt" is the tab "a.txt".
        let one = mdshared_app::paths::NAMES_IGNORE_CASE;
        let upper = d.add_pending(&dir.join("A.txt"));
        assert_eq!(upper, if one { 0 } else { 2 });
        let c = d.add_pending(&dir.join("c.txt"));
        assert_eq!(c, if one { 2 } else { 3 });
        d.active = Some(c);
        assert!(d.move_tab(c, 0));
        assert_eq!(d.active(), Some(0));
        assert_eq!(d.tabs[0].name(), "c.txt");
        d.close(0, None);
        assert_eq!(d.tabs.len(), if one { 2 } else { 3 });
        assert_eq!(d.active(), Some(0));
        d.close_all(None);
        assert!(d.tabs.is_empty() && d.active().is_none());
    }
}
