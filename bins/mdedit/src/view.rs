//! The text view: font metrics, gutter, line layout (whole lines and chunks), painting of text,
//! selection, find marks and caret, hit testing, both scrollbars. DESIGN.md section 10.
//!
//! Lines are shaped with the view's own parley context in the monospace family and drawn with its
//! own `TextEngine` straight into the window's composed bitmap. A line of at most
//! `WHOLE_LINE_BYTES` is one layout; a longer one is cut by a `display::ChunkIndex` and only the
//! chunks on screen, plus one each side, are shaped. A chunk is placed at the x its start's counts
//! give: narrow columns times the advance plus wide characters times the measured width of a
//! wide glyph, zero-width characters nothing. Layouts are cached by what they show (a hash of the
//! text, its start column, colours, theme), not by where it is, so an edit re-shapes only the
//! lines whose text changed and equal lines share one layout.

pub mod cache;
pub mod metrics;
mod point;
pub mod wrap;

use crate::chrome::Ctx;
use crate::docs::{Doc, DocState, Ready};
use cache::Lru;
use mdedit_core::display::{ChunkIndex, ChunkStart, Cols, DisplayLine};
use mdedit_core::fold::heads_block;
use mdedit_core::limits::TWIN_LINE_MAX;
use mdedit_core::limits::WHOLE_LINE_BYTES;
use mdedit_highlight::{Span, foreground};
use mdshared_text::{TextEngine, shared_fonts};
use mdshared_ui::gfx::{Face, Rect, Rgb, mix};
use mdshared_ui::glyph;
use mdshared_ui::scroll;
use metrics::*;
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, Layout, LayoutContext,
    StyleProperty,
};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub type Brush = [u8; 4];

#[cfg(windows)]
pub const MONO: &str = "Consolas, Cascadia Mono, Noto Sans Mono, DejaVu Sans Mono, monospace";
/// The colour emoji families come before the `monospace` generic: that generic can reach a
/// monochrome font that has the emoji before any emoji font is tried.
#[cfg(all(not(windows), not(target_os = "macos")))]
pub const MONO: &str =
    "Consolas, Cascadia Mono, Noto Sans Mono, DejaVu Sans Mono, Noto Color Emoji, monospace";
/// macOS: SF Mono where it is installed, else Menlo (fontique's `monospace` there is Courier).
#[cfg(target_os = "macos")]
pub const MONO: &str = "SF Mono, Menlo, Monaco, Apple Color Emoji, monospace";
/// What a wide glyph's width is measured on.
const WIDE_SAMPLE: &str =
    "\u{6F22}\u{5B57}\u{6F22}\u{5B57}\u{6F22}\u{5B57}\u{6F22}\u{5B57}\u{6F22}\u{5B57}";
/// Long-line chunk indexes a document keeps (one per line).
pub const CHUNK_INDEXES: usize = 256;
/// The banner over the text.
pub const BANNER_H: f32 = 34.0;
/// The AI bar's `InfoBar` card: one line with its action on the title row is this high.
pub const AI_CARD_H: f32 = 48.0;
/// The space left at the card's sides, and twice that above and below it.
pub const AI_CARD_INSET: f32 = 8.0;
/// The AI bar's strip: the card and the room around it.
pub const AI_BAR_H: f32 = AI_CARD_H + AI_CARD_INSET;
/// A window narrower than this (logical px) cannot keep the toolkit's least title width
/// (`infobar::MIN_INLINE_TEXT`, 160) beside the action, so the action goes on a second row.
pub const AI_NARROW_W: f32 = 440.0;
/// The card with its action on a second row, as the toolkit lays it out.
pub const AI_CARD_NARROW_H: f32 = 80.0;
/// The strip for a window `w` wide: the one-row card, or the two-row card when narrow.
pub fn ai_bar_h(w: f32) -> f32 {
    if w < AI_NARROW_W {
        AI_CARD_NARROW_H + AI_CARD_INSET
    } else {
        AI_BAR_H
    }
}
/// What shows at a line's end with Show whitespace on: LF, CRLF, CR.
const EOL_MARKS: [&str; 3] = ["\u{2193}", "\u{21B5}", "\u{2190}"];
/// The horizontal scrollbar's band at the bottom of the text area.
const HBAR_H: f32 = 12.0;
/// Screens of lines the layout cache holds.
const CACHE_SCREENS: usize = 4;

/// Font metrics at one scale and zoom, device px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub scale: f32,
    pub zoom: u32,
    pub size: f32,
    pub advance: f32,
    /// The width of a wide (CJK) glyph, measured in the fallback font the system gives.
    pub wide: f32,
    pub line_h: i32,
    /// Where the baseline sits below a line's top.
    pub baseline: f32,
}

impl Metrics {
    /// The advance in logical px.
    pub fn advance_l(&self) -> f32 {
        self.advance / self.scale
    }

    /// Where a chunk starts, device px from column 0.
    fn chunk_x(&self, c: &ChunkStart) -> f64 {
        cols_x(c.cols(), self.advance, self.wide)
    }
}

/// One shaped line or chunk, and the map between its display text and the buffer.
pub struct Shaped {
    pub layout: Layout<Brush>,
    pub dl: DisplayLine,
    /// Device px.
    pub width: f32,
    /// The layout's first baseline, device px from its top.
    pub baseline: f32,
}

