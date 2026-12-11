//! The title row (logo, tabs, window buttons) and the command bar under it, drawn from scratch each
//! time their region is dirty, recording what the pointer can hit. Adapted from the viewer's
//! `bins/mdv-app/src/chrome.rs`; the bar has the editor's buttons.

use crate::ai::BarAction;
use crate::commands::{CommandId, hint, strings};
use crate::docs::Docs;
use crate::session::ThemeChoice;
use crate::ui::{BarField, BarItem, Drag, FindOpt, Hit, PaneFace, PopupKind, Ui};
use crate::view;
use mdedit_core::prefs::PreviewMode;
use mdshared_ui::anim::Animator;
use mdshared_ui::chrome::{
    BAR_H, DRAG_MIN, NATIVE_FRAME, NEW_TAB_W, TABS_LEFT, TITLE_H, TabState, WIN_BTN_W, WinButton,
    button_fill, draw_new_tab_button_animated, draw_tab_animated, draw_win_button_animated,
    tab_natural_width, tab_widths, win_button_rect,
};
use mdshared_ui::gfx::{Face, Painter, Rect, Rgb, mix};
pub use mdshared_ui::glyph;
use mdshared_ui::infobar::InfoBar;

/// The AI mark: a four-pointed star with a small one above it, as AI features are commonly
/// marked. Drawn as the shared icons are (`glyph`: strokes on a 16 by 16 grid), kept here until
/// mdview needs it too.
pub const SPARKLE: &str = "M6.5 4.5Q7 9 11.5 9.5Q7 10 6.5 14.5Q6 10 1.5 9.5Q6 9 6.5 4.5zM12.5 1.5Q12.7 3.3 14.5 3.5Q12.7 3.7 12.5 5.5Q12.3 3.7 10.5 3.5Q12.3 3.3 12.5 1.5z";
/// The arrow of a button that opens a menu (the Preview button's).
pub const CHEVRON: &str = "M4.5 6.5L8 10l3.5-3.5";
/// A choice of a set, chosen and not: a ring with a dot, and the ring alone.
pub const RADIO_ON: &str =
    "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM6.6 8a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0z";
pub const RADIO_OFF: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0z";
use mdshared_ui::textfield::{FieldColors, TextField};
use mdshared_ui::theme::Palette;

pub const FIND_W: f32 = 260.0;

/// Shared by every drawing function: the painter, colours, and where hits are recorded.
pub struct Ctx<'a, 'b> {
    pub p: &'a mut Painter<'b>,
    pub pal: &'a Palette,
    pub hits: &'a mut Vec<(Hit, Rect)>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

impl Ctx<'_, '_> {
    pub fn hit(&mut self, hit: Hit, r: Rect) {
        self.hits.push((hit, r));
    }

    /// The fill behind a button: pressed, hovered, toggled on, or none.
    pub fn fill_for(&self, hit: Hit, on: bool, open: bool) -> Option<Rgb> {
        button_fill(
            self.pal,
            self.hover == Some(hit),
            self.pressed == Some(hit),
            on,
            open,
        )
    }
}

/// The mark's shapes on the icon's 256-unit canvas, as in `assets/mdedit.svg`: an "M" and a
/// pencil (eraser, then body and point).
const MARK_M: [(f32, f32); 12] = [
    (38.26, 174.08),
    (38.26, 81.92),
    (65.14, 81.92),
    (92.02, 116.48),
    (118.90, 81.92),
    (145.78, 81.92),
    (145.78, 174.08),
    (118.90, 174.08),
    (118.90, 122.24),
    (92.02, 156.80),
    (65.14, 122.24),
    (65.14, 174.08),
];
const MARK_ERASER: [(f32, f32); 4] = [
    (194.01, 82.70),
    (217.74, 95.32),
    (212.33, 105.49),
    (188.60, 92.87),
];
const MARK_PENCIL: [(f32, f32); 5] = [
    (186.34, 97.11),
    (210.08, 109.73),
    (187.99, 151.26),
    (164.41, 166.99),
    (164.26, 138.64),
];
const TILE: Rgb = [0x1d, 0x7d, 0x6b];

/// The app logo, the same drawing as the icon file: a green tile with a lighter top half and the
/// white mark. `r` is the tile.
pub fn logo(p: &mut Painter, r: Rect) {
    // The icon's tile is 240 of its 256 units wide, with corners of 52.
    let radius = r.w * 52.0 / 240.0;
    p.rbox(r, radius, TILE);
    p.rbox_a(
        Rect::new(r.x, r.y, r.w, r.h / 2.0),
        radius,
        [255, 255, 255],
        0.08,
    );
    let place =
        |&(x, y): &(f32, f32)| (r.x + (x - 8.0) / 240.0 * r.w, r.y + (y - 8.0) / 240.0 * r.h);
    let white = [255, 255, 255];
    for shape in [&MARK_M[..], &MARK_ERASER[..], &MARK_PENCIL[..]] {
        p.polygon(&shape.iter().map(place).collect::<Vec<_>>(), white);
    }
}

/// What the command bar shows at a given width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarPlan {
    pub labels: bool,
    pub find_w: f32,
    /// The Files and Notes toggles, the Preview slot and AI edit.
    pub panes: bool,
    /// Reload and Recent.
    pub recent: bool,
    pub count: bool,
}

/// Label widths that decide the bar's fit, in logical px.
#[derive(Clone, Copy, Debug, Default)]
pub struct BarText {
    pub open: f32,
    pub recent: f32,
    pub files: f32,
    pub library: f32,
    pub preview: f32,
    /// "AI edit", 0 while the AI is off (no button then, and no room kept for it).
    pub ai: f32,
    pub theme: f32,
    /// The match counter, 0 when empty.
    pub count: f32,
}

const ICON_BTN: f32 = 36.0;
const GAP: f32 = 2.0;
const SEP: f32 = 13.0;
const MARGIN: f32 = 8.0;
/// The Preview button's arrow, joined to its right.
const CHEVRON_W: f32 = 20.0;

fn labelled(label: f32, on: bool) -> f32 {
    if on { 44.0 + label } else { ICON_BTN }
}

/// The width a plan needs.
fn plan_width(plan: &BarPlan, t: &BarText) -> f32 {
    let l = plan.labels;
    let mut w = 2.0 * MARGIN;
    // New, Open, Save: New and Save are icons at every width, as Reload is.
    w += ICON_BTN + GAP + labelled(t.open, l) + GAP + ICON_BTN + GAP;
    if plan.recent {
        w += ICON_BTN + GAP + labelled(t.recent, l) + GAP;
    }
    if plan.panes {
        w += SEP + labelled(t.files, l) + GAP + labelled(t.library, l) + GAP;
        // Kept free when the button is hidden, so the find box does not move between tabs.
        w += SEP + labelled(t.preview, l) + CHEVRON_W + GAP;
        if t.ai > 0.0 {
            w += labelled(t.ai, l) + GAP;
        }
    }
    // Right group: more, theme, separator, next, previous, find box, counter.
    w += ICON_BTN + GAP + labelled(t.theme, l) + SEP + 2.0 * (ICON_BTN + GAP) + plan.find_w;
    if plan.count && t.count > 0.0 {
        w += t.count + 12.0;
    }
    w + 16.0
}

