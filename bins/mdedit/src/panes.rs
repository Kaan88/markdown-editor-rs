//! The Files pane on the left: the folder's tree with every file, a scrollbar and the splitter on
//! its inner edge. Adapted from the viewer's `bins/mdv-app/src/panes.rs`.

use crate::chrome::{Ctx, glyph};
use crate::docs::Docs;
use crate::ui::{Drag, Hit, PaneFace, Scroller, Ui};
use mdshared_app::paths::same_path;
use mdshared_ui::anim::Animator;
use mdshared_ui::gfx::{Face, Rect, mix};
pub use mdshared_ui::pane::ROW;
use mdshared_ui::pane::{HEAD, ROW_H, Switch, draw_head_switches, draw_row_fill, draw_splitter};
use mdshared_ui::scroll::{draw_scrollbar, scrollbar};

/// The list of rows below the folder's own row.
pub fn files_list(r: Rect) -> Rect {
    let ry = r.y + HEAD;
    Rect::new(r.x, ry + ROW, r.w, (r.bottom() - ry - ROW).max(0.0))
}

/// The head of the left pane, whatever it shows: a switch for each face, the lit one being the
/// face shown, and at the right the button that belongs to that face (Files: pick a folder;
/// Functions: none; Notes: add the open file).
/// What the sort button takes of the head beside the plus: itself and its gap.
const SORT_ROOM: f32 = 30.0;

/// The head's button at the right of `r` and, for the notes, the sort's left of it. They are
/// 28 px square where there is room, and share what the icon switches (ending at `after`) leave
/// on a pane too narrow for that, so that neither lies over the switch beside it (F26).
fn head_buttons(r: Rect, after: f32, sort: bool) -> (Rect, Option<Rect>) {
    let plus = Rect::new(r.right() - 38.0, r.y + 6.0, 28.0, 28.0);
    if !sort {
        return (plus, None);
    }
    let s = Rect::new(plus.x - SORT_ROOM, plus.y, 28.0, 28.0);
    if s.x >= after + 2.0 {
        return (plus, Some(s));
    }
    // Two buttons of the same width, 2 px apart, between the switches and a 4 px margin.
    let w = ((r.right() - 4.0 - (after + 2.0) - 2.0) / 2.0)
        .floor()
        .clamp(20.0, 28.0);
    let plus = Rect::new(r.right() - 4.0 - w, plus.y + (28.0 - w) / 2.0, w, w);
    let s = Rect::new(plus.x - 2.0 - w, plus.y, w, w);
    (plus, Some(s))
}

pub fn draw_pane_head(c: &mut Ctx, ui: &Ui, r: Rect) {
    let pal = *c.pal;
    let face = ui.pane_face();
    let switches = PaneFace::ALL.map(|f| Switch {
        icon: f.icon(),
        label: f.name(),
        lit: f == face,
        fill: c.fill_for(Hit::PaneFace(f), false, false),
    });
    // The notes' head has two buttons, the sort beside the plus: the switches take their names
    // only where they fit beside both (review of #53, F26).
    let room = if face == PaneFace::Notes {
        Rect::new(r.x, r.y, (r.w - SORT_ROOM).max(0.0), r.h)
    } else {
        r
    };
    let rects = draw_head_switches(c.p, &pal, room, &switches);
    let switches_end = rects.iter().map(|b| b.right()).fold(r.x, f32::max);
    for (f, b) in PaneFace::ALL.into_iter().zip(rects) {
        c.hit(Hit::PaneFace(f), b);
    }
    let (hit, icon) = match face {
        PaneFace::Files => (Hit::FilesFolder, glyph::FOLDER_OPEN),
        PaneFace::Functions => return,
        PaneFace::Notes => (Hit::LibraryAdd, glyph::PLUS),
    };
    let (b, s) = head_buttons(r, switches_end, face == PaneFace::Notes);
    if let Some(fill) = c.fill_for(hit, false, false) {
        c.p.rbox(b, 5.0, fill);
    }
    c.p.icon(icon, 14.0, b.cx(), b.cy(), pal.muted);
    c.hit(hit, b);
    // The notes' sort, left of the plus, lit while its menu is open.
    if let Some(s) = s {
        let open = ui.popup_kind() == Some(crate::ui::PopupKind::LibrarySort);
        if let Some(fill) = c.fill_for(Hit::LibrarySort, open, false) {
            c.p.rbox(s, 5.0, fill);
        }
        c.p.icon(glyph::SORT, 14.0, s.cx(), s.cy(), pal.muted);
        c.hit(Hit::LibrarySort, s);
    }
}