impl Shaped {
    /// The x of an offset inside this text (bytes from its start), device px from its start.
    pub fn x_of(&self, offset: usize) -> f32 {
        let i = self.dl.to_display(offset);
        if i == 0 {
            return 0.0;
        }
        if i >= self.dl.text.len() {
            return self.width;
        }
        Cursor::from_byte_index(&self.layout, i, Affinity::Downstream)
            .geometry(&self.layout, 0.0)
            .x0 as f32
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct LineKey {
    /// A hash of the text shaped, and its length.
    text: u64,
    len: usize,
    /// The display column the text starts at (tab stops depend on it).
    col: usize,
    /// Where the text starts in its line, which the colour spans are relative to.
    in_line: usize,
    /// A hash of the line's colour spans; 0 when it has none.
    colors: u64,
    dark: bool,
}

fn text_hash(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Where things are in the text region this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Geom {
    /// The text region below the banner, logical px.
    pub area: Rect,
    pub gutter_w: f32,
    /// Lines in the buffer.
    pub lines: usize,
    pub view_lines: f64,
    /// `view_lines` and the horizontal bar's band: the rows to draw (one may start inside the
    /// band, as it always could under the idle bar).
    pub draw_lines: f64,
    /// Text width (gutter excluded), logical px.
    pub view_w: f32,
    pub extent: f32,
    /// Word wrap: `top` is a line and a row in it, and nothing scrolls sideways.
    pub wrapped: bool,
    /// Lines that show: all but those inside folds.
    pub rows: usize,
    /// The view's top as the vertical scrollbar measures it: a row among those that show, or
    /// with word wrap the top line's number.
    pub top: f64,
}

/// One line as drawn: its place and its parts, each a chunk with the device x of its start
/// from column 0 and its y. Without word wrap the parts are the chunks in view, side by side;
/// with it they are the line's rows in view, one below the other.
struct ShownLine {
    line: usize,
    /// The row it is on (the line's own number unless compare mode has fillers).
    row: usize,
    y: i32,
    h: i32,
    /// The line's start is among the parts (the line number goes beside it).
    first: bool,
    parts: Vec<(Chunk, f64, i32)>,
}

/// The source line at the view's top, from 0, with the fraction of it above the top (with word
/// wrap, the share of the line's rows above it): the editor's side of synced scrolling with the
/// preview pane.
pub fn source_top(r: &mut Ready) -> f64 {
    if r.wrapped() {
        let p = wrap::top(r);
        let n = wrap::rows(r, p.line).len().max(1) as f64;
        p.line as f64 + p.row as f64 / n
    } else if r.view.top.is_finite() {
        r.view.top.max(0.0)
    } else {
        0.0
    }
}

/// The editor's last screen of scrolling, as [`source_top`] gives tops: `(tail, end)`, `end`
/// the top when scrolled to the bottom and `tail` one screen above it (or the first line).
/// Without wrapping the bottom is the last line at the view's bottom; with it, the last row at
/// the view's top, as far as wrapped scrolling goes.
pub fn source_ends(r: &mut Ready) -> (f64, f64) {
    let vl = r.view.view_lines.max(0.0);
    if r.wrapped() {
        let last = r.buffer.len_lines().saturating_sub(1);
        let end = wrap::step(
            r,
            wrap::Pos {
                line: last,
                row: usize::MAX,
            },
            0,
        );
        let tail = wrap::step(r, end, -(vl.floor() as isize));
        let mut at = |p: wrap::Pos| {
            let n = wrap::rows(r, p.line).len().max(1) as f64;
            p.line as f64 + p.row as f64 / n
        };
        (at(tail), at(end))
    } else {
        let end = max_top(shown_rows(r), vl);
        let tail = (end - vl).max(0.0);
        let line = |v: f64| {
            if r.view.folds.is_empty() || v <= 0.0 {
                return v;
            }
            let row = v.floor();
            r.view.folds.line_at_row(row as usize) as f64 + (v - row)
        };
        (line(tail), line(end))
    }
}

/// Puts source line `top` (from 0, fractional as [`source_top`] gives it) at the view's top.
/// The next layout pass clamps it.
pub fn set_source_top(r: &mut Ready, top: f64) {
    if !top.is_finite() {
        return;
    }
    let top = top.max(0.0);
    if r.wrapped() {
        let last = r.buffer.len_lines().saturating_sub(1);
        let line = r.view.folds.shown((top.floor() as usize).min(last));
        let n = wrap::rows(r, line).len().max(1);
        let part = (top - line as f64).clamp(0.0, 1.0);
        r.view.top = line as f64;
        r.view.top_row = ((part * n as f64) as usize).min(n - 1);
        r.view.row_rest = 0.0;
    } else {
        r.view.top = top;
    }
}

/// Scrolls the text by `by` rows, down when positive. The next layout pass clamps it.
pub fn scroll_rows(r: &mut Ready, by: f64) {
    if r.wrapped() {
        wrap::scroll(r, by);
    } else if r.view.folds.is_empty() {
        r.view.top += by;
    } else {
        let v = top_rows(r) + by;
        set_top_rows(r, v);
    }
}

/// The view's top as a row among the lines that show. `Ready::top` is a line of the document,
/// so that it means the same when folds open and close; without folds the two are one.
fn top_rows(r: &Ready) -> f64 {
    if r.view.folds.is_empty() || !r.view.top.is_finite() || r.view.top <= 0.0 {
        return r.view.top;
    }
    let line = r.view.top.floor();
    let shown = r.view.folds.shown(line as usize);
    let part = if shown == line as usize {
        r.view.top - line
    } else {
        0.0
    };
    r.view.folds.row_of(shown) as f64 + part
}

fn set_top_rows(r: &mut Ready, v: f64) {
    if r.view.folds.is_empty() || !v.is_finite() || v <= 0.0 {
        r.view.top = v;
        return;
    }
    let row = v.floor();
    r.view.top = r.view.folds.line_at_row(row as usize) as f64 + (v - row);
}

/// Lines that show: all but those inside folds.
fn shown_rows(r: &Ready) -> usize {
    let lines = r.buffer.len_lines().max(1);
    if let Some(al) = &r.view.align {
        return al.rows(lines);
    }
    lines - r.view.folds.hidden().min(lines - 1)
}

/// How strongly a changed row is tinted, and the part of it that differs.
const ROW_TINT: f32 = 0.13;
const ROW_TINT_DARK: f32 = 0.2;
const INTRA_TINT: f32 = 0.32;

/// Most lines a view asks colours for when folds are on screen.
const SHOWN_LINES_MAX: usize = 10_000;

/// The lines the view shows, from its top to its bottom, hidden ones between them included:
/// what colours are asked for. Past [`SHOWN_LINES_MAX`] lines it stops, so the text below a
/// larger fold stays plain while the fold is on screen.
pub fn shown_lines(r: &Ready) -> Range<usize> {
    shown_lines_in(&r.buffer, &r.view)
}

/// [`shown_lines`] for any of a document's views.
pub fn shown_lines_in(buffer: &mdedit_core::Buffer, v: &crate::docs::ViewState) -> Range<usize> {
    let lines = buffer.len_lines();
    if let Some(al) = &v.align {
        // Compare mode: the top is a row, and fillers have no line.
        let rows = visible(v.top, v.view_lines + v.bar_lines, al.rows(lines));
        if rows.is_empty() {
            return 0..0;
        }
        let last = al.line_near(rows.end - 1, lines);
        return al.line_near(rows.start, lines)..(last + 1).min(lines);
    }
    let vis = visible(v.top, v.view_lines + v.bar_lines, lines);
    if v.folds.is_empty() {
        return vis;
    }
    let rows = (v.view_lines + v.bar_lines).ceil().max(1.0) as usize + 1;
    let end = v.folds.line_at_row(v.folds.row_of(vis.start) + rows);
    vis.start..end.clamp(vis.start, lines.min(vis.start + SHOWN_LINES_MAX))
}

/// What the minimap needs of the view: the rows that show, where the view is among them (its
/// first row, fractional, and how many rows it spans) and the range its scroll position runs
/// over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapScene {
    pub rows: usize,
    pub first: f64,
    pub span: f64,
    pub range: f64,
}

/// The view as the minimap draws it. Without word wrap it is the rows in view exactly. With it
/// the minimap still has one row per line, and the view is placed in them to a wrapped row: a
/// line's row is shared equally by its wrapped rows, so the band starts and ends at the fraction
/// of a line the top and the bottom row of the view are. (The bottom row may be only partly in
/// view and counts whole, so the band can be up to one wrapped row too tall.) The scroll range
/// is the one of the editor's own scrollbar with wrap: the top line, over the lines less one.
pub fn map_scene(r: &mut Ready, g: &Geom) -> MapScene {
    if !g.wrapped {
        return MapScene {
            rows: g.rows,
            first: g.top,
            span: g.view_lines,
            range: g.rows as f64 - g.view_lines,
        };
    }
    let at = |r: &mut Ready, p: wrap::Pos, after: bool| {
        let n = wrap::rows(r, p.line).len().max(1) as f64;
        let part = (p.row + usize::from(after)) as f64 / n;
        r.view.folds.row_of(r.view.folds.shown(p.line)) as f64 + part
    };
    let top = wrap::top(r);
    let first = at(r, top, false);
    let n = (g.view_lines.ceil() as isize - 1).max(0);
    let bottom = wrap::step(r, top, n);
    let last = at(r, bottom, true);
    MapScene {
        rows: g.rows,
        first,
        span: (last - first).max(f64::MIN_POSITIVE),
        range: (g.rows as f64 - 1.0).max(0.0),
    }
}

/// Puts the view's first row at `first` (a row among those that show) for the minimap; with word
/// wrap, at the fraction of that row's line, in wrapped rows.
pub fn map_scroll(r: &mut Ready, g: &Geom, first: f64) {
    if g.wrapped {
        let f = if first.is_finite() {
            first.max(0.0)
        } else {
            0.0
        };
        let row = (f.floor() as usize).min(g.rows.saturating_sub(1));
        let line = r.view.folds.line_at_row(row);
        let n = wrap::rows(r, line).len().max(1);
        let part = (f - row as f64).clamp(0.0, 1.0);
        r.view.top = line as f64;
        r.view.top_row = ((part * n as f64) as usize).min(n - 1);
        r.view.row_rest = 0.0;
    } else {
        scroll_to(r, g, first);
    }
}

/// Puts line `top` (fractional without word wrap) at the view's top: a scrollbar's answer.
pub fn scroll_to(r: &mut Ready, g: &Geom, top: f64) {
    if g.wrapped {
        let last = g.lines.saturating_sub(1) as f64;
        let line = if top.is_finite() {
            top.floor().clamp(0.0, last)
        } else {
            0.0
        };
        r.view.top = r.view.folds.shown(line as usize) as f64;
        r.view.top_row = 0;
        r.view.row_rest = 0.0;
    } else {
        set_top_rows(r, clamp_top(top, g.rows, g.view_lines));
    }
}

impl Geom {
    /// What the vertical scrollbar measures: content and view, in lines. With word wrap the
    /// thumb's place is the top line's number, so the last line can reach the top.
    pub fn vscroll(&self) -> (f32, f32) {
        let view = self.view_lines as f32;
        if self.wrapped {
            ((self.lines as f32 - 1.0).max(0.0) + view, view)
        } else {
            (self.rows as f32, view)
        }
    }

    /// Device x of display column 0 at the current horizontal scroll.
    fn origin_x(&self, scale: f32, left: f64) -> f64 {
        ((self.area.x + self.gutter_w + TEXT_PAD) * scale) as f64 - (left * scale as f64).round()
    }

    fn text_rect(&self) -> Rect {
        Rect::new(
            self.area.x + self.gutter_w,
            self.area.y,
            (self.area.w - self.gutter_w).max(0.0),
            self.area.h,
        )
    }

    /// The vertical scrollbar's track and thumb. None in visual editing: the box shows its block
    /// whole, held at the block's first line, so a bar there could not move; the page scrolls.
    pub fn vbar(&self) -> Option<(Rect, Rect)> {
        if crate::live::bare() {
            return None;
        }
        let (content, view) = self.vscroll();
        scroll::scrollbar(self.area, content, view, self.top as f32)
    }

    /// The horizontal scrollbar's track and thumb, the same geometry turned on its side.
    pub fn hbar(&self, left: f64) -> Option<(Rect, Rect)> {
        if crate::live::bare() {
            return None;
        }
        let t = self.text_rect();
        hscrollbar(
            Rect::new(t.x, t.y, (t.w - HBAR_H).max(0.0), t.h),
            self.extent,
            self.view_w,
            left as f32,
        )
    }
}

/// Whether the horizontal bar shows for a text region: the same test as [`Geom::hbar`] makes.
fn hbar_shown(area: Rect, gutter_w: f32, extent: f32, view_w: f32) -> bool {
    !crate::live::bare()
        && extent > view_w + 0.5
        && (area.w - gutter_w - HBAR_H).max(0.0) >= 24.0
        && area.h >= HBAR_H
}

/// The horizontal track and thumb for `area`, or `None` when everything fits.
pub fn hscrollbar(area: Rect, content: f32, view: f32, offset: f32) -> Option<(Rect, Rect)> {
    if content <= view + 0.5 || area.w < 24.0 || area.h < HBAR_H {
        return None;
    }
    let track = Rect::new(area.x + 2.0, area.bottom() - HBAR_H, area.w - 4.0, HBAR_H);
    let len = (track.w * view / content).clamp(28.0_f32.min(track.w), track.w);
    let t = (offset / (content - view)).clamp(0.0, 1.0);
    let thumb = Rect::new(track.x + t * (track.w - len), track.y, len, track.h);
    Some((track, thumb))
}

fn draw_hscrollbar(c: &mut Ctx, track: Rect, thumb: Rect, active: bool) {
    let h = if active { 8.0 } else { 3.0 };
    if active {
        c.p.rbox_a(
            Rect::new(track.x, track.bottom() - h - 3.0, track.w, h),
            h / 2.0,
            c.pal.thumb,
            0.10,
        );
    }
    let r = Rect::new(thumb.x, track.bottom() - h - 3.0, thumb.w, h);
    c.p.rbox_a(r, h / 2.0, c.pal.thumb, if active { 0.85 } else { 0.55 });
}

/// What the text region draws that is not in the document.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawState {
    pub dark: bool,
    pub caret: bool,
    /// The caret's line has its band and its number stands out: the pane has the keyboard.
    pub band: bool,
    /// Spaces, tabs and line endings show as marks.
    pub whitespace: bool,
    pub vbar_active: bool,
    pub hbar_active: bool,
    /// The second pane of a split view: its scrollbars hit as its own.
    pub other: bool,
    /// The pane's compare arrows point right (the other pane is at its right), else left.
    pub arrow_right: bool,
}

/// The spans of a line that reach into its bytes `from..to`, the part a chunk draws. A line's
/// spans are sorted and do not overlap (stale ones after an edit too), so this is two binary
/// searches: a long line has thousands of spans (D-315), and each frame looks at the spans of
/// every chunk on screen for its cache key.
fn chunk_spans(spans: &[Span], from: usize, to: usize) -> &[Span] {
    if from >= to {
        return &[];
    }
    let a = spans.partition_point(|s| (s.end as usize) <= from);
    let b = spans.partition_point(|s| (s.start as usize) < to).max(a);
    &spans[a..b]
}

fn spans_hash(spans: Option<&[Span]>) -> u64 {
    let Some(spans) = spans.filter(|s| !s.is_empty()) else {
        return 0;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for s in spans {
        (s.start, s.end, s.color).hash(&mut h);
    }
    h.finish() | 1
}

/// One chunk of a line: where it starts and the offset it ends at.
#[derive(Clone, Copy, Debug)]
struct Chunk {
    start: ChunkStart,
    end: usize,
}

/// Runs `f` on the chunk index of `line`, made (and kept) on first use. `None` for a line short
/// enough to be shaped whole.
fn with_index<T>(
    r: &mut Ready,
    line: usize,
    f: impl FnOnce(&mut ChunkIndex, &mdedit_core::Buffer) -> T,
) -> Option<T> {
    if r.buffer.line_range(line).len() <= WHOLE_LINE_BYTES {
        return None;
    }
    if r.chunks.get_mut(&line).is_none() {
        r.chunks.insert(line, ChunkIndex::new(&r.buffer, line));
    }
    let index = r.chunks.get_mut(&line)?;
    Some(f(index, &r.buffer))
}

/// The chunk `k` of a complete enough index (its end is known).
fn chunk_k(index: &ChunkIndex, k: usize, line_end: usize) -> Chunk {
    let s = index.starts();
    Chunk {
        start: s[k],
        end: s.get(k + 1).map_or(line_end, |n| n.offset),
    }
}

fn whole(r: &Ready, line: usize) -> Chunk {
    let range = r.buffer.line_range(line);
    Chunk {
        start: ChunkStart {
            offset: range.start,
            ..ChunkStart::default()
        },
        end: range.end,
    }
}

/// The chunk of `line` that holds `offset`.
fn chunk_at_offset(r: &mut Ready, line: usize, offset: usize) -> Chunk {
    let end = r.buffer.line_range(line).end;
    with_index(r, line, |index, buf| {
        index.extend_to(buf, crate::live::tab_width(), offset);
        let k = metrics::chunk_at_offset(index.starts(), offset);
        chunk_k(index, k, end)
    })
    .unwrap_or_else(|| whole(r, line))
}

/// The chunk of `line` under `x` (px from column 0, in the units of `advance` and `wide`).
fn chunk_at_x(r: &mut Ready, line: usize, x: f64, advance: f32, wide: f32) -> Chunk {
    let end = r.buffer.line_range(line).end;
    let cx = |c: &ChunkStart| cols_x(c.cols(), advance, wide);
    with_index(r, line, |index, buf| {
        index.extend_while(buf, crate::live::tab_width(), |last| cx(last) <= x);
        let k = chunk_at_x_in(index.starts(), x, cx);
        let mut extra = 0;
        index.extend_while(buf, crate::live::tab_width(), |_| {
            extra += 1;
            extra <= 1
        });
        chunk_k(index, k, end)
    })
    .unwrap_or_else(|| whole(r, line))
}

/// The chunks of `line` to draw for the device x range `xs`: those overlapping it plus one each
/// side.
fn chunks_in_view(r: &mut Ready, line: usize, xs: Range<f64>, m: &Metrics) -> Vec<Chunk> {
    let end = r.buffer.line_range(line).end;
    let cx = |c: &ChunkStart| m.chunk_x(c);
    with_index(r, line, |index, buf| {
        index.extend_while(buf, crate::live::tab_width(), |last| cx(last) <= xs.end);
        let mut extra = 0;
        index.extend_while(buf, crate::live::tab_width(), |_| {
            extra += 1;
            extra <= 2
        });
        let shown = metrics::chunks_in_view(index.starts(), xs.clone(), cx);
        shown.map(|k| chunk_k(index, k, end)).collect()
    })
    .unwrap_or_else(|| vec![whole(r, line)])
}

/// The estimated x of `offset` from its line's column 0, logical px: the chunk's start plus the
/// counts of the text before `offset` in it, with the advances of the last frame.
pub fn x_of(r: &mut Ready, offset: usize) -> f64 {
    let line = r.buffer.line_of(offset);
    let c = chunk_at_offset(r, line, offset);
    let mut text = String::new();
    r.buffer
        .text(c.start.offset..offset.max(c.start.offset), &mut text);
    let cols: Cols = c.start.cols().after(&text, crate::live::tab_width());
    cols_x(cols, r.view.advance, r.view.wide_advance)
}

/// Keeps `offset` in view (with the margin), or centres it when `center` and it is off screen.
/// Uses the view size of the last frame.
pub fn reveal(r: &mut Ready, offset: usize, center: bool) {
    reveal_with(r, offset, center, true);
}

/// [`reveal`] without the margin: scrolls only when `offset` is outside the view (a selection
/// drag, whose pointer inside the text must not move it).
pub fn reveal_no_margin(r: &mut Ready, offset: usize) {
    reveal_with(r, offset, false, false);
}

fn reveal_with(r: &mut Ready, offset: usize, center: bool, margin: bool) {
    // What is brought into view is not left inside a fold.
    let line = r.buffer.line_of(offset);
    r.view.folds.reveal(line);
    if r.wrapped() {
        wrap::reveal(r, offset, center, margin);
        return;
    }
    let v = reveal_top(
        top_rows(r),
        r.row_of_line(line),
        r.view.view_lines,
        shown_rows(r),
        center,
        margin,
    );
    set_top_rows(r, v);
    let x = x_of(r, offset);
    r.view.left = reveal_left(
        r.view.left,
        x,
        r.view.view_w,
        r.view.advance,
        center,
        margin,
    );
}

/// A shaped line number and its width.
type Number = Rc<(Layout<Brush>, f32)>;

pub struct View {
    fonts: FontContext,
    lcx: LayoutContext<Brush>,
    engine: TextEngine,
    pub metrics: Option<Metrics>,
    pub zoom: u32,
    cache: Lru<LineKey, Rc<Shaped>>,
    numbers: Lru<(usize, Rgb), Number>,
    scratch: String,
    /// What an input method is composing, drawn at the caret of the pane with the keyboard.
    pub preedit: Option<mdshared_ui::textfield::Preedit>,
}

impl View {
    pub fn new() -> View {
        let mut engine = TextEngine::new(4 << 20);
        engine.set_subpixel(crate::platform::subpixel_order());
        // `shared_fonts` has the shared fallbacks applied on every system.
        let fonts = shared_fonts();
        View {
            fonts,
            lcx: LayoutContext::new(),
            engine,
            metrics: None,
            zoom: 100,
            cache: Lru::new(400),
            numbers: Lru::new(400),
            scratch: String::new(),
            preedit: None,
        }
    }

    /// Drops every layout (theme, scale or zoom changed).
    pub fn clear(&mut self) {
        self.cache.clear();
        self.numbers.clear();
    }

    fn build(
        &mut self,
        text: &str,
        size: f32,
        fg: Rgb,
        brushes: &[(Range<usize>, Rgb)],
    ) -> Layout<Brush> {
        let stack = crate::live::font_stack();
        let mut b = self.lcx.ranged_builder(&mut self.fonts, text, 1.0, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::from(stack.as_str())));
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::Brush([fg[0], fg[1], fg[2], 255]));
        for (r, c) in brushes {
            if r.start < r.end {
                b.push(StyleProperty::Brush([c[0], c[1], c[2], 255]), r.clone());
            }
        }
        // After every default and run style: it must win for the clusters that need emoji.
        mdshared_text::push_emoji_runs(&mut b, text, &stack);
        let mut layout = b.build(text);
        layout.break_all_lines(None);
        layout.align(Alignment::Start, AlignmentOptions::default());
        layout
    }