/// Drops labels first, then narrows the find box, then hides the Files group (Files, Notes,
/// Preview, AI edit) and Reload/Recent (all of which stay in the menus and on the keyboard), so
/// nothing overlaps. New, Open and Save stay at every width.
pub fn bar_plan(avail: f32, t: &BarText) -> BarPlan {
    let full = BarPlan {
        labels: true,
        find_w: FIND_W,
        panes: true,
        recent: true,
        count: true,
    };
    let steps = [
        full,
        BarPlan {
            labels: false,
            ..full
        },
        BarPlan {
            labels: false,
            find_w: 200.0,
            ..full
        },
        BarPlan {
            labels: false,
            find_w: 180.0,
            panes: false,
            ..full
        },
        BarPlan {
            labels: false,
            find_w: 160.0,
            panes: false,
            recent: false,
            ..full
        },
    ];
    for plan in steps {
        if plan_width(&plan, t) <= avail {
            return plan;
        }
    }
    let mut last = BarPlan {
        labels: false,
        find_w: 0.0,
        panes: false,
        recent: false,
        count: false,
    };
    last.find_w = (avail - plan_width(&last, t)).clamp(96.0, 160.0);
    last
}

/// Whether the Files or the Notes button is lit: each for the face it shows, not for the pane,
/// since the function list and the library stand in the same pane and have their own buttons.
pub fn pane_button_on(ui: &Ui, item: BarItem) -> bool {
    let face = match item {
        BarItem::Files => PaneFace::Files,
        BarItem::Library => PaneFace::Notes,
        _ => return false,
    };
    ui.panes.files && ui.pane_face() == face
}

fn theme_glyph(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::System => glyph::SYSTEM,
        ThemeChoice::Light => glyph::SUN,
        ThemeChoice::Dark => glyph::MOON,
    }
}

pub fn theme_label(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::System => "System",
        ThemeChoice::Light => "Light",
        ThemeChoice::Dark => "Dark",
    }
}

/// What a tooltip's text is cut at: the label before it, the command's shortcut after it, which
/// the window draws as a key apart from the label (`Bubble::tip_shortcut`). A tooltip without
/// a shortcut has no mark and is only the label.
pub const TIP_KEY: char = '\t';

/// The tooltip for a chrome hit, if it has one.
pub fn tooltip(hit: Hit, docs: &Docs, maximized: bool) -> Option<String> {
    let with = |text: &str, id: CommandId| {
        let k = hint(id);
        if k.is_empty() {
            text.to_string()
        } else {
            format!("{text}{TIP_KEY}{k}")
        }
    };
    Some(match hit {
        // The chevron needs no tooltip: it is self-evident and the bubble covers the text.
        Hit::FoldBox(line) => {
            let folded = docs.active_ready()?.view.folds.headed(line).is_some();
            with(
                if folded {
                    "Open the block"
                } else {
                    "Fold the block"
                },
                CommandId::ToggleFold,
            )
        }
        Hit::CopyChange { other, .. } => {
            if other {
                "Copy this change into the other pane".into()
            } else {
                "Copy this change to the other pane".into()
            }
        }
        Hit::Tab(i) => {
            let doc = docs.tabs.get(i)?;
            doc.path
                .as_ref()
                .map_or_else(|| doc.name(), |p| p.display().to_string())
        }
        Hit::TabClose(i) if docs.tabs.get(i).is_some_and(|d| d.pinned) => "Unpin tab".into(),
        Hit::TabClose(_) => with("Close tab", CommandId::CloseTab),
        Hit::NewTab => with("New file", CommandId::NewFile),
        Hit::WinMin => "Minimize".into(),
        Hit::WinMax if maximized => "Restore down".into(),
        Hit::WinMax => "Maximize".into(),
        Hit::WinClose => "Close".into(),
        Hit::Bar(b) => match b {
            BarItem::New => with("New file", CommandId::NewFile),
            BarItem::Open => with("Open files", CommandId::OpenFiles),
            BarItem::Save => with("Save", CommandId::Save),
            BarItem::Reload => with("Reload", CommandId::Reload),
            BarItem::Recent => "Recent files".into(),
            BarItem::Files => with("Files pane", CommandId::ToggleFiles),
            BarItem::Library => with("Notes library", CommandId::ToggleLibraryPane),
            BarItem::Preview => {
                let on = preview_button(docs) == Some(true);
                match (button_mode(docs), on) {
                    (PreviewMode::Window, true) => "Close the preview".into(),
                    (PreviewMode::Window, false) => {
                        with("Preview in this window", CommandId::PreviewPane)
                    }
                    (PreviewMode::Viewer, true) => {
                        with("Stop the preview in mdview", CommandId::PreviewInViewer)
                    }
                    (PreviewMode::Viewer, false) => {
                        with("Preview in mdview", CommandId::PreviewInViewer)
                    }
                    (PreviewMode::SideBySide, true) => "Stop side by side".into(),
                    (PreviewMode::SideBySide, false) => "Preview side by side".into(),
                }
            }
            BarItem::PreviewMenu => "Preview modes".into(),
            BarItem::AiEdit => AI_EDIT.into(),
            BarItem::FindPrev => with("Previous match", CommandId::FindPrevious),
            BarItem::FindNext => with("Next match", CommandId::FindNext),
            BarItem::Theme => format!("Theme: {} (click to change)", theme_label(docs.theme)),
            BarItem::More => "More".into(),
        },
        Hit::Format(id) => crate::format_bar::tooltip(id),
        Hit::FormatMore => "More Markdown".into(),
        Hit::FindClear => "Clear search (Escape)".into(),
        Hit::FindOpt(FindOpt::Case) => "Match case".into(),
        Hit::FindOpt(FindOpt::Word) => "Whole word".into(),
        Hit::FindOpt(FindOpt::Regex) => "Regular expression".into(),
        Hit::ReplaceOne => "Replace this match and go to the next (Enter)".into(),
        Hit::ReplaceAll => with("Replace every match", CommandId::ReplaceAll),
        Hit::ReplaceClose => "Close (Escape)".into(),
        Hit::InSelection => "Replace only in the selection from when this opened".into(),
        Hit::StatusEol => "Line endings (click to change)".into(),
        Hit::StatusEncoding => "Encoding (click to change)".into(),
        Hit::StatusIndent => crate::status::indent_tip(docs)?,
        Hit::StatusNoCopy => strings::NO_CRASH_COPY_TIP.into(),
        Hit::StatusLanguage => "Language (click to change)".into(),
        Hit::FilesFolder => with("Open folder", CommandId::OpenFolder),
        Hit::LibraryAdd => "Add to the notes library".into(),
        Hit::LibrarySort => "Sort the notes".into(),
        Hit::PaneFace(PaneFace::Files) => with("Files pane", CommandId::ToggleFiles),
        Hit::PaneFace(PaneFace::Functions) => with("Function list", CommandId::ToggleOutline),
        Hit::PaneFace(PaneFace::Notes) => with("Notes library", CommandId::ToggleLibraryPane),
        _ => return None,
    })
}

// ---- title row -------------------------------------------------------------------------------

/// Where the maximize button is for the snap-layouts flyout (`mdshared_ui::snap`), in logical px
/// from the window's client origin, or `None` when the flyout must not answer: something covers
/// the title row (`covered`: a dialog, the palette, the settings form). `title` is the title
/// row's rectangle in content coordinates and `margin` the client-drawn shadow margin around the
/// content (0 on Windows). Unless the window is maximized the rectangle starts below the top
/// resize band, so that band keeps resizing and its cursor keeps showing.
pub fn snap_button_rect(title: Rect, margin: f32, maximized: bool, covered: bool) -> Option<Rect> {
    if covered || title.w <= 0.0 {
        return None;
    }
    let b = win_button_rect(title.right(), 1);
    let (x, mut y) = (b.x + margin, b.y + margin);
    let mut h = b.h;
    if !maximized {
        let top = margin + mdshared_ui::window::EDGE;
        if y < top {
            h -= top - y;
            y = top;
        }
    }
    (h > 0.0 && b.x >= 0.0).then(|| Rect::new(x, y, b.w, h))
}