pub fn draw_files(
    c: &mut Ctx,
    docs: &Docs,
    ui: &mut Ui,
    r: Rect,
    anim: &mut Animator,
    ring: Option<(usize, f32)>,
) {
    let pal = *c.pal;
    c.p.fill(r, pal.pane);
    draw_pane_head(c, ui, r);

    let dragging = matches!(ui.drag, Some(Drag::Splitter { .. }));
    let Some(root) = ui.tree.root().map(|p| p.to_path_buf()) else {
        let cy = r.y + HEAD + 40.0;
        c.p.text_center(
            Face::Ui,
            13.0,
            Rect::new(r.x, cy - 10.0, r.w, 20.0),
            "No folder open",
            pal.muted,
        );
        let label = "Open folder…";
        let w = c.p.measure(Face::Ui, 13.0, label) + 28.0;
        let b = Rect::new((r.cx() - w / 2.0).round(), cy + 18.0, w, 30.0);
        let fill = c
            .fill_for(Hit::FilesOpenFolder, false, false)
            .unwrap_or(pal.bar);
        c.p.frame(b, 6.0, fill, pal.line);
        c.p.text_center(Face::Ui, 13.0, b, label, pal.text);
        draw_focus_ring(c, b, ring, 0);
        c.hit(Hit::FilesOpenFolder, b);
        ui.panes.files_content = 0.0;
        edge(c, r, dragging);
        return;
    };
    // The folder itself, as the root row.
    let name = root.file_name().map_or_else(
        || root.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let ry = r.y + HEAD;
    c.p.icon(
        glyph::FOLDER_OPEN,
        14.0,
        r.x + 22.0,
        ry + ROW_H / 2.0,
        pal.folder,
    );
    c.p.text(
        Face::Semibold,
        12.5,
        r.x + 36.0,
        ry + ROW_H / 2.0,
        &name,
        pal.text,
        r.w - 52.0,
    );

    let list = files_list(r);
    let rows = ui.tree.rows();
    if rows.is_empty() {
        draw_focus_ring(c, Rect::new(r.x + 6.0, ry, r.w - 12.0, ROW_H), ring, 0);
    }
    ui.panes.files_content = rows.len() as f32 * ROW + 8.0;
    ui.panes.files_view = list.h;
    ui.panes.files_scroll = ui
        .panes
        .files_scroll
        .clamp(0.0, (ui.panes.files_content - list.h).max(0.0));
    let scroll = ui.panes.files_scroll;
    let active = docs.active_doc().and_then(|d| d.path.clone());
    let quiet = mix(pal.text, pal.muted, 0.35);
    let old = c.p.clip(list);
    let first = (scroll / ROW).floor() as usize;
    for (i, row) in rows.iter().enumerate().skip(first) {
        let y = list.y + i as f32 * ROW - scroll;
        if y > list.bottom() {
            break;
        }
        let rr = Rect::new(r.x + 6.0, y, r.w - 12.0, ROW_H);
        let hit = Hit::FilesRow(i);
        let selected = !row.is_dir && active.as_deref().is_some_and(|a| same_path(a, &row.path));
        draw_row_fill(
            c.p,
            &pal,
            rr,
            c.hover == Some(hit),
            c.pressed == Some(hit),
            selected,
        );
        draw_focus_ring(c, rr, ring, i);
        let ix = r.x + 14.0 + (row.depth as f32 + 1.0) * 14.0;
        let cy = rr.cy();
        if row.is_dir {
            // The disclosure turns from right to down as the folder opens, by the one motion
            // for it ([`crate::motion::DISCLOSURE`]): at rest it is the plain chevron.
            mdshared_ui::glyph::draw_disclosure_animated_with(
                c.p,
                anim,
                ("files", &row.path),
                ix - 8.0,
                cy,
                8.0,
                row.expanded,
                pal.faint,
                crate::motion::DISCLOSURE,
            );
            let folder = if row.expanded {
                glyph::FOLDER_OPEN
            } else {
                glyph::FOLDER
            };
            c.p.icon(folder, 14.0, ix + 9.0, cy, pal.folder);
        } else {
            let color = if selected { pal.accent } else { pal.muted };
            c.p.icon(glyph::DOC, 13.0, ix + 9.0, cy, color);
        }
        let color = if selected { pal.text } else { quiet };
        c.p.text(
            Face::Ui,
            13.0,
            ix + 23.0,
            cy,
            &row.name,
            color,
            rr.right() - ix - 30.0,
        );
        c.hit(hit, rr);
    }
    c.p.restore(old);
    let thumb_hit = Hit::ScrollBar(Scroller::Files);
    if let Some((track, thumb)) = scrollbar(list, ui.panes.files_content, list.h, scroll) {
        let active = c.hover == Some(thumb_hit)
            || matches!(
                ui.drag,
                Some(Drag::Thumb {
                    target: Scroller::Files,
                    ..
                })
            );
        draw_scrollbar(c.p, &pal, track, thumb, active);
        c.hit(thumb_hit, track);
    }
    edge(c, r, dragging);
}

/// The shared keyboard ring, fading from its pane's background. Nothing is painted at rest
/// without keyboard focus (and a pointer highlight is still a separate state).
pub fn draw_focus_ring(c: &mut Ctx, row: Rect, ring: Option<(usize, f32)>, i: usize) {
    if let Some((at, t)) = ring
        && at == i
        && t > 0.0
    {
        let mut pal = *c.pal;
        pal.accent = mix(pal.pane, pal.accent, t);
        mdshared_ui::focus::draw_ring(c.p, &pal, row.inset(3.0), 4.0);
    }
}

/// The splitter on the pane's right edge, and the hairline that marks it.
pub fn edge(c: &mut Ctx, r: Rect, dragging: bool) {
    let hot = dragging || c.hover == Some(Hit::Splitter);
    let hit = draw_splitter(c.p, c.pal, r, true, hot);
    c.hit(Hit::Splitter, hit);
}