    /// The metrics at `scale`, measured once per scale and zoom.
    pub fn metrics(&mut self, scale: f32) -> Metrics {
        if let Some(m) = self
            .metrics
            .filter(|m| m.scale == scale && m.size == font_px(self.zoom) * scale)
        {
            return m;
        }
        let size = font_px(self.zoom) * scale;
        let sample = self.build("0000000000", size, [0, 0, 0], &[]);
        let advance = sample.width() / 10.0;
        let wide_sample = self.build(WIDE_SAMPLE, size, [0, 0, 0], &[]);
        let wide = (wide_sample.width() / 10.0).max(advance);
        let line_h = line_height(size);
        let first = sample
            .lines()
            .next()
            .map(|l| l.metrics().baseline)
            .unwrap_or(size);
        let baseline = (((line_h as f32 - sample.height()) / 2.0) + first).round();
        let m = Metrics {
            scale,
            zoom: self.zoom,
            size,
            advance,
            wide,
            line_h,
            baseline,
        };
        self.metrics = Some(m);
        self.clear();
        m
    }

    /// Lays out the region without drawing: clamps the scroll and records the view size in the
    /// document, so the colours for the visible lines can be asked for before painting.
    pub fn layout(&mut self, doc: &mut Doc, region: Rect, scale: f32) -> Option<Geom> {
        let m = self.metrics(scale);
        let area = text_area(doc, region);
        let r = doc.ready_mut()?;
        Some(geom(r, area, &m))
    }