/// Draws the title row into `r` (the full window width, `TITLE_H` tall).
pub fn draw_title(
    c: &mut Ctx,
    docs: &Docs,
    ui: &Ui,
    r: Rect,
    maximized: bool,
    anim: &mut Animator,
) {
    let pal = *c.pal;
    c.p.fill(r, pal.title);
    c.hit(Hit::TitleDrag, r);
    // macOS draws its own three buttons at the left of this row (`NATIVE_FRAME`).
    if !NATIVE_FRAME {
        logo(c.p, Rect::new(14.0, 9.0, 22.0, 22.0));
    }

    // Window buttons, right to left.
    let mut right = r.right();
    let buttons = [
        (Hit::WinClose, WinButton::Close),
        (Hit::WinMax, WinButton::Max),
        (Hit::WinMin, WinButton::Min),
    ];
    let buttons = if NATIVE_FRAME {
        &buttons[..0]
    } else {
        &buttons[..]
    };
    for &(hit, kind) in buttons {
        let b = win_button_rect(right, 0);
        right -= WIN_BTN_W;
        // The hover fill fades by `document::HOVER` (D4, shared's `t == 0` fix in the pin).
        draw_win_button_animated(
            c.p,
            &pal,
            anim,
            ("win", hit),
            kind,
            b,
            maximized,
            c.hover == Some(hit),
            c.pressed == Some(hit),
        );
        c.hit(hit, b);
    }

    // Tabs.
    let labels = docs.labels();
    let (avail, widths) = tab_layout(c.p, &labels, right);
    let active = docs.active();
    let mut x = TABS_LEFT;
    // Tabs that still do not fit at the floor width are cut off rather than drawn over the buttons.
    let clip =
        c.p.clip(Rect::new(0.0, 0.0, TABS_LEFT + avail + 8.0, TITLE_H));
    let is_hot = |hover: Option<Hit>, i: usize| matches!(hover, Some(Hit::Tab(j) | Hit::TabClose(j)) if j == i);
    for (i, label) in labels.iter().enumerate() {
        let w = widths[i];
        let state = TabState {
            active: active == Some(i),
            hovered: is_hot(c.hover, i),
            dragging: matches!(
                ui.drag,
                Some(Drag::Tab { index, moving: true, .. }) if index == i
            ),
            missing: docs.tabs[i].missing,
            next_quiet: i + 1 < labels.len() && active != Some(i + 1) && !is_hot(c.hover, i + 1),
            close_hovered: c.hover == Some(Hit::TabClose(i)),
            close_pressed: c.pressed == Some(Hit::TabClose(i)),
            pinned: docs.tabs[i].pinned,
        };
        let drawn = if state.active {
            // Shared already paints the active tab plain, but its animated entry point still
            // starts an invisible hover timer. Keep the close button's instant hover and hits.
            mdshared_ui::chrome::draw_tab(c.p, &pal, x, w, r.w, label, &state)
        } else {
            // Named by its document, not its place: a tab that moves keeps its fade.
            draw_tab_animated(
                c.p,
                &pal,
                anim,
                ("tab", docs.tabs[i].id),
                x,
                w,
                r.w,
                label,
                &state,
            )
        };
        c.hit(Hit::Tab(i), drawn.tab);
        // The tab in the second pane of a split view: a short line under its name.
        // When both panes show this tab the line runs the whole width of the tab.
        let both = docs.same_file && docs.active() == Some(i);
        if docs.other() == Some(i) || both {
            let t = drawn.tab;
            let inset = if both { 4.0 } else { 12.0 };
            c.p.fill(
                Rect::new(
                    t.x + inset,
                    t.bottom() - 4.0,
                    (t.w - 2.0 * inset).max(0.0),
                    2.0,
                ),
                pal.muted,
            );
        }
        if let Some(b) = drawn.close {
            c.hit(Hit::TabClose(i), b);
        }
        x += w;
    }
    c.p.restore(clip);
    let b = draw_new_tab_button_animated(
        c.p,
        &pal,
        anim,
        ("new-tab",),
        x,
        avail,
        c.hover == Some(Hit::NewTab),
        c.pressed == Some(Hit::NewTab),
    );
    c.hit(Hit::NewTab, b);
}

/// The room the tabs have between the logo and the window buttons whose left edge is `right`,
/// and each tab's width: the title row's layout, as `draw_title` draws it.
fn tab_layout(p: &mut Painter, labels: &[String], right: f32) -> (f32, Vec<f32>) {
    let avail = (right - DRAG_MIN - NEW_TAB_W - TABS_LEFT).max(0.0);
    let natural: Vec<f32> = labels.iter().map(|l| tab_natural_width(p, l)).collect();
    (avail, tab_widths(&natural, avail))
}

/// Tab `i`'s rectangle in the title row `r`, from the row's layout: where `draw_title` draws it
/// and lays its hit, whether a frame has drawn it yet or not (a tab opened since the last frame).
pub fn tab_rect(p: &mut Painter, docs: &Docs, r: Rect, i: usize) -> Option<Rect> {
    let buttons = if NATIVE_FRAME { 0.0 } else { 3.0 };
    let labels = docs.labels();
    let (_, widths) = tab_layout(p, &labels, r.right() - buttons * WIN_BTN_W);
    let x = TABS_LEFT + widths.get(..i)?.iter().sum::<f32>();
    // The toolkit's `draw_tab` returns this rectangle as the tab's.
    Some(Rect::new(x, 6.0, *widths.get(i)?, TITLE_H - 6.0))
}

// ---- command bar -----------------------------------------------------------------------------

/// The counter beside the find box for the active document, and whether it says "No matches".
pub fn find_label(docs: &Docs) -> (String, bool) {
    match docs.active_ready() {
        Some(r) => (
            r.find_label(),
            !r.find.text.is_empty() && !r.find.searching && r.match_window().is_empty(),
        ),
        None => (String::new(), false),
    }
}

/// The bar's Preview button: hidden (None) unless a preview is offered and the active document
/// can be previewed (as the arrow and the tab menu list it), or the pane is open so that it can be
/// closed; pressed (true) while a click on it would close or stop the preview of its mode, so
/// that what it shows, its tooltip and its click agree in every mode.
pub fn preview_button(docs: &Docs) -> Option<bool> {
    if !docs.pane && !docs.viewer {
        return None;
    }
    let doc = docs.active_doc()?;
    let linked = docs.links.contains(doc.id);
    if !(previewable(docs) || docs.pane_open) {
        return None;
    }
    Some(match button_mode(docs) {
        PreviewMode::Window => docs.pane_open,
        // A click stops any preview in mdview, side by side or not (`App::preview`).
        PreviewMode::Viewer => linked,
        // A click gives the arrangement up while there is one; otherwise it makes one.
        PreviewMode::SideBySide => linked && docs.links.side_by_side,
    })
}

/// Whether the active document is one the preview is offered for: a Markdown file, a document
/// that has no file yet (no name to tell its kind by), or one that is previewed in mdview now
/// (so that it can be stopped). The commands work for any document from the shortcut and the
/// palette; the menus and the button offer them for these.
pub fn previewable(docs: &Docs) -> bool {
    docs.active_doc()
        .is_some_and(|d| d.is_markdown() || d.path.is_none() || docs.links.contains(d.id))
}

/// What the Preview button opens for the active document: [`preview_mode`], or the pane for a
/// document the preview is not offered for (shown only while the pane is open, the button
/// then closes it, as it did before it had modes).
pub fn button_mode(docs: &Docs) -> PreviewMode {
    if previewable(docs) {
        preview_mode(docs)
    } else {
        PreviewMode::Window
    }
}

/// The mode the Preview button opens: the preferences' choice, or the other way when that one
/// cannot be had (no mdview found, or no pane in this build).
pub fn preview_mode(docs: &Docs) -> PreviewMode {
    match docs.prefs.preview_mode {
        PreviewMode::Viewer | PreviewMode::SideBySide if !docs.viewer => PreviewMode::Window,
        PreviewMode::Window if !docs.pane && docs.viewer => PreviewMode::Viewer,
        m => m,
    }
}

/// The label of the bar's AI button.
pub const AI_EDIT: &str = "AI edit";

/// The measured text widths the bar's fit depends on.
fn bar_text(p: &mut Painter, docs: &Docs, choice: ThemeChoice) -> BarText {
    let (count, _) = find_label(docs);
    BarText {
        open: p.measure(Face::Ui, 13.0, "Open"),
        recent: p.measure(Face::Ui, 13.0, "Recent"),
        files: p.measure(Face::Ui, 13.0, "Files"),
        library: p.measure(Face::Ui, 13.0, "Notes"),
        preview: p.measure(Face::Ui, 13.0, "Preview"),
        ai: if docs.prefs.ai_connection == mdedit_core::ai::Connection::Off {
            0.0
        } else {
            p.measure(Face::Ui, 13.0, AI_EDIT)
        },
        theme: p.measure(Face::Ui, 13.0, theme_label(choice)),
        count: if count.is_empty() {
            0.0
        } else {
            p.measure(Face::Ui, 12.5, &count)
        },
    }
}

/// Where the find box's text goes inside its frame, and the clear button if the field has text.
pub fn find_parts(frame: Rect, has_text: bool) -> (Rect, Option<Rect>) {
    let clear =
        has_text.then(|| Rect::new(frame.right() - 30.0, frame.y + 4.0, 24.0, frame.h - 8.0));
    let right = if has_text {
        frame.right() - 32.0
    } else {
        frame.right() - 10.0
    };
    (
        Rect::new(
            frame.x + 32.0,
            frame.y + 1.0,
            (right - frame.x - 32.0).max(0.0),
            frame.h - 2.0,
        ),
        clear,
    )
}

/// Where the text of one of the bar's boxes goes inside its frame, and the clear button if it
/// has one.
pub fn field_parts(which: BarField, frame: Rect, has_text: bool) -> (Rect, Option<Rect>) {
    match which {
        BarField::Find => find_parts(frame, has_text),
        // The replacement's box has the find box's left inset (its icon is in the same place) and
        // no clear button.
        BarField::Replace => (find_parts(frame, false).0, None),
        BarField::Library => (crate::library_pane::field_area(frame), None),
        BarField::Goto
        | BarField::ResultsReplace
        | BarField::ResultsFolder
        | BarField::ResultsKinds => (
            Rect::new(
                frame.x + 10.0,
                frame.y + 1.0,
                (frame.w - 20.0).max(0.0),
                frame.h - 2.0,
            ),
            None,
        ),
    }
}

/// The find box's frame in a bar `bar` wide, on the row at `y`: from the right, the menu button,
/// the theme button, a rule, the two arrows, then the box. The replace strip's box is this same
/// rectangle (same x and width), so the two cannot drift apart.
pub fn find_frame(bar: Rect, t: &BarText, plan: &BarPlan, y: f32) -> Rect {
    let x = bar.right()
        - MARGIN
        - ICON_BTN
        - (GAP + labelled(t.theme, plan.labels))
        - SEP
        - 2.0 * (ICON_BTN + GAP)
        - (plan.find_w + 4.0);
    Rect::new(x, y, plan.find_w, 32.0)
}

/// Where the replace strip puts its parts, all from the find row's own geometry: the replacement's
/// box is the find box's frame moved down a row; the option toggles stay to its left; Replace,
/// Replace all and Close sit to its right, in the room the find row's arrows, theme button and
/// menu button take, Close under the menu button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplaceLayout {
    pub frame: Rect,
    pub close: Rect,
    pub all: Rect,
    pub one: Rect,
    /// Whether the option toggles fit to the left of the box.
    pub toggles: bool,
}

/// `one_text` and `all_text` are the two buttons' label widths; a button is its label plus
/// padding, the padding shrinking (to 12 px, then the label's own width scaled) when the room to
/// the right of the box is short, as the narrow bar's does.
pub fn replace_layout(
    strip: Rect,
    t: &BarText,
    plan: &BarPlan,
    one_text: f32,
    all_text: f32,
    scoped: bool,
) -> ReplaceLayout {
    let y = strip.y;
    let frame = find_frame(strip, t, plan, y);
    let close = Rect::new(strip.right() - MARGIN - ICON_BTN, y, ICON_BTN, 32.0);
    let right = close.x - 8.0;
    let room = (right - (frame.right() + 8.0) - 6.0).max(40.0);
    let pad = [26.0, 20.0, 16.0, 12.0]
        .into_iter()
        .find(|pad| one_text + all_text + 2.0 * pad <= room)
        .unwrap_or(12.0);
    let scale = ((one_text + all_text + 2.0 * pad) / room).max(1.0);
    let one_w = ((one_text + pad) / scale).round();
    let all_w = ((all_text + pad) / scale).round();
    let all = Rect::new(right - all_w, y, all_w, 32.0);
    let one = Rect::new(all.x - 6.0 - one_w, y, one_w, 32.0);
    let n = 3.0 + f32::from(u8::from(scoped));
    let toggles = frame.x - 8.0 - n * (TOGGLE_W + GAP) >= strip.x + MARGIN;
    ReplaceLayout {
        frame,
        close,
        all,
        one,
        toggles,
    }
}

const TOGGLE_W: f32 = 32.0;

/// Draws the replace strip into `r`: the replacement's box exactly under the find box, the search
/// options to its left, Replace, Replace all and Close to its right (see [`replace_layout`]).
pub fn draw_replace_strip(c: &mut Ctx, docs: &Docs, ui: &mut Ui, r: Rect, choice: ThemeChoice) {
    let pal = *c.pal;
    c.p.fill(r, pal.bar);
    let y = r.y;
    let has_matches = docs
        .active_ready()
        .is_some_and(|r| !r.match_window().is_empty() && !r.find.searching);
    let text = |c: &mut Ctx, label: &str| c.p.measure(Face::Ui, 13.0, label).round();
    let (one_t, all_t) = (text(c, strings::REPLACE_ONE), text(c, strings::REPLACE_ALL));
    let scope = docs
        .active_ready()
        .filter(|r| r.view.replace_scope.is_some());
    let t = bar_text(c.p, docs, choice);
    let plan = bar_plan(r.w, &t);
    let lay = replace_layout(r, &t, &plan, one_t, all_t, scope.is_some());

    let close = lay.close;
    if let Some(f) = c.fill_for(Hit::ReplaceClose, false, false) {
        c.p.rbox(close, 6.0, f);
    }
    c.p.icon(glyph::CLOSE, 10.0, close.cx(), close.cy(), pal.muted);
    c.hit(Hit::ReplaceClose, close);

    for (hit, label, b) in [
        (Hit::ReplaceAll, strings::REPLACE_ALL, lay.all),
        (Hit::ReplaceOne, strings::REPLACE_ONE, lay.one),
    ] {
        let fill = c
            .fill_for(hit, false, false)
            .filter(|_| has_matches)
            .map_or(pal.field, |f| mix(pal.field, f, 0.6));
        c.p.frame(b, 6.0, fill, pal.line);
        let color = if has_matches { pal.text } else { pal.faint };
        c.p.text_center(Face::Ui, 13.0, b, label, color);
        if has_matches {
            c.hit(hit, b);
        }
    }

    let frame = lay.frame;
    let focused = ui.find_focused && ui.field == BarField::Replace;
    draw_field(
        c,
        &mut ui.replace,
        focused,
        ui.caret_on,
        frame,
        BarField::Replace,
        false,
    );
    if !lay.toggles {
        return;
    }
    let mut x = frame.x - 8.0;
    for (opt, label) in [
        (FindOpt::Regex, glyph::REGEX),
        (FindOpt::Word, glyph::WORD),
        (FindOpt::Case, glyph::CASE),
    ] {
        x -= TOGGLE_W;
        let b = Rect::new(x, y, TOGGLE_W, 32.0);
        let on = ui.option(opt);
        let hit = Hit::FindOpt(opt);
        if let Some(f) = c.fill_for(hit, on, false) {
            c.p.rbox(b, 6.0, f);
        }
        let color = if on { pal.accent } else { pal.muted };
        c.p.icon(label, 16.0, b.cx(), b.cy(), color);
        c.hit(hit, b);
        x -= GAP;
    }
    // The selection kept from when the strip opened: Replace stays inside it while this is on.
    if let Some(r) = scope {
        x -= TOGGLE_W;
        let b = Rect::new(x, y, TOGGLE_W, 32.0);
        let on = r.view.scope_on;
        if let Some(f) = c.fill_for(Hit::InSelection, on, false) {
            c.p.rbox(b, 6.0, f);
        }
        let color = if on { pal.accent } else { pal.muted };
        c.p.icon(glyph::SELECT_ALL, 16.0, b.cx(), b.cy(), color);
        c.hit(Hit::InSelection, b);
    }
}