    /// Draws what an input method is composing at `at` (the caret's device position, the row's
    /// top), underlined, the clause the input method has selected shaded, with `rest` (the row's
    /// text after the caret) moved right after it, in the plain text colour. Returns where its
    /// caret goes, when `caret` (the blink is on).
    fn draw_preedit(
        &mut self,
        c: &mut Ctx,
        pre: &mdshared_ui::textfield::Preedit,
        rest: &str,
        at: (i32, i32),
        clip: (i32, i32, i32, i32),
        caret: bool,
    ) -> Option<i32> {
        let (pal, scale) = (*c.pal, c.p.scale);
        let m = self.metrics?;
        let (x, y, lh) = (at.0, at.1, m.line_h);
        let layout = self.build(&pre.text, m.size, pal.text, &[]);
        let mut width_of = |text: &str| -> i32 {
            if text.is_empty() {
                0
            } else {
                self.build(text, m.size, pal.text, &[]).width().round() as i32
            }
        };
        let w = layout.width().ceil() as i32;
        let caret_dx = width_of(&pre.text[..pre.caret()]);
        let clause = pre
            .cursor
            .filter(|c| c.0 < c.1)
            .map(|(a, b)| (width_of(&pre.text[..a]), width_of(&pre.text[..b])));
        fill_clipped(c, (x, y, clip.2, y + lh), clip, pal.page, 1.0);
        if let Some((a, b)) = clause {
            fill_clipped(c, (x + a, y, x + b, y + lh), clip, pal.selection, 0.35);
        }
        let first = layout
            .lines()
            .next()
            .map_or(m.size, |l| l.metrics().baseline);
        let gy = y as f32 + m.baseline - first;
        self.engine
            .draw_layout_clipped(c.p.bmp, &layout, x as f32, gy.round(), clip);
        if !rest.is_empty() {
            let after = self.build(rest, m.size, pal.text, &[]);
            self.engine
                .draw_layout_clipped(c.p.bmp, &after, (x + w) as f32, gy.round(), clip);
        }
        let t = scale.round().max(1.0) as i32;
        let uy = ((y as f32 + m.baseline + 2.0 * scale).round() as i32).min(y + lh - t);
        fill_clipped(c, (x, uy, x + w, uy + t), clip, pal.text, 1.0);
        caret.then_some(x + caret_dx)
    }

    /// The layout of one line or chunk. Offsets in it are bytes from the chunk's start.
    fn shaped(&mut self, r: &mut Ready, line: usize, ch: Chunk, dark: bool) -> Rc<Shaped> {
        let range = r.buffer.line_range(line);
        let (c, end) = (ch.start, ch.end);
        let mut source = std::mem::take(&mut self.scratch);
        source.clear();
        r.buffer.text(c.offset..end, &mut source);
        let in_line = c.offset - range.start;
        let spans = r
            .view
            .colors
            .line(line, dark)
            .map(|s| chunk_spans(s, in_line, in_line + source.len()))
            .filter(|s| !s.is_empty());
        let key = LineKey {
            text: text_hash(&source),
            len: source.len(),
            col: c.col,
            in_line,
            colors: spans_hash(spans),
            dark,
        };
        if let Some(s) = self.cache.get(&key) {
            self.scratch = source;
            return s.clone();
        }
        let size = self.metrics.map_or(14.0, |m| m.size);
        let mut dl = DisplayLine::new();
        dl.build(&source, 0, c.col, crate::live::tab_width());
        let mut brushes = Vec::new();
        for s in spans.unwrap_or(&[]) {
            // Spans are bytes in the line; stale ones (the line was just edited) may run past
            // its end or sit inside a character, so they are cut to the text and to boundaries.
            let cut = |x: u32| {
                let mut x = (x as usize).saturating_sub(in_line).min(source.len());
                while !source.is_char_boundary(x) {
                    x -= 1;
                }
                x
            };
            let (a, b) = (cut(s.start), cut(s.end));
            if (s.end as usize) > in_line && a < b {
                brushes.push((dl.to_display(a)..dl.to_display(b), s.color));
            }
        }
        self.scratch = source;
        let layout = self.build(&dl.text, size, foreground(dark), &brushes);
        let width = layout.width();
        let baseline = layout.lines().next().map_or(0.0, |l| l.metrics().baseline);
        let shaped = Rc::new(Shaped {
            layout,
            dl,
            width,
            baseline,
        });
        self.cache.insert(key, shaped.clone());
        shaped
    }

    /// The mark of a line ending (`EOL_MARKS`), kept with the line numbers under keys no line
    /// number has.
    fn eol_mark(&mut self, kind: usize, color: Rgb) -> Number {
        let key = (usize::MAX - kind, color);
        if let Some(l) = self.numbers.get(&key) {
            return l.clone();
        }
        let size = self.metrics.map_or(14.0, |m| m.size);
        let layout = self.build(EOL_MARKS[kind], size, color, &[]);
        let baseline = layout.lines().next().map_or(0.0, |l| l.metrics().baseline);
        let v = Rc::new((layout, baseline));
        self.numbers.insert(key, v.clone());
        v
    }

    fn number(&mut self, n: usize, color: Rgb) -> Number {
        if let Some(l) = self.numbers.get(&(n, color)) {
            return l.clone();
        }
        let size = self.metrics.map_or(14.0, |m| m.size);
        let layout = self.build(&n.to_string(), size, color, &[]);
        let baseline = layout.lines().next().map_or(0.0, |l| l.metrics().baseline);
        let v = Rc::new((layout, baseline));
        self.numbers.insert((n, color), v.clone());
        v
    }