/// Draws the command bar into `r`.
/// The bar under the command bar that offers a newer version, shows its download, and says
/// when it is in place.
pub fn draw_update_bar(c: &mut Ctx, docs: &Docs, bar: Rect, t: f32) {
    use mdshared_ui::notice::{self, UpdateBarState};
    let Some(stage) = docs.updates.bar() else {
        return;
    };
    let state = UpdateBarState {
        go_hovered: c.hover == Some(Hit::UpdateGo),
        go_pressed: c.pressed == Some(Hit::UpdateGo),
        close_hovered: c.hover == Some(Hit::UpdateClose),
        restart: docs.updates.relaunch_target().is_some(),
        restart_hovered: c.hover == Some(Hit::UpdateRestart),
        restart_pressed: c.pressed == Some(Hit::UpdateRestart),
    };
    // It slides down into its strip as it shows (`notice::draw_sliding`).
    let pal = *c.pal;
    let Some(hits) = notice::draw_sliding(c.p, bar, t, |p, moved| {
        notice::draw_update_bar(p, &pal, moved, &crate::updater::APP, stage, state)
    }) else {
        return;
    };
    if let Some(r) = hits.go {
        banner_hit(c, bar, t, Hit::UpdateGo, r);
    }
    if let Some(r) = hits.restart {
        banner_hit(c, bar, t, Hit::UpdateRestart, r);
    }
    if let Some(r) = hits.close {
        banner_hit(c, bar, t, Hit::UpdateClose, r);
    }
}

/// The bar under the command bar that offers the report of last time's crash.
pub fn draw_crash_bar(c: &mut Ctx, bar: Rect, t: f32) {
    use mdshared_ui::notice::{self, CrashBarState};
    let state = CrashBarState {
        open_hovered: c.hover == Some(Hit::CrashOpen),
        open_pressed: c.pressed == Some(Hit::CrashOpen),
        copy_hovered: c.hover == Some(Hit::CrashCopy),
        copy_pressed: c.pressed == Some(Hit::CrashCopy),
        close_hovered: c.hover == Some(Hit::CrashClose),
    };
    let pal = *c.pal;
    let Some(hits) = notice::draw_sliding(c.p, bar, t, |p, moved| {
        notice::draw_crash_bar(p, &pal, moved, "mdedit", state)
    }) else {
        return;
    };
    for (hit, r) in [
        (Hit::CrashOpen, hits.open),
        (Hit::CrashCopy, hits.copy),
        (Hit::CrashClose, hits.close),
    ] {
        if let Some(r) = r {
            banner_hit(c, bar, t, hit, r);
        }
    }
}

/// What the stale bar says about `n` tabs not opened in the last `days` days of use (the shared
/// `stale::label` knows the default week only).
pub fn stale_label(n: usize, days: u32) -> String {
    let tabs = if n == 1 {
        "1 tab has".to_string()
    } else {
        format!("{n} tabs have")
    };
    let span = if days == 1 {
        "on the last day".to_string()
    } else {
        format!("in the last {days} days")
    };
    format!("{tabs} not been opened {span} you used mdedit.")
}

/// The bar under the command bar that offers to close the tabs not opened in the last `days`
/// days of use.
pub fn draw_stale_bar(c: &mut Ctx, bar: Rect, count: usize, days: u32, t: f32) {
    use mdshared_ui::notice::{self, OfferBarState};
    use mdshared_ui::stale;
    let state = OfferBarState {
        yes_hovered: c.hover == Some(Hit::StaleClose),
        yes_pressed: c.pressed == Some(Hit::StaleClose),
        no_hovered: c.hover == Some(Hit::StaleKeep),
        no_pressed: c.pressed == Some(Hit::StaleKeep),
        close_hovered: c.hover == Some(Hit::StaleDismiss),
    };
    let text = stale_label(count, days);
    let pal = *c.pal;
    let Some(hits) = notice::draw_sliding(c.p, bar, t, |p, moved| {
        notice::draw_offer_bar(
            p,
            &pal,
            moved,
            glyph::RECENT,
            &text,
            stale::CLOSE_THEM,
            stale::KEEP,
            state,
        )
    }) else {
        return;
    };
    for (hit, r) in [
        (Hit::StaleClose, hits.yes),
        (Hit::StaleKeep, hits.no),
        (Hit::StaleDismiss, hits.close),
    ] {
        if let Some(r) = r {
            banner_hit(c, bar, t, hit, r);
        }
    }
}

/// The bar under the command bar that offers a `.md` name to a file whose text the AI made
/// Markdown: `name` is the file's name now, `to` the one offered.
pub fn draw_rename_bar(c: &mut Ctx, bar: Rect, name: &str, to: &str, t: f32) {
    use mdshared_ui::notice::{self, OfferBarState};
    let state = OfferBarState {
        yes_hovered: c.hover == Some(Hit::RenameGo),
        yes_pressed: c.pressed == Some(Hit::RenameGo),
        no_hovered: c.hover == Some(Hit::RenameKeep),
        no_pressed: c.pressed == Some(Hit::RenameKeep),
        close_hovered: c.hover == Some(Hit::RenameDismiss),
    };
    let text = format!("{name} is Markdown now. Rename it to {to}?");
    let pal = *c.pal;
    let Some(hits) = notice::draw_sliding(c.p, bar, t, |p, moved| {
        notice::draw_offer_bar(p, &pal, moved, glyph::DOC, &text, "Rename", "Keep", state)
    }) else {
        return;
    };
    for (hit, r) in [
        (Hit::RenameGo, hits.yes),
        (Hit::RenameKeep, hits.no),
        (Hit::RenameDismiss, hits.close),
    ] {
        if let Some(r) = r {
            banner_hit(c, bar, t, hit, r);
        }
    }
}

/// Shared returns moved targets. Hidden parts must not steal clicks from what is above them.
fn banner_hit(c: &mut Ctx, bar: Rect, t: f32, hit: Hit, r: Rect) {
    if t >= 1.0 {
        c.hit(hit, r);
        return;
    }
    let y = r.y.max(bar.y);
    let end = r.bottom().min(bar.y + crate::motion::banner_height(t));
    if end > y {
        c.hit(hit, Rect::new(r.x, y, r.w, end - y));
    }
}

/// The id of the AI bar's one action in its `InfoBar`.
const AI_ACTION: u32 = 1;

/// The AI bar as the toolkit's `InfoBar`, `card_w` wide: its text is the one-line title, its
/// action sits on the title row beside the close button, and its severity picks the glyph and the
/// colours. The text is cut to the room it has, so the bar keeps the one line and the height
/// [`view::AI_CARD_H`] that the layout reserves for it.
pub(crate) fn ai_infobar(p: &mut Painter, ai: &crate::ai::Bar, card_w: f32) -> InfoBar {
    use mdshared_ui::infobar::{CLOSE_SIZE, GAP, ICON, PAD};
    let narrow = card_w + 2.0 * view::AI_CARD_INSET < view::AI_NARROW_W;
    let mut room = card_w - 2.0 * PAD - ICON - GAP - (CLOSE_SIZE + 4.0);
    let label = ai.action.map(BarAction::label);
    if let Some(label) = label.filter(|_| !narrow) {
        room -= mdshared_ui::notice::bar_button_w(p, label) + GAP;
    }
    // Under half a pixel of slack: the bar goes inline only when the title fits whole.
    let title = p.elide(Face::Semibold, 13.0, &ai.text, (room - 0.5).max(0.0));
    let mut bar = InfoBar::new(ai.severity, title, "")
        .closable(true)
        .inline_actions(!narrow);
    if let Some(label) = label {
        bar = bar.action(AI_ACTION, label);
    }
    bar
}

/// The strip under the command bar that says why an AI rewrite did not happen, or that one ended
/// without a change, with the one thing to do about it: an `InfoBar` card in the strip.
pub fn draw_ai_bar(c: &mut Ctx, ai: &crate::ai::Bar, strip: Rect) {
    use mdshared_ui::infobar::{Hit as IbHit, Look, draw_infobar_with};
    let pal = *c.pal;
    c.p.fill(strip, pal.bar);
    c.p.fill(
        Rect::new(strip.x, strip.bottom() - c.p.px(), strip.w, c.p.px()),
        pal.line,
    );
    let card = Rect::new(
        strip.x + view::AI_CARD_INSET,
        strip.y + view::AI_CARD_INSET / 2.0,
        (strip.w - 2.0 * view::AI_CARD_INSET).max(0.0),
        strip.h - view::AI_CARD_INSET,
    );
    let bar = ai_infobar(c.p, ai, card.w);
    let ib = |h: Option<Hit>| match h {
        Some(Hit::AiBarGo) => Some(IbHit::Action(AI_ACTION)),
        Some(Hit::AiBarClose) => Some(IbHit::Close),
        _ => None,
    };
    let look = Look {
        hover: ib(c.hover),
        pressed: ib(c.pressed),
        ..Look::default()
    };
    draw_infobar_with(c.p, &pal, card, &bar, look);
    let parts = bar.parts(c.p, card);
    for &(_, r) in &parts.actions {
        c.hit(Hit::AiBarGo, r);
    }
    if let Some(r) = parts.close {
        c.hit(Hit::AiBarClose, r);
    }
}

/// A bar button whose menu hangs from it, drawn as the menu's tab (`Menu::draw_join_under`,
/// `draw_join_over`): the button's place and what it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarTab {
    pub rect: Rect,
    pub glyph: &'static str,
    pub label: Option<&'static str>,
    /// The Preview button with its arrow, the two one tab.
    pub chevron: bool,
    /// The icon in the accent: the Preview button while its preview shows.
    pub on: bool,
}

/// The bar button a menu of `kind` hangs from, where the last bar drawn put it (`hit`): the
/// main menu from "⋯", Recent from its button, AI edit's menu from it, and the Preview
/// button's arrow from the button and the arrow together. None for every other menu, and for a
/// button the bar does not show.
pub fn bar_tab(docs: &Docs, kind: PopupKind, hit: impl Fn(Hit) -> Option<Rect>) -> Option<BarTab> {
    let bar = |item| hit(Hit::Bar(item));
    let (rect, glyph, label, chevron, on) = match kind {
        PopupKind::Main => (bar(BarItem::More)?, glyph::MORE, None, false, false),
        PopupKind::Recent => (
            bar(BarItem::Recent)?,
            glyph::RECENT,
            Some("Recent"),
            false,
            false,
        ),
        PopupKind::Ai => (bar(BarItem::AiEdit)?, SPARKLE, Some(AI_EDIT), false, false),
        PopupKind::Preview => {
            let (button, arrow) = (bar(BarItem::Preview)?, bar(BarItem::PreviewMenu)?);
            let both = Rect::new(
                button.x,
                button.y,
                arrow.right() - button.x,
                button.h.max(arrow.h),
            );
            let on = preview_button(docs).unwrap_or(false);
            (both, glyph::VIEW, Some("Preview"), true, on)
        }
        _ => return None,
    };
    // A button without its label is an icon's width.
    let button_w = rect.w - if chevron { CHEVRON_W } else { 0.0 };
    let label = label.filter(|_| button_w > ICON_BTN + 0.5);
    Some(BarTab {
        rect,
        glyph,
        label,
        chevron,
        on,
    })
}

/// What the bar button of `t` shows, drawn again on its tab, where the bar's `button` draws it
/// (the label in the text colour, as on a menu).
pub fn draw_tab_face(p: &mut Painter, pal: &Palette, t: &BarTab) {
    let r = t.rect;
    let cy = r.y + 16.0;
    let button_w = r.w - if t.chevron { CHEVRON_W } else { 0.0 };
    let gx = if t.label.is_some() {
        r.x + 18.0
    } else {
        r.x + button_w / 2.0
    };
    p.icon(
        t.glyph,
        15.0,
        gx,
        cy,
        if t.on { pal.accent } else { pal.text },
    );
    if let Some(l) = t.label {
        p.text(Face::Ui, 13.0, r.x + 34.0, cy, l, pal.text, f32::INFINITY);
    }
    if t.chevron {
        p.icon(CHEVRON, 12.0, r.right() - CHEVRON_W / 2.0, cy, pal.muted);
    }
}