    /// Draws the text region. `bands`, when given, limits drawing to those lines (a caret blink
    /// or move); the caller has clipped the painter to them. Returns the time spent.
    pub fn draw(
        &mut self,
        c: &mut Ctx,
        doc: &mut Doc,
        region: Rect,
        s: &DrawState,
        bands: Option<&[usize]>,
    ) -> Duration {
        let started = Instant::now();
        let pal = *c.pal;
        let scale = c.p.scale;
        let m = self.metrics(scale);
        let area = text_area(doc, region);
        if bands.is_none() {
            c.p.fill(region, pal.page);
            if let Some(text) = doc.banner() {
                draw_banner(c, Rect::new(region.x, region.y, region.w, BANNER_H), text);
            }
        }
        let name = doc.name();
        let (done, total) = doc.progress();
        let r = match &mut doc.state {
            DocState::Ready(r) => r,
            DocState::Pending | DocState::Loading => {
                let pct = (done * 100).checked_div(total).unwrap_or(0);
                let text = format!("Loading {name}… {pct}%");
                c.p.text_center(Face::Ui, 13.5, area, &text, pal.muted);
                return started.elapsed();
            }
            DocState::Failed(e) => {
                let text = format!("{name}: {e}");
                c.p.text_center(Face::Ui, 13.5, area, &text, pal.muted);
                return started.elapsed();
            }
        };
        let g = geom(r, area, &m);
        if bands.is_none() && !s.other {
            c.hit(crate::ui::Hit::Text, area);
            if s.band {
                c.hit(
                    crate::ui::Hit::Gutter,
                    Rect::new(area.x, area.y, g.gutter_w, area.h),
                );
            }
        }
        // The pointer is in the gutter of the pane that has the keyboard: chevrons show.
        let gutter_hot = s.band
            && matches!(
                c.hover,
                Some(
                    crate::ui::Hit::Gutter | crate::ui::Hit::Fold(_) | crate::ui::Hit::Bookmark(_)
                )
            );
        let (x0, y0, x1, y1) = c.p.dev_rect(area);
        let gutter_r = ((area.x + g.gutter_w) * scale).round() as i32;
        let base = current_clip(c.p);
        let text_clip = intersect((gutter_r, y0, x1, y1), base);
        let origin = g.origin_x(scale, r.view.left);
        let adv = m.advance as f64;
        let lh = m.line_h;
        let band_c = mix(pal.page, pal.text, 0.035);
        // The lines the replace strip limits Replace to: a faint tint while it is open.
        let scope_c = mix(pal.page, pal.accent, 0.07);
        let window = r.match_window();
        let scope_lines = r.scope().map(|s| {
            let last =
                if s.end > s.start && r.buffer.line_range(r.buffer.line_of(s.end)).start == s.end {
                    s.end - 1
                } else {
                    s.end
                };
            r.buffer.line_of(s.start)..=r.buffer.line_of(last)
        });
        let sel = r.view.sel.range();
        let sel_is_current = r
            .view
            .find_current
            .and_then(|k| r.find.matches.get(k))
            .is_some_and(|m| *m == sel);
        let caret_line = r.buffer.line_of(r.view.sel.caret);
        let band_line = s.band.then_some(caret_line);
        // The tint of the caret's line is a preference; its number stays marked.
        let band_fill = band_line.filter(|_| crate::live::highlight_line());
        // The other selections of several carets, in document order.
        let len = r.buffer.len_bytes();
        let extras: Vec<(Range<usize>, usize)> = r
            .view
            .extra
            .iter()
            .map(|s| {
                let range = s.range();
                (range.start.min(len)..range.end.min(len), s.caret.min(len))
            })
            .collect();
        let alone = extras.is_empty();
        // The bracket pair at the caret, and the selected word whose other occurrences show.
        let brackets = r.brackets().map(|(a, b)| [a, b]);
        let twin = (!sel_is_current).then(|| r.twin_word()).flatten();
        let mut line_text = String::new();
        let bracket_c = mix(pal.page, pal.text, 0.22);
        let ws_c = mix(pal.page, pal.text, 0.32);
        let mut ws_text = String::new();
        let dot = ((scale * 1.6).round() as i32).max(1);
        let hair = (scale.round() as i32).max(1);
        // The horizontal view, device px from column 0.
        let xs = {
            let s = scale as f64;
            (r.view.left * s).max(0.0)..(r.view.left + g.view_w as f64) * s + adv
        };
        let mark_a = if pal.dark { 0.38 } else { 0.45 };
        let fold_c = mix(pal.page, pal.text, 0.5);
        let wanted = |i: usize| bands.is_none_or(|b| b.contains(&i));
        let mut shown_lines: Vec<ShownLine> = Vec::new();
        // Compare mode: the diff, its colours, and the filler rows in view.
        let align = r.view.align.clone();
        let tints = align
            .as_ref()
            .map(|_| crate::compare::tints(pal.dark, pal.page, pal.text));
        let tint_of = |row: usize| {
            let (al, t) = (align.as_ref()?, tints.as_ref()?);
            t.of(al.kind(row)?, al.right)
        };
        let mut fillers: Vec<i32> = Vec::new();
        // Compare mode: the first rows of differences in view, for their copy arrows.
        let mut arrows: Vec<(i32, usize)> = Vec::new();
        let row_tint = if pal.dark { ROW_TINT_DARK } else { ROW_TINT };
        if g.wrapped {
            let mut p = wrap::top(r);
            let mut y = y0;
            while y < y1 && p.line < g.lines {
                let rows = wrap::rows(r, p.line);
                let end = r.buffer.line_range(p.line).end;
                let line_y = y;
                let mut parts = Vec::new();
                for k in p.row.min(rows.len() - 1)..rows.len() {
                    if y >= y1 {
                        break;
                    }
                    let chunk = Chunk {
                        start: rows[k],
                        end: rows.get(k + 1).map_or(end, |n| n.offset),
                    };
                    parts.push((chunk, 0.0, y));
                    y += lh;
                }
                shown_lines.push(ShownLine {
                    line: p.line,
                    row: p.line,
                    y: line_y,
                    h: y - line_y,
                    first: p.row == 0,
                    parts,
                });
                p = wrap::Pos {
                    line: r.view.folds.next(p.line),
                    row: 0,
                };
            }
        } else {
            for row in visible(g.top, g.draw_lines, g.rows) {
                let y = y0 + line_y(row, g.top, lh).round() as i32;
                if bands.is_none()
                    && let Some(h) = align.as_ref().and_then(|al| al.hunk_starting_at(row))
                {
                    arrows.push((y, h));
                }
                let Some(i) = r.line_on_row(row) else {
                    // A filler row: nothing on this side, opposite lines on the other.
                    if bands.is_none() {
                        fillers.push(y);
                    }
                    continue;
                };
                if !wanted(i) {
                    continue;
                }
                let parts = chunks_in_view(r, i, xs.clone(), &m)
                    .into_iter()
                    .map(|ch| (ch, m.chunk_x(&ch.start), y))
                    .collect();
                shown_lines.push(ShownLine {
                    line: i,
                    row,
                    y,
                    h: lh,
                    first: true,
                    parts,
                });
            }
        }
        if let Some(t) = &tints {
            for &y in &fillers {
                c.p.fill_dev(x0, y, x1, y + lh, t.filler, 1.0);
            }
        }
        for shown_line in &shown_lines {
            let (i, y, h) = (shown_line.line, shown_line.y, shown_line.h);
            if sel.is_empty() && alone && Some(i) == band_fill {
                c.p.fill_dev(x0, y, x1, y + h, band_c, 1.0);
            } else if scope_lines.as_ref().is_some_and(|s| s.contains(&i)) {
                c.p.fill_dev(x0, y, x1, y + h, scope_c, 1.0);
            } else if bands.is_some() {
                c.p.fill_dev(x0, y, x1, y + h, pal.page, 1.0);
            }
            let tint = tint_of(shown_line.row);
            if let Some(col) = tint {
                c.p.fill_dev(x0, y, x1, y + h, col, row_tint);
            }
            let intra = tint
                .zip(
                    align
                        .as_ref()
                        .and_then(|a| a.intra(shown_line.row))
                        .filter(|m| !m.is_empty()),
                )
                .map(|(col, m)| (m, col));
            let range = r.buffer.line_range(i);
            let with_break = r.buffer.line_range_with_break(i);
            let folded = r.view.folds.headed(i).is_some();
            // Find marks overlapping the line.
            let marks: &[Range<usize>] = {
                let all = &r.find.matches;
                let a = all
                    .partition_point(|m| m.end <= range.start)
                    .max(window.start);
                let b = all
                    .partition_point(|m| m.start < with_break.end.max(range.start + 1))
                    .min(window.end);
                &all[a.min(b)..b]
            };
            let first_mark = r
                .find
                .matches
                .partition_point(|m| m.end <= range.start)
                .max(window.start);
            let marks: Vec<(Range<usize>, bool)> = marks
                .iter()
                .enumerate()
                .map(|(k, m)| (m.clone(), r.view.find_current == Some(first_mark + k)))
                .collect();
            // Other occurrences of the selected word on this line, as whole words.
            let mut twins: Vec<Range<usize>> = Vec::new();
            if let Some(word) = twin.as_deref().filter(|_| range.len() <= TWIN_LINE_MAX) {
                line_text.clear();
                r.buffer.text(range.clone(), &mut line_text);
                let word_char = |c: char| c.is_alphanumeric() || c == '_';
                for (k, _) in line_text.match_indices(word) {
                    let end = k + word.len();
                    let whole = !line_text[..k].chars().next_back().is_some_and(word_char)
                        && !line_text[end..].chars().next().is_some_and(word_char);
                    if whole && range.start + k != sel.start {
                        twins.push(range.start + k..range.start + end);
                    }
                }
            }
            for &(chunk, cx, y) in &shown_line.parts {
                let shaped = self.shaped(r, i, chunk, s.dark);
                let (ch, end) = (chunk.start, chunk.end);
                let x = origin + cx;
                let last = end == range.end;
                if !g.wrapped {
                    r.view.widest = r
                        .view
                        .widest
                        .max(((cx + shaped.width as f64) / scale as f64) as f32);
                }
                let span = |a: usize, b: usize| -> Option<(i32, i32)> {
                    let (a, b) = (a.max(ch.offset), b.min(end));
                    if a > b || (a == b && a != end) {
                        return None;
                    }
                    let xa = x + shaped.x_of(a - ch.offset) as f64;
                    let xb = x + shaped.x_of(b - ch.offset) as f64;
                    Some((xa.round() as i32, xb.round() as i32))
                };
                for (mr, current) in &marks {
                    if let Some((a, b)) = span(mr.start, mr.end) {
                        let (col, alpha) = if *current {
                            (pal.find_current, 0.6)
                        } else {
                            (pal.find_mark, mark_a)
                        };
                        let b = if b <= a {
                            a + (adv / 2.0).round() as i32
                        } else {
                            b
                        };
                        fill_clipped(c, (a, y, b, y + lh), text_clip, col, alpha);
                    }
                }
                if let Some((m, col)) = &intra
                    && let Some((a, b)) = span(range.start + m.start, range.start + m.end)
                {
                    fill_clipped(c, (a, y, b, y + lh), text_clip, *col, INTRA_TINT);
                }
                for t in &twins {
                    if let Some((a, b)) = span(t.start, t.end) {
                        fill_clipped(c, (a, y, b, y + lh), text_clip, pal.selection, 0.16);
                    }
                }
                for &o in brackets.iter().flatten() {
                    if range.contains(&o)
                        && o >= ch.offset
                        && o < end
                        && let Some((a, b)) = span(o, o + 1)
                    {
                        fill_clipped(c, (a, y, b, y + lh), text_clip, bracket_c, 1.0);
                    }
                }
                // A selection that is the current match shows as the match alone.
                if !sel.is_empty()
                    && !sel_is_current
                    && sel.start <= end
                    && sel.end >= ch.offset
                    && let Some((a, mut b)) = span(sel.start, sel.end)
                {
                    // A selected line break shows as half an advance past the line's end.
                    if last
                        && sel.end > range.end
                        && sel.start <= range.end
                        && with_break.end > range.end
                    {
                        b += (adv / 2.0).round() as i32;
                    }
                    fill_clipped(c, (a, y, b, y + lh), text_clip, pal.selection, 0.35);
                }
                // The other selections that reach into this part.
                let from = extras.partition_point(|e| e.0.end < ch.offset);
                for (er, _) in extras[from..].iter().take_while(|e| e.0.start <= end) {
                    if !er.is_empty()
                        && let Some((a, b)) = span(er.start, er.end)
                    {
                        fill_clipped(c, (a, y, b, y + lh), text_clip, pal.selection, 0.35);
                    }
                }
                let gy = y as f32 + m.baseline - shaped.baseline;
                self.engine.draw_layout_clipped(
                    c.p.bmp,
                    &shaped.layout,
                    x.round() as f32,
                    gy.round(),
                    text_clip,
                );
                // The other carets in this part: one at a part's end shows there only when the
                // line ends with it.
                if s.caret {
                    let w = (1.5 * scale).round().max(1.0) as i32;
                    for (_, at) in extras[from..].iter().take_while(|e| e.0.start <= end) {
                        if *at >= ch.offset && (*at < end || (*at == end && last)) {
                            let cx = (x + shaped.x_of(*at - ch.offset) as f64).round() as i32;
                            fill_clipped(c, (cx, y, cx + w, y + lh), text_clip, pal.text, 1.0);
                        }
                    }
                }
                // A folded block: a box with three dots after its first line.
                if last && folded {
                    let gap = if s.whitespace { 2.2 } else { 1.0 };
                    let a = (x + shaped.width as f64 + adv * gap).round() as i32;
                    let (w, h) = (
                        (adv * 2.6).round() as i32,
                        (lh as f32 * 0.56).round() as i32,
                    );
                    let top = y + (lh - h) / 2;
                    let hit = crate::ui::Hit::FoldBox(i);
                    let box_c = mix(
                        pal.page,
                        pal.text,
                        if c.hover == Some(hit) { 0.18 } else { 0.10 },
                    );
                    fill_clipped(c, (a, top, a + w, top + h), text_clip, box_c, 1.0);
                    if bands.is_none() && s.band {
                        let sc = scale;
                        c.hit(
                            hit,
                            Rect::new(a as f32 / sc, top as f32 / sc, w as f32 / sc, h as f32 / sc),
                        );
                    }
                    for k in 1..4 {
                        let (dx, dy) = (a + w * k / 4 - dot / 2, top + (h - dot) / 2);
                        fill_clipped(c, (dx, dy, dx + dot, dy + dot), text_clip, fold_c, 1.0);
                    }
                }
                if !s.whitespace {
                    continue;
                }
                // A dot in each space and a dash with a tick in each tab. A run of spaces is
                // measured once: its spaces are equally wide.
                ws_text.clear();
                r.buffer.text(ch.offset..end, &mut ws_text);
                let bytes = ws_text.as_bytes();
                let mid = y + lh / 2;
                let mut k = 0;
                while k < bytes.len() {
                    let byte = bytes[k];
                    if byte != b' ' && byte != b'\t' {
                        k += 1;
                        continue;
                    }
                    let mut e = k + 1;
                    while byte == b' ' && e < bytes.len() && bytes[e] == b' ' {
                        e += 1;
                    }
                    if let Some((xa, xb)) = span(ch.offset + k, ch.offset + e) {
                        let n = (e - k) as i32;
                        for j in 0..n {
                            let (a, b) = (xa + (xb - xa) * j / n, xa + (xb - xa) * (j + 1) / n);
                            if byte == b' ' {
                                let (dx, dy) = ((a + b - dot) / 2, mid - dot / 2);
                                let at = (dx, dy, dx + dot, dy + dot);
                                fill_clipped(c, at, text_clip, ws_c, 1.0);
                            } else {
                                let pad = ((adv * 0.2) as i32).max(1);
                                let (a, b) = (a + pad, (b - pad).max(a + pad + hair));
                                fill_clipped(c, (a, mid, b, mid + hair), text_clip, ws_c, 1.0);
                                let tick = (b - hair, mid - dot, b, mid + hair + dot);
                                fill_clipped(c, tick, text_clip, ws_c, 1.0);
                            }
                        }
                    }
                    k = e;
                }
                // The line ending, after the last of the line's text.
                if last && with_break.end > range.end {
                    let first = r.buffer.rope().byte(range.end);
                    let kind = match (with_break.end - range.end, first) {
                        (1, b'\n') => Some(0),
                        (2, b'\r') => Some(1),
                        (1, b'\r') => Some(2),
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        let mark = self.eol_mark(kind, ws_c);
                        let mx = x + shaped.width as f64 + adv * 0.3;
                        let my = y as f32 + m.baseline - mark.1;
                        self.engine.draw_layout_clipped(
                            c.p.bmp,
                            &mark.0,
                            mx.round() as f32,
                            my.round(),
                            text_clip,
                        );
                    }
                }
            }
        }
        // The caret.
        let caret = r.view.sel.caret;
        let caret_part = shown_lines
            .iter()
            .find(|l| l.line == caret_line)
            .and_then(|l| {
                if g.wrapped {
                    // The row that holds the caret, when it is among those drawn.
                    let part = l.parts.iter().rev().find(|p| p.0.start.offset <= caret);
                    part.filter(|p| caret <= p.0.end).copied()
                } else {
                    let chunk = chunk_at_offset(r, caret_line, caret);
                    Some((chunk, m.chunk_x(&chunk.start), l.y))
                }
            });
        let preedit = self.preedit.clone().filter(|_| s.band);
        if let Some((chunk, cx, y)) = caret_part.filter(|_| s.caret || preedit.is_some()) {
            let shaped = self.shaped(r, caret_line, chunk, s.dark);
            let in_chunk = caret.saturating_sub(chunk.start.offset);
            let x = origin + cx + shaped.x_of(in_chunk) as f64;
            let w = (1.5 * scale).round().max(1.0) as i32;
            let x = x.round() as i32;
            match preedit {
                Some(pre) => {
                    // The rest of the row moves right to make room, as typed text would.
                    let mut rest = String::new();
                    r.buffer.text(caret.min(chunk.end)..chunk.end, &mut rest);
                    let rest = rest.trim_end_matches(['\n', '\r']);
                    let caret_x = self.draw_preedit(c, &pre, rest, (x, y), text_clip, s.caret);
                    if let Some(cx) = caret_x {
                        fill_clipped(c, (cx, y, cx + w, y + lh), text_clip, pal.text, 1.0);
                    }
                }
                None => fill_clipped(c, (x, y, x + w, y + lh), text_clip, pal.text, 1.0),
            }
        }
        // The gutter: same background, numbers right-aligned.
        let gutter = intersect((x0, y0, gutter_r, y1), base);
        let pad_r = (GUTTER_PAD_R * scale).round() as i32;
        for shown_line in &shown_lines {
            let (i, y) = (shown_line.line, shown_line.y);
            let band = if sel.is_empty() && alone && Some(i) == band_fill {
                band_c
            } else {
                pal.page
            };
            fill_clipped(c, (x0, y, gutter_r, y + shown_line.h), gutter, band, 1.0);
            if let Some(col) = tint_of(shown_line.row) {
                fill_clipped(
                    c,
                    (x0, y, gutter_r, y + shown_line.h),
                    gutter,
                    col,
                    row_tint,
                );
            }
            if !shown_line.first {
                continue;
            }
            // The cell a click on sets or removes the bookmark; the fold cell, added after, wins
            // where they meet. Not in the second pane, whose gutter acts on the other document.
            if bands.is_none() && !s.other {
                let cell = Rect::new(
                    area.x,
                    y as f32 / scale,
                    metrics::BOOKMARK_CELL_W.min(g.gutter_w),
                    lh as f32 / scale,
                );
                c.hit(crate::ui::Hit::Bookmark(i), cell);
            }
            // A bookmark: a dot left of the number.
            if r.bookmarks.binary_search(&i).is_ok() {
                let d = (7.0 * scale).round() as i32;
                let (bx, by) = (x0 + (5.0 * scale).round() as i32, y + (lh - d) / 2);
                let dot = Rect::new(
                    bx as f32 / scale,
                    by as f32 / scale,
                    d as f32 / scale,
                    d as f32 / scale,
                );
                c.p.rbox(dot, d as f32 / scale / 2.0, pal.accent);
            }
            // A line that starts a block, or is folded: a chevron right of the number, shown
            // faintly while the pointer is in the gutter and always for a folded one. Only the
            // visible lines are asked.
            let folded = r.view.folds.headed(i).is_some();
            if folded
                || (gutter_hot
                    && !r.view.folds.suspended()
                    && heads_block(&r.buffer, i, crate::live::tab_width()))
            {
                let cell =
                    metrics::fold_cell(area.x, g.gutter_w, y as f32 / scale, lh as f32 / scale);
                let hit = crate::ui::Hit::Fold(i);
                let hovered = c.hover == Some(hit);
                let (cx, cy) = metrics::fold_icon_centre(&cell);
                if hovered && let Some(f) = c.fill_for(hit, false, false) {
                    let b = Rect::new(
                        cx - metrics::FOLD_HOVER_W / 2.0,
                        cell.y + 1.0,
                        metrics::FOLD_HOVER_W,
                        cell.h - 2.0,
                    );
                    c.p.rbox(b, 4.0, f);
                }
                let color = if hovered {
                    pal.text
                } else if folded {
                    pal.muted
                } else {
                    mix(pal.page, pal.faint, 0.8)
                };
                let g_name = if folded { glyph::RIGHT } else { glyph::DOWN };
                c.p.icon(g_name, metrics::FOLD_ICON, cx, cy, color);
                if bands.is_none() {
                    c.hit(hit, cell);
                }
            }
            if !crate::live::line_numbers() {
                continue;
            }
            let color = if Some(i) == band_line {
                pal.text
            } else {
                pal.faint
            };
            let n = self.number(i + 1, color);
            let x = gutter_r - pad_r - n.0.width().round() as i32;
            let gy = y as f32 + m.baseline - n.1;
            self.engine
                .draw_layout_clipped(c.p.bmp, &n.0, x as f32, gy.round(), gutter);
        }
        // The copy arrows: a cell at the left end of the gutter, at the first row of each
        // difference. The arrow points to the other pane.
        for &(y, hunk) in &arrows {
            let cell = Rect::new(
                area.x,
                y as f32 / scale,
                metrics::BOOKMARK_CELL_W.min(g.gutter_w),
                lh as f32 / scale,
            );
            let hit = crate::ui::Hit::CopyChange {
                other: s.other,
                hunk,
            };
            let hovered = c.hover == Some(hit);
            let (cx, cy) = (cell.cx(), cell.cy());
            if hovered && let Some(f) = c.fill_for(hit, false, false) {
                c.p.rbox(
                    Rect::new(cell.x, cell.y + 1.0, cell.w, cell.h - 2.0),
                    3.0,
                    f,
                );
            }
            let glyph_name = if s.arrow_right {
                glyph::FORWARD
            } else {
                glyph::BACK
            };
            let color = if hovered { pal.text } else { pal.accent };
            c.p.icon(glyph_name, 10.0, cx, cy, color);
            c.hit(hit, cell);
        }
        let (vscroller, hscroller) = if s.other {
            (
                crate::ui::Scroller::OtherText,
                crate::ui::Scroller::OtherTextH,
            )
        } else {
            (crate::ui::Scroller::Text, crate::ui::Scroller::TextH)
        };
        // Scrollbars sit over the text; a band repaint draws them again inside its clip.
        if let Some((track, thumb)) = g.vbar() {
            scroll::draw_scrollbar(c.p, &pal, track, thumb, s.vbar_active);
            if bands.is_none() {
                c.hit(crate::ui::Hit::ScrollBar(vscroller), track);
            }
        }
        if let Some((track, thumb)) = g.hbar(r.view.left) {
            draw_hscrollbar(c, track, thumb, s.hbar_active);
            if bands.is_none() {
                c.hit(crate::ui::Hit::ScrollBar(hscroller), track);
            }
        }
        let rows: usize = shown_lines.iter().map(|l| l.parts.len().max(1)).sum();
        let cap = (rows.max(16) * CACHE_SCREENS).max(64);
        if self.cache.cap() < cap {
            self.cache.set_cap(cap);
        }
        started.elapsed()
    }

    /// The buffer offset under logical `(x, y)` in the text region: y gives the line, x the
    /// chunk and then the position in its layout, snapped to a grapheme boundary.
    pub fn hit(
        &mut self,
        doc: &mut Doc,
        region: Rect,
        scale: f32,
        x: f32,
        y: f32,
    ) -> Option<usize> {
        let m = self.metrics(scale);
        let area = text_area(doc, region);
        let r = doc.ready_mut()?;
        let g = geom(r, area, &m);
        let dy = ((y - area.y) * scale) as f64;
        let rel = (x * scale) as f64 - g.origin_x(scale, r.view.left);
        let (line, chunk, cx) = if g.wrapped {
            // The row under y, counted from the one at the top.
            let n = (dy.max(0.0) / m.line_h.max(1) as f64).floor() as isize;
            let t = wrap::top(r);
            let p = wrap::step(r, t, n);
            let (start, end) = wrap::row(r, p);
            (p.line, Chunk { start, end }, 0.0)
        } else {
            let line = r.line_at_row(line_at(dy, g.top, m.line_h, g.rows));
            let chunk = chunk_at_x(r, line, rel.max(0.0), m.advance, m.wide);
            (line, chunk, m.chunk_x(&chunk.start))
        };
        let dark = r.view.colors.dark;
        let shaped = self.shaped(r, line, chunk, dark);
        let local = (rel - cx) as f32;
        let range = r.buffer.line_range(line);
        let offset = if local <= 0.0 {
            chunk.start.offset
        } else if local >= shaped.width {
            chunk.end
        } else {
            let cur = Cursor::from_point(&shaped.layout, local, shaped.layout.height() / 2.0);
            chunk.start.offset + shaped.dl.to_source(cur.index(), false)
        };
        let mut offset = r
            .buffer
            .snap_to_grapheme(offset.clamp(range.start, range.end));
        // The end of a row that is not its line's last shows on the next row: a click past it
        // stays on this one.
        if g.wrapped && offset == chunk.end && offset < range.end && offset > chunk.start.offset {
            offset = r.buffer.prev_grapheme(offset);
        }
        Some(offset.min(range.end))
    }