pub fn draw_bar(c: &mut Ctx, docs: &Docs, ui: &mut Ui, r: Rect, choice: ThemeChoice) {
    let pal = *c.pal;
    c.p.fill(r, pal.bar);
    let t = bar_text(c.p, docs, choice);
    let plan = bar_plan(r.w, &t);
    let y = r.y + (BAR_H - 32.0) / 2.0;
    let cy = y + 16.0;
    let open = ui.popup_kind();
    // The button a menu hangs from as its tab: the menu draws it, over no fill of the bar's.
    let tab = ui.popup.as_ref().and_then(|p| p.tab).map(|t| t.rect);
    let joined = |b: Rect| tab.is_some_and(|t| t.contains(b.cx(), b.cy()));

    let has_tab = docs.active().is_some();
    let has_matches = docs
        .active_ready()
        .is_some_and(|r| !r.match_window().is_empty());
    // As the main menu and the text menu have them: Save while there is something to save, AI
    // edit while there is text to edit.
    let modified = docs.active_doc().is_some_and(|d| d.modified());
    let ready = docs.active_ready().is_some();
    let button =
        |c: &mut Ctx, x: f32, item: BarItem, g: &str, label: Option<&str>, on: bool| -> f32 {
            // Reload needs a document and match stepping needs matches; without them they show
            // greyed and do nothing.
            let enabled = match item {
                BarItem::Reload => has_tab,
                BarItem::Save => modified,
                BarItem::AiEdit => ready,
                BarItem::FindPrev | BarItem::FindNext => has_matches,
                _ => true,
            };
            let w = match label {
                Some(l) => 44.0 + c.p.measure(Face::Ui, 13.0, l),
                None => ICON_BTN,
            };
            let b = Rect::new(x, y, w, 32.0);
            let hit = Hit::Bar(item);
            let menu_open = matches!(
                (item, open),
                (BarItem::Recent, Some(PopupKind::Recent))
                    | (BarItem::More, Some(PopupKind::Main))
                    | (BarItem::AiEdit, Some(PopupKind::Ai))
            );
            if let Some(fill) = c
                .fill_for(hit, on, menu_open)
                .filter(|_| enabled && !joined(b))
            {
                c.p.rbox(b, 6.0, fill);
            }
            let gx = if label.is_some() { x + 18.0 } else { b.cx() };
            let color = if !enabled {
                pal.faint
            } else if on {
                pal.accent
            } else {
                pal.text
            };
            c.p.icon(g, 15.0, gx, cy, color);
            if let Some(l) = label {
                c.p.text(Face::Ui, 13.0, x + 34.0, cy, l, pal.text, f32::INFINITY);
            }
            if enabled {
                c.hit(hit, b);
            }
            w
        };
    let sep = |c: &mut Ctx, x: f32| {
        c.p.fill(
            Rect::new((x + SEP / 2.0).round(), y + 6.0, c.p.px(), 20.0),
            pal.line,
        );
        SEP
    };
    let lab = |s: &'static str| plan.labels.then_some(s);

    // Left group.
    let mut x = r.x + MARGIN;
    x += button(c, x, BarItem::New, glyph::NEW_FILE, None, false) + GAP;
    x += button(c, x, BarItem::Open, glyph::OPEN, lab("Open"), false) + GAP;
    x += button(c, x, BarItem::Save, glyph::SAVE, None, false) + GAP;
    if plan.recent {
        x += button(c, x, BarItem::Reload, glyph::RELOAD, None, false) + GAP;
        x += button(c, x, BarItem::Recent, glyph::RECENT, lab("Recent"), false) + GAP;
    }
    if plan.panes {
        x += sep(c, x);
        x += button(
            c,
            x,
            BarItem::Files,
            glyph::FOLDER,
            lab("Files"),
            pane_button_on(ui, BarItem::Files),
        ) + GAP;
        x += button(
            c,
            x,
            BarItem::Library,
            glyph::BOOKMARK,
            lab("Notes"),
            pane_button_on(ui, BarItem::Library),
        ) + GAP;
        let preview = preview_button(docs);
        if preview.is_some() || t.ai > 0.0 {
            sep(c, x);
        }
        x += SEP;
        if let Some(on) = preview {
            let w = button(c, x, BarItem::Preview, glyph::VIEW, lab("Preview"), on);
            // The arrow, joined to the button: the modes and the button's own.
            let b = Rect::new(x + w, y, CHEVRON_W, 32.0);
            let hit = Hit::Bar(BarItem::PreviewMenu);
            let menu_open = open == Some(PopupKind::Preview);
            if let Some(fill) = c.fill_for(hit, false, menu_open).filter(|_| !joined(b)) {
                c.p.rbox(b, 6.0, fill);
            }
            c.p.icon(CHEVRON, 12.0, b.cx(), cy, pal.muted);
            c.hit(hit, b);
        }
        // AI edit sits right after the Preview button and its arrow, or in their place while
        // the button is hidden (a document with no preview, no viewer), so it never stands
        // apart from its group across an empty slot. The plan keeps the slot's width either
        // way, so what the bar shows at a width does not change between tabs.
        if preview.is_some() {
            x += labelled(t.preview, plan.labels) + CHEVRON_W + GAP;
        }
        if t.ai > 0.0 {
            button(c, x, BarItem::AiEdit, SPARKLE, lab(AI_EDIT), false);
        }
    }

    // Right group, from the right edge.
    let mut rx = r.right() - MARGIN - ICON_BTN;
    button(c, rx, BarItem::More, glyph::MORE, None, false);
    let tw = labelled(t.theme, plan.labels);
    rx -= GAP + tw;
    button(
        c,
        rx,
        BarItem::Theme,
        theme_glyph(choice),
        lab(theme_label(choice)),
        false,
    );
    rx -= SEP;
    sep(c, rx);
    rx -= ICON_BTN + GAP;
    button(c, rx, BarItem::FindNext, glyph::DOWN, None, false);
    rx -= ICON_BTN + GAP;
    button(c, rx, BarItem::FindPrev, glyph::UP, None, false);
    let frame = find_frame(r, &t, &plan, y);
    if ui.going_to() {
        draw_field(
            c,
            &mut ui.goto,
            true,
            ui.caret_on,
            frame,
            BarField::Goto,
            ui.naming,
        );
        return;
    }
    let focused = ui.find_focused && ui.field == BarField::Find;
    draw_field(
        c,
        &mut ui.find,
        focused,
        ui.caret_on,
        frame,
        BarField::Find,
        false,
    );
    if plan.count && t.count > 0.0 {
        let (label, none) = find_label(docs);
        c.p.text_right(
            Face::Ui,
            12.5,
            frame.x - 10.0,
            cy,
            &label,
            if none { pal.warn } else { pal.muted },
        );
    }
}