    /// How many whole columns the pointer at logical `x` is past the end of the line, when
    /// `offset` (what `hit` gave for it) is that line's end: a column selection dragged over short
    /// lines keeps its width, the lines being cut short by their ends. 0 elsewhere, and when the
    /// lines wrap (a row's end is not its line's).
    pub fn columns_past_end(
        &mut self,
        doc: &mut Doc,
        region: Rect,
        scale: f32,
        x: f32,
        offset: usize,
    ) -> usize {
        let m = self.metrics(scale);
        let area = text_area(doc, region);
        let Some(r) = doc.ready_mut() else {
            return 0;
        };
        let line = r.buffer.line_of(offset);
        if offset != r.buffer.line_range(line).end {
            return 0;
        }
        let g = geom(r, area, &m);
        if g.wrapped {
            return 0;
        }
        let rel = ((x * scale) as f64 - g.origin_x(scale, r.view.left)) / scale as f64;
        let past = rel - x_of(r, offset);
        let adv = m.advance_l() as f64;
        if adv > 0.0 && past > 0.0 {
            (past / adv).round() as usize
        } else {
            0
        }
    }
}

/// The region below the banner (file gone, or changed on disk under unsaved changes).
pub fn text_area(doc: &Doc, region: Rect) -> Rect {
    if doc.banner().is_some() {
        Rect::new(
            region.x,
            region.y + BANNER_H,
            region.w,
            (region.h - BANNER_H).max(0.0),
        )
    } else {
        region
    }
}

/// Computes the geometry, clamps the scroll and records the view size in `r`.
fn geom(r: &mut Ready, area: Rect, m: &Metrics) -> Geom {
    let scale = m.scale;
    let lines = r.buffer.len_lines().max(1);
    let adv_l = m.advance_l();
    // With line numbers off the gutter keeps its padding: the fold chevrons and bookmarks live there.
    let gutter_w = if crate::live::bare() {
        0.0
    } else if crate::live::line_numbers() {
        gutter_width(lines, adv_l, GUTTER_PAD_L + GUTTER_PAD_R)
    } else {
        GUTTER_PAD_L + GUTTER_PAD_R
    };
    let (y0, y1) = ((area.y * scale).round(), (area.bottom() * scale).round());
    let view_w = (area.w - gutter_w - TEXT_PAD).max(0.0);
    r.unfold_carets();
    let rows = shown_rows(r);
    let wrapped = r.wrapped();
    let extent = if wrapped {
        0.0
    } else {
        extent(r.info.longest_line_chars, adv_l, r.view.widest)
    };
    // The horizontal bar covers the view's bottom edge: the lines end above it, so the last
    // line can be scrolled clear of it.
    let own = !wrapped && hbar_shown(area, gutter_w, extent, view_w);
    r.view.bar_own = own;
    let bar = if own || (r.view.align.is_some() && r.view.bar_peer) {
        (HBAR_H * scale).round()
    } else {
        0.0
    };
    let vl = view_lines(y1 - y0 - bar, m.line_h);
    r.view.bar_lines = view_lines(bar, m.line_h);
    r.view.view_lines = vl;
    r.view.view_w = view_w;
    r.view.advance = adv_l;
    r.view.wide_advance = m.wide / scale;
    // Without wrap the clamp below does it; either way it is done once.
    let fit = std::mem::take(&mut r.view.fit_top);
    if wrapped {
        let mut p = wrap::top(r);
        if fit {
            p = p.min(wrap::lowest_full_top(r, vl));
        }
        wrap::set_top(r, p);
        r.view.left = 0.0;
    } else {
        let v = clamp_top(top_rows(r), rows, vl);
        set_top_rows(r, v);
        r.view.left = clamp_left(r.view.left, extent, view_w);
    }
    let top = if wrapped { r.view.top } else { top_rows(r) };
    Geom {
        area,
        gutter_w,
        lines,
        view_lines: vl,
        draw_lines: vl + r.view.bar_lines,
        view_w,
        extent,
        wrapped,
        rows,
        top,
    }
}

/// The painter's clip, read by setting a clip that changes nothing.
fn current_clip(p: &mut mdshared_ui::gfx::Painter) -> (i32, i32, i32, i32) {
    let old = p.clip(Rect::new(-1e7, -1e7, 2e7, 2e7));
    p.restore(old);
    old
}

fn intersect(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

fn fill_clipped(
    c: &mut Ctx,
    r: (i32, i32, i32, i32),
    clip: (i32, i32, i32, i32),
    col: Rgb,
    a: f32,
) {
    let (x0, y0, x1, y1) = (
        r.0.max(clip.0),
        r.1.max(clip.1),
        r.2.min(clip.2),
        r.3.min(clip.3),
    );
    if x0 < x1 && y0 < y1 {
        c.p.fill_dev(x0, y0, x1, y1, col, a);
    }
}

fn draw_banner(c: &mut Ctx, banner: Rect, text: &str) {
    let pal = *c.pal;
    c.p.fill(banner, pal.warn_bg);
    let px = c.p.px();
    c.p.fill(
        Rect::new(banner.x, banner.bottom() - px, banner.w, px),
        mix(pal.warn_bg, pal.warn, 0.3),
    );
    c.p.icon(glyph::WARN, 13.0, banner.x + 22.0, banner.cy(), pal.warn);
    c.p.text(
        Face::Ui,
        12.5,
        banner.x + 38.0,
        banner.cy(),
        text,
        pal.text,
        banner.w - 54.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_scrollbar_geometry() {
        let area = Rect::new(0.0, 0.0, 404.0, 300.0);
        assert!(hscrollbar(area, 300.0, 400.0, 0.0).is_none());
        let (track, thumb) = hscrollbar(area, 800.0, 400.0, 0.0).unwrap();
        assert_eq!(track.w, 400.0);
        assert_eq!(track.bottom(), 300.0);
        assert_eq!(thumb.w, 200.0);
        assert_eq!(thumb.x, track.x);
        let (_, end) = hscrollbar(area, 800.0, 400.0, 400.0).unwrap();
        assert_eq!(end.right(), track.right());
        let (_, tiny) = hscrollbar(area, 1e7, 400.0, 0.0).unwrap();
        assert_eq!(tiny.w, 28.0);
    }

    #[test]
    fn spans_hash_tells_colours_apart() {
        let a = [Span {
            start: 0,
            end: 3,
            color: [1, 2, 3],
        }];
        let b = [Span {
            start: 0,
            end: 3,
            color: [1, 2, 4],
        }];
        assert_eq!(spans_hash(None), 0);
        assert_eq!(spans_hash(Some(&[])), 0);
        assert_ne!(spans_hash(Some(&a)), 0);
        assert_ne!(spans_hash(Some(&a)), spans_hash(Some(&b)));
    }

    /// A long line drawn plain in the first frame and coloured a moment later (D-316) changes
    /// colour only: every glyph keeps its place, so nothing on screen moves when the colours come.
    #[test]
    fn colours_coming_late_move_no_glyph() {
        let mut text = String::new();
        let mut n = 0;
        while text.len() < 1500 {
            text.push_str(&format!(
                "var a{n}=function(b){{return \"s {n}\"+b}};/*c{n}*/ "
            ));
            n += 1;
        }
        let palette = [[200, 0, 0], [0, 120, 0], [0, 0, 200]];
        let brushes: Vec<(Range<usize>, Rgb)> = (0..text.len() / 7)
            .map(|i| (i * 7..i * 7 + 5, palette[i % 3]))
            .collect();
        let mut view = View::new();
        let glyphs = |layout: &Layout<Brush>| {
            let mut out = Vec::new();
            for line in layout.lines() {
                let metrics = line.metrics();
                let mut x = f64::from(metrics.inline_min_coord) + f64::from(metrics.offset);
                for item in line.items() {
                    if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                        // Parley sums f32 advances at brush boundaries. Use the same
                        // addition order for both layouts to compare the glyph geometry
                        // exactly even when the font has fractional advances.
                        for g in run.glyphs() {
                            out.push((
                                g.id,
                                (x + f64::from(g.x)).to_bits(),
                                (g.y + run.baseline()).to_bits(),
                                g.advance.to_bits(),
                            ));
                            x += f64::from(g.advance);
                        }
                    }
                }
            }
            out
        };
        let size = 14.0 * 0.9;
        let plain = view.build(&text, size, [20, 20, 20], &[]);
        let coloured = view.build(&text, size, [20, 20, 20], &brushes);
        let (a, b) = (glyphs(&plain), glyphs(&coloured));
        assert!(a.len() > 1000, "{}", a.len());
        assert_eq!(a, b);
        // Keep the exact shape checks above, and compare the positions the painter actually
        // uses. The f32 sums can differ by a fraction of a pixel across brush run boundaries.
        let positions = |layout: &Layout<Brush>| {
            let mut out = Vec::new();
            for line in layout.lines() {
                for item in line.items() {
                    if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                        out.extend(run.positioned_glyphs().map(|g| (g.x, g.y)));
                    }
                }
            }
            out
        };
        for (i, ((ax, ay), (bx, by))) in positions(&plain)
            .into_iter()
            .zip(positions(&coloured))
            .enumerate()
        {
            assert!(
                (ax - bx).abs() < 0.25 && ay == by,
                "glyph {i}: ({ax}, {ay}) vs ({bx}, {by})"
            );
        }
        assert_eq!(plain.width().to_bits(), coloured.width().to_bits());
    }

    #[test]
    fn a_chunk_reads_only_the_spans_over_it() {
        let span = |start, end| Span {
            start,
            end,
            color: [start as u8, 0, 0],
        };
        // A long line's spans, ten bytes each.
        let line: Vec<Span> = (0..10_000).map(|i| span(i * 10, i * 10 + 10)).collect();
        // The chunk of bytes 1,024 to 2,049 sees the span it starts inside, through the one it
        // ends inside, and no other.
        let got = chunk_spans(&line, 1024, 2049);
        assert_eq!((got[0].start, got.last().unwrap().end), (1020, 2050));
        assert_eq!(got.len(), 103);
        // A span that ends where the chunk starts, or starts where it ends, is not in it.
        assert_eq!(chunk_spans(&line, 1020, 1030), &line[102..103]);
        // The whole line sees every span; past the end, an empty chunk, none.
        assert_eq!(chunk_spans(&line, 0, 100_000).len(), 10_000);
        assert!(chunk_spans(&line, 100_000, 100_500).is_empty());
        assert!(chunk_spans(&line, 500, 500).is_empty());
        assert!(chunk_spans(&[], 0, 10).is_empty());
        // Every span the drawing would cut to the chunk and keep is there, and only those.
        for (from, to) in [(0, 7), (5, 5_000), (99_995, 100_010), (37, 38)] {
            let kept: Vec<Span> = line
                .iter()
                .filter(|s| (s.end as usize) > from && (s.start as usize) < to)
                .copied()
                .collect();
            assert_eq!(chunk_spans(&line, from, to), &kept[..], "{from}..{to}");
        }
    }

    #[test]
    fn an_empty_range_inside_a_span_returns_nothing() {
        let span = |start, end| Span {
            start,
            end,
            color: [start as u8, 0, 0],
        };
        // 505 sits inside the span over bytes 500..510: the empty range 505..505 there, or a
        // reversed one, reads no span at all, not the span it falls in.
        let line = [span(500, 510)];
        assert!(chunk_spans(&line, 505, 505).is_empty());
        assert!(chunk_spans(&line, 506, 505).is_empty());
    }

    #[test]
    fn a_chunk_over_multibyte_text_reads_the_spans_its_bytes_overlap() {
        let span = |start, end| Span {
            start,
            end,
            color: [start as u8, 0, 0],
        };
        // A line of Turkish: `İ` and `ğ` take two bytes, so a chunk's byte edges cut through
        // characters. Its spans are its words, each on character edges counted in bytes, and a
        // chunk takes exactly those its byte range overlaps.
        let text = "İstanbul'da gayet güzel bir gün, değil mi? ".repeat(40);
        let mut line = Vec::new();
        let mut word = 0;
        for (i, c) in text.char_indices() {
            if c == ' ' {
                if word < i {
                    line.push(span(word as u32, i as u32));
                }
                word = i + 1;
            }
        }
        if word < text.len() {
            line.push(span(word as u32, text.len() as u32));
        }
        assert!(!line.is_empty());
        assert!(
            line.iter().all(|s| {
                text.is_char_boundary(s.start as usize) && text.is_char_boundary(s.end as usize)
            }),
            "a word's span lies on character edges"
        );
        // One edge inside a character for sure, and steps that land mid character more often
        // than not; each range gets exactly the spans that overlap its bytes.
        let mid = (1_000..text.len())
            .find(|&i| !text.is_char_boundary(i))
            .expect("a byte inside a character past the thousandth");
        let mut ranges: Vec<(usize, usize)> = (0..text.len())
            .step_by(37)
            .map(|from| (from, (from + 1_024).min(text.len())))
            .collect();
        ranges.extend([(mid, text.len()), (0, mid + 1), (mid - 200, mid - 100)]);
        for (from, to) in ranges {
            let kept: Vec<Span> = line
                .iter()
                .filter(|s| (s.end as usize) > from && (s.start as usize) < to)
                .copied()
                .collect();
            assert_eq!(chunk_spans(&line, from, to), &kept[..], "{from}..{to}");
        }
    }
}