/// One of the bar's two text boxes: the find box with its icon and clear button, or the
/// replacement's.
pub(crate) fn draw_field(
    c: &mut Ctx,
    field: &mut TextField,
    focused: bool,
    caret_on: bool,
    frame: Rect,
    which: BarField,
    naming: bool,
) {
    let pal = *c.pal;
    let find = which == BarField::Find;
    let hovered = c.hover == Some(which.hit()) || (find && c.hover == Some(Hit::FindClear));
    let edge = if hovered && !focused {
        mix(pal.line, pal.text, 0.18)
    } else {
        pal.line
    };
    let fill = if focused || !hovered {
        pal.field
    } else {
        mix(pal.field, pal.text, 0.03)
    };
    c.p.frame(frame, 6.0, fill, edge);
    if focused {
        // The Windows 11 text box: an accent underline that follows the rounded corners.
        let old =
            c.p.clip(Rect::new(frame.x, frame.bottom() - 2.0, frame.w, 2.0));
        c.p.rbox(frame, 6.0, pal.accent);
        c.p.restore(old);
    }
    if find || which == BarField::Replace {
        c.p.icon(
            if find { glyph::SEARCH } else { glyph::REPLACE },
            12.0,
            frame.x + 17.0,
            frame.cy(),
            if focused { pal.text } else { pal.muted },
        );
    }
    let (area, clear) = field_parts(which, frame, !field.is_empty());
    let colors = FieldColors {
        text: pal.text,
        placeholder: pal.faint,
        selection: pal.selection,
        caret: pal.text,
    };
    field.draw(
        c.p,
        area,
        Face::Ui,
        13.0,
        &colors,
        match which {
            BarField::Find => strings::FIND_PLACEHOLDER,
            BarField::Replace => strings::REPLACE_PLACEHOLDER,
            BarField::ResultsReplace => strings::RESULTS_REPLACE_PLACEHOLDER,
            BarField::ResultsFolder => strings::RESULTS_FOLDER_PLACEHOLDER,
            BarField::ResultsKinds => strings::RESULTS_KINDS_PLACEHOLDER,
            BarField::Library => strings::LIBRARY_NAME_PLACEHOLDER,
            BarField::Goto if naming => strings::MACRO_NAME_PLACEHOLDER,
            BarField::Goto => strings::GOTO_PLACEHOLDER,
        },
        focused,
        caret_on,
    );
    c.hit(which.hit(), frame);
    if let Some(b) = clear {
        if let Some(f) = c.fill_for(Hit::FindClear, false, false) {
            c.p.rbox(b, 4.0, f);
        }
        c.p.icon(glyph::CLOSE, 8.5, b.cx(), b.cy(), pal.muted);
        c.hit(Hit::FindClear, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snap_rect_is_the_maximize_button_below_the_resize_band() {
        let title = Rect::new(0.0, 0.0, 900.0, TITLE_H);
        let max = win_button_rect(title.right(), 1);
        // The close button is the rightmost, the minimize one the left neighbour.
        assert!(win_button_rect(title.right(), 0).x >= max.right() - 0.01);
        let r = snap_button_rect(title, 0.0, true, false).unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (max.x, max.y, max.w, max.h));
        let r = snap_button_rect(title, 0.0, false, false).unwrap();
        let edge = mdshared_ui::window::EDGE;
        assert_eq!((r.x, r.w), (max.x, max.w));
        assert_eq!(r.y, edge);
        assert_eq!(r.bottom(), max.bottom());
        // The margin moves it into client coordinates.
        let r = snap_button_rect(title, 10.0, false, false).unwrap();
        assert_eq!((r.x, r.y), (max.x + 10.0, 10.0 + edge));
        // Covered: nothing answers.
        assert_eq!(snap_button_rect(title, 0.0, false, true), None);
        // A window too narrow for the buttons.
        assert_eq!(
            snap_button_rect(Rect::new(0.0, 0.0, 50.0, TITLE_H), 0.0, false, false),
            None
        );
    }

    #[test]
    fn the_replace_box_is_the_find_box_one_row_down() {
        let t = BarText {
            open: 30.0,
            recent: 40.0,
            files: 30.0,
            library: 36.0,
            preview: 50.0,
            ai: 0.0,
            theme: 32.0,
            count: 0.0,
        };
        for scoped in [false, true] {
            for w in (360..=2000).step_by(20) {
                let bar = Rect::new(0.0, 0.0, w as f32, 40.0);
                let strip = Rect::new(0.0, 40.0, w as f32, 40.0);
                let plan = bar_plan(bar.w, &t);
                let find = find_frame(bar, &t, &plan, 4.0);
                let lay = replace_layout(strip, &t, &plan, 55.0, 80.0, scoped);
                // The same left edge, right edge and height; only the row differs.
                assert_eq!(
                    (lay.frame.x, lay.frame.w, lay.frame.h),
                    (find.x, find.w, find.h),
                    "bar {w}"
                );
                // The text inset is the find box's too.
                let (a, _) = field_parts(BarField::Replace, lay.frame, true);
                let (b, _) = field_parts(BarField::Find, find, false);
                assert_eq!(a.x - lay.frame.x, b.x - find.x);
                assert_eq!(a.w, b.w);
                // Nothing overlaps: buttons right of the box, in order, inside the bar.
                assert!(lay.one.x >= lay.frame.right() + 8.0 - 0.5 || lay.one.w < 41.0);
                assert!(lay.one.right() <= lay.all.x && lay.all.right() <= lay.close.x);
                assert!(lay.close.right() <= bar.right());
                if lay.toggles {
                    assert!(lay.frame.x - 8.0 - 3.0 * (TOGGLE_W + GAP) >= MARGIN);
                }
            }
        }
        // The find box changing width (a narrower bar plan) moves both together.
        let wide = bar_plan(1280.0, &t);
        let narrow = bar_plan(560.0, &t);
        assert_ne!(wide.find_w, narrow.find_w);
        // Close sits under the menu button.
        let strip = Rect::new(0.0, 40.0, 1280.0, 40.0);
        let lay = replace_layout(strip, &t, &wide, 55.0, 80.0, false);
        assert_eq!(lay.close.right(), 1280.0 - MARGIN);
        // The replacement's text starts where the find box's does, and has no clear button.
        let frame = Rect::new(100.0, 10.0, 200.0, 32.0);
        let (area, clear) = field_parts(BarField::Replace, frame, true);
        assert_eq!((area.x, area.w, clear), (132.0, 158.0, None));
        assert_eq!(
            field_parts(BarField::Find, frame, true),
            find_parts(frame, true)
        );
    }

    fn text() -> BarText {
        BarText {
            open: 32.0,
            recent: 42.0,
            files: 28.0,
            library: 34.0,
            preview: 50.0,
            ai: 46.0,
            theme: 44.0,
            count: 50.0,
        }
    }

    #[test]
    fn bar_degrades_in_order() {
        let t = text();
        let wide = bar_plan(1400.0, &t);
        assert!(wide.labels && wide.panes && wide.recent && wide.find_w == FIND_W);
        let mut seen_no_labels = false;
        for avail in (300..1400).rev().step_by(10) {
            let plan = bar_plan(avail as f32, &t);
            if !plan.labels {
                seen_no_labels = true;
            }
            // Items hide only after labels are gone.
            if !plan.panes || !plan.recent {
                assert!(seen_no_labels && !plan.labels);
            }
        }
        let narrow = bar_plan(520.0, &t);
        assert!(plan_width(&narrow, &t) <= 520.0);
    }

    #[test]
    fn the_notes_button_takes_its_room_in_the_plan_and_follows_the_files_button() {
        let t = text();
        let none = BarText { library: 0.0, ..t };
        let full = bar_plan(2000.0, &t);
        assert!(full.labels && full.panes);
        // With labels the button is as wide as its text more than a nameless one (the 44 px
        // round the text are the button's own); icons alone, the text does not count.
        assert_eq!(plan_width(&full, &t) - plan_width(&full, &none), t.library);
        let icons = BarPlan {
            labels: false,
            ..full
        };
        assert_eq!(plan_width(&icons, &t), plan_width(&icons, &none));
        // It is part of the Files group, which the plan hides as one.
        let hidden = BarPlan {
            panes: false,
            ..icons
        };
        // Files, Notes, the Preview slot with its arrow, and AI edit.
        assert_eq!(
            plan_width(&icons, &t) - plan_width(&hidden, &t),
            SEP + ICON_BTN
                + GAP
                + ICON_BTN
                + GAP
                + SEP
                + ICON_BTN
                + CHEVRON_W
                + GAP
                + ICON_BTN
                + GAP
        );
        // The labelled plan needs more room than before the button, so the labels go at a
        // width where they used to stay.
        let width = plan_width(&full, &none) + 1.0;
        assert!(bar_plan(width, &none).labels && !bar_plan(width, &t).labels);
    }

    /// Issue #8: New and Save are icons beside Open at every width; AI edit takes room only
    /// while the AI is on, goes with the Files group, and the labelled bar still fits the default
    /// window with it.
    #[test]
    fn new_save_and_ai_edit_take_their_room() {
        let t = text();
        let off = BarText { ai: 0.0, ..t };
        let full = bar_plan(2000.0, &t);
        assert_eq!(
            plan_width(&full, &t) - plan_width(&full, &off),
            labelled(t.ai, true) + GAP
        );
        let icons = BarPlan {
            labels: false,
            ..full
        };
        assert_eq!(
            plan_width(&icons, &t) - plan_width(&icons, &off),
            ICON_BTN + GAP
        );
        let bare = BarPlan {
            labels: false,
            find_w: 0.0,
            panes: false,
            recent: false,
            count: false,
        };
        // Nothing but New, Open, Save on the left; the AI's width no longer counts.
        assert_eq!(plan_width(&bare, &t), plan_width(&bare, &off));
        let left = 2.0 * MARGIN + 3.0 * (ICON_BTN + GAP);
        let right = ICON_BTN + GAP + ICON_BTN + SEP + 2.0 * (ICON_BTN + GAP) + 16.0;
        assert_eq!(plan_width(&bare, &t), left + right);
        assert!(bar_plan(1280.0, &t).labels, "{}", plan_width(&full, &t));
    }

    #[test]
    fn bar_fits_at_the_window_minimum() {
        let plan = bar_plan(520.0, &text());
        assert!(plan_width(&plan, &text()) <= 520.0 + 1.0);
        let tiny = bar_plan(300.0, &text());
        assert!(tiny.find_w >= 96.0);
    }
}
