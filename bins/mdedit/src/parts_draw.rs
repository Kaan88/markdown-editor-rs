//! Drawing and hit layout for the File its parts review. The preview borrows the rewrite
//! review's changes list, but never its ticks.

use crate::hunks_ui;
use crate::parts_ui::{FileId, Hit, Renaming, Review, Row, RowId, Status, plural};
use mdshared_ui::check::{TICK, Tick, draw_tick};
use mdshared_ui::gfx::{Face, Painter, Rect, Wrap, mix};
use mdshared_ui::link::{self, Look};
use mdshared_ui::overlay::{
    DIALOG_FOOTER, dialog_button_w, dialog_card, draw_backdrop, draw_dialog_button,
    draw_dialog_card, draw_dialog_card_with,
};
use mdshared_ui::scroll::draw_scrollbar;
use mdshared_ui::textfield::{FieldArea, FieldColors, FieldHit};
use mdshared_ui::theme::Palette;

const PAD: f32 = 20.0;
const HEAD: f32 = 64.0;
const BAR: f32 = 40.0;
const TITLE_SIZE: f32 = 13.0;
const DETAIL_SIZE: f32 = 12.0;
/// The room "New note…"'s title field takes under its part's row.
const PUT_FIELD_H: f32 = 36.0;

struct Geo {
    card: Rect,
    left: Option<Rect>,
    right: Option<Rect>,
    narrow: bool,
}

fn geometry(w: f32, h: f32, changes: bool) -> Geo {
    let card = dialog_card(1120.0, 720.0, w, h);
    let body = Rect::new(
        card.x + 1.0,
        card.y + HEAD,
        card.w - 2.0,
        card.h - HEAD - DIALOG_FOOTER,
    );
    if w < 900.0 {
        return Geo {
            card,
            left: (!changes).then_some(body),
            right: changes.then_some(body),
            narrow: true,
        };
    }
    let left = Rect::new(body.x, body.y, (body.w * 0.42).round(), body.h);
    let right = Rect::new(
        left.right() + 1.0,
        body.y,
        body.right() - left.right() - 1.0,
        body.h,
    );
    Geo {
        card,
        left: Some(left),
        right: Some(right),
        narrow: false,
    }
}

pub fn draw(p: &mut Painter, pal: &Palette, c: &mut Review, w: f32, h: f32, caret: bool) {
    if c.report.is_some() {
        draw_report(p, pal, c, w, h);
        return;
    }
    let g = geometry(w, h, c.changes && c.rename.is_none());
    let r = g.card;
    draw_backdrop(p, pal, w, h);
    let footer = draw_dialog_card(p, pal, r);
    let x = r.x + PAD;
    let line_w = r.w - 2.0 * PAD;
    p.text(
        Face::Semibold,
        17.0,
        x,
        r.y + 23.0,
        "Parts the AI proposes",
        pal.text,
        line_w,
    );
    let n = c.note_count();
    let (new, _) = c.new_note_counts();
    let source = c.name(FileId::Source);
    let into = match (n, new) {
        (0, 0) => String::new(),
        (n, 0) => format!("{n} {}", plural(n, "note", "notes")),
        (0, k) => format!("{k} new {}", plural(k, "note", "notes")),
        (n, k) => format!(
            "{n} {} and {k} new {}",
            plural(n, "note", "notes"),
            plural(k, "note", "notes")
        ),
    };
    let intro = if into.is_empty() {
        format!("From {source}. Nothing is written yet.")
    } else {
        format!("From {source} into {into}. Nothing is written yet: tick what to file.")
    };
    p.text(Face::Ui, 12.5, x, r.y + 46.0, &intro, pal.muted, line_w);
    draw_inside(p, pal, c, &g, footer, caret);
    draw_rename_menu(p, pal, c, w, h);
    // A part's row menu or its list of places, over everything. The app draws whole frames
    // while one is open or has just closed (`App::compose_frame`), never only the card's body.
    if let Some(m) = c.menu.as_mut() {
        m.menu.draw_in(p, pal, Rect::new(0.0, 0.0, w, h));
    }
}

/// The card's body as [`redraw_inside`] repaints it. A rename menu wholly inside it can be
/// drawn again there; one reaching past it would be drawn over its own old pixels.
pub fn inside(w: f32, h: f32, c: &Review) -> Rect {
    let r = geometry(w, h, c.changes && c.rename.is_none()).card;
    Rect::new(r.x + 1.0, r.y + HEAD, r.w - 2.0, r.h - HEAD - DIALOG_FOOTER)
}

/// Update only the flat, opaque areas that can change in a card already on screen, and a
/// rename's edit menu over them. The caller has ruled out a menu that closed or moved, another
/// changing overlay and damage underneath. Returns what was painted: the body, the footer's
/// stripe and the menu, when one is open.
pub fn redraw_inside(
    p: &mut Painter,
    pal: &Palette,
    c: &mut Review,
    w: f32,
    h: f32,
    caret: bool,
) -> [Option<Rect>; 3] {
    let g = geometry(w, h, c.changes && c.rename.is_none());
    let r = g.card;
    let body = inside(w, h, c);
    // Footer text and buttons never reach the rounded corners. Let the toolkit paint the
    // original footer colours in that stripe, without touching the card's exterior or shadow.
    let foot = Rect::new(
        r.x + PAD - 2.0,
        body.bottom(),
        r.w - 2.0 * (PAD - 2.0),
        DIALOG_FOOTER - 1.0,
    );
    p.fill(body, pal.popup);
    let old = p.clip(foot);
    let footer = draw_dialog_card_with(p, pal, r, 10.0, Some(0.0));
    p.restore(old);
    draw_inside(p, pal, c, &g, footer, caret);
    let menu = draw_rename_menu(p, pal, c, w, h);
    [Some(body), Some(foot), menu]
}

/// The rename's edit menu over the card, last; a row out of view lets go of its press.
/// Returns the menu's bounds as placed.
fn draw_rename_menu(
    p: &mut Painter,
    pal: &Palette,
    c: &mut Review,
    w: f32,
    h: f32,
) -> Option<Rect> {
    let edit = c.rename.as_mut()?;
    if edit.area.is_some() {
        edit.input.draw_menu(p, pal, Rect::new(0.0, 0.0, w, h));
        edit.input.edit_menu_bounds()
    } else {
        // Resize or scroll can take the row out of view while it holds a press.
        edit.input.cancel();
        None
    }
}

fn draw_inside(p: &mut Painter, pal: &Palette, c: &mut Review, g: &Geo, footer: Rect, caret: bool) {
    c.narrow = g.narrow;
    c.list_area = Rect::default();
    if let Some(edit) = &mut c.rename {
        edit.area = None;
    }
    let mut hits = Vec::new();
    let r = g.card;
    line(p, pal, r.x + 1.0, r.y + HEAD, r.w - 2.0);
    let inset = if let Some(why) = &c.write_error {
        let y = r.y + HEAD;
        let width = r.w - 2.0 * PAD;
        let h = (p.paragraph_height_wrapped(Face::Ui, 13.0, width, why, Wrap::Anywhere) + 16.0)
            .min(80.0);
        let banner = Rect::new(r.x + 1.0, y, r.w - 2.0, h);
        p.fill(banner, mix(pal.popup, pal.accent, 0.09));
        let old = p.clip(banner);
        p.paragraph_wrapped(
            Face::Ui,
            13.0,
            r.x + PAD,
            y + 8.0,
            width,
            why,
            pal.text,
            Wrap::Anywhere,
        );
        p.restore(old);
        line(p, pal, banner.x, banner.bottom(), banner.w);
        h
    } else {
        0.0
    };
    let below = |b: Rect| Rect::new(b.x, b.y + inset, b.w, (b.h - inset).max(0.0));
    if let (Some(left), Some(_)) = (g.left, g.right) {
        let left = below(left);
        p.fill(
            Rect::new(left.right(), left.y, p.px(), left.h),
            pal.popup_line,
        );
    }
    if let Some(left) = g.left {
        draw_list(p, pal, c, below(left), &mut hits, caret);
    }
    if let Some(right) = g.right {
        draw_changes(p, pal, c, below(right), &mut hits);
    }
    draw_footer(p, pal, c, footer, &mut hits);
    c.hits = hits;
}

fn draw_report(p: &mut Painter, pal: &Palette, c: &mut Review, w: f32, h: f32) {
    let Some(report) = &c.report else { return };
    let warning = match &report.undo_refusal {
        Some(why) if report.warning.is_empty() => {
            std::borrow::Cow::Owned(format!("Undo refused: {why}"))
        }
        Some(why) => std::borrow::Cow::Owned(format!("Undo refused: {why}\n{}", report.warning)),
        None => std::borrow::Cow::Borrowed(report.warning.as_str()),
    };
    use mdshared_ui::glyph;
    let r = dialog_card(760.0, 412.0, w, h);
    draw_backdrop(p, pal, w, h);
    let footer = draw_dialog_card(p, pal, r);
    let x = r.x + PAD;
    let width = r.w - 2.0 * PAD;
    p.text(
        Face::Semibold,
        17.0,
        x,
        r.y + 28.0,
        &report.title,
        pal.text,
        width,
    );
    line(p, pal, r.x + 1.0, r.y + 54.0, r.w - 2.0);
    let area = Rect::new(
        r.x + 1.0,
        r.y + 55.0,
        r.w - 2.0,
        (footer.y - r.y - 55.0).max(0.0),
    );
    c.list_area = area;
    let side_by_side = r.w >= 590.0;
    let name_x = x + 25.0;
    let detail_x = if side_by_side {
        x + width * 0.37
    } else {
        name_x
    };
    let text_width = (r.right() - PAD - detail_x - 10.0).max(0.0);
    let name_width = if side_by_side {
        detail_x - name_x - 12.0
    } else {
        text_width
    };
    let key = (area.w.to_bits(), p.px().to_bits(), c.rows_epoch);
    if c.layout_key != Some(key) {
        c.row_edges.clear();
        let mut edge = if warning.is_empty() {
            5.0
        } else {
            p.paragraph_height_wrapped(Face::Ui, 13.0, width - 10.0, &warning, Wrap::Anywhere)
                + 24.0
        };
        c.row_edges.push(edge);
        for row in &report.rows {
            let name = p.paragraph_height_wrapped(
                Face::Semibold,
                13.0,
                name_width,
                &row.name,
                Wrap::Anywhere,
            );
            let detail =
                p.paragraph_height_wrapped(Face::Ui, 13.0, text_width, &row.detail, Wrap::Anywhere);
            edge += 16.0
                + if side_by_side {
                    name.max(detail)
                } else {
                    name + detail + 3.0
                };
            c.row_edges.push(edge);
        }
        c.layout_key = Some(key);
    }
    c.list.set_view((f64::from(area.w), f64::from(area.h)));
    c.list.set_content((
        f64::from(area.w),
        f64::from(c.row_edges.last().copied().unwrap_or_default()),
    ));
    let top = area.y - c.list.offset().1 as f32;
    let old = p.clip(area);
    if !warning.is_empty() {
        p.paragraph_wrapped(
            Face::Ui,
            13.0,
            x,
            top + 11.0,
            width - 10.0,
            &warning,
            pal.text,
            Wrap::Anywhere,
        );
        line(p, pal, x, top + c.row_edges[0] - 3.0, width);
    }
    for ((row, &start), &end) in report
        .rows
        .iter()
        .zip(&c.row_edges)
        .zip(c.row_edges.iter().skip(1))
    {
        let y = top + start;
        if top + end <= area.y || y >= area.bottom() {
            continue;
        }
        let ink = match row.status {
            Status::Written => pal.accent,
            Status::Kept => pal.muted,
            Status::Failed => {
                mdshared_ui::infobar::severity_colors_in(
                    mdshared_ui::infobar::Severity::Error,
                    pal,
                    false,
                )
                .ink
            }
        };
        match row.status {
            Status::Written => p.icon(glyph::CHECK, 14.0, x + 7.0, y + 16.0, ink),
            Status::Failed => p.icon(glyph::CLOSE, 14.0, x + 7.0, y + 16.0, ink),
            Status::Kept => p.fill(Rect::new(x + 3.0, y + 16.0, 8.0, p.px()), ink),
        }
        let name_h = p.paragraph_wrapped(
            Face::Semibold,
            13.0,
            name_x,
            y + 8.0,
            name_width,
            &row.name,
            pal.text,
            Wrap::Anywhere,
        );
        p.paragraph_wrapped(
            Face::Ui,
            13.0,
            detail_x,
            y + 8.0 + if side_by_side { 0.0 } else { name_h + 3.0 },
            text_width,
            &row.detail,
            if row.status == Status::Failed {
                ink
            } else {
                pal.muted
            },
            Wrap::Anywhere,
        );
        line(p, pal, x, top + end, width);
    }
    p.restore(old);
    let mut hits = Vec::new();
    if let Some((track, thumb)) = c.list_bar() {
        draw_scrollbar(
            p,
            pal,
            track,
            thumb,
            c.hover == Some(Hit::ListBar) || c.grab.is_some(),
        );
        hits.push((Hit::ListBar, track));
    }
    let compact = r.w < 590.0;
    let y = footer.y + if compact { 34.0 } else { 21.0 };
    let mut right = r.right() - PAD;
    for (hit, label) in [(Hit::CloseReport, "Close"), (Hit::Undo, "Undo this run…")] {
        let width = dialog_button_w(p, label);
        button(
            p,
            pal,
            c,
            &mut hits,
            Rect::new(right - width, y, width, 30.0),
            (hit, label),
        );
        right -= width + 8.0;
    }
    p.text(
        Face::Ui,
        12.5,
        x,
        if compact { footer.y + 17.0 } else { y + 15.0 },
        "The originals are in AI runs.",
        pal.muted,
        if compact { width } else { right - x },
    );
    c.hits = hits;
}

fn line(p: &mut Painter, pal: &Palette, x: f32, y: f32, w: f32) {
    p.fill(Rect::new(x, y, w, p.px()), pal.popup_line);
}

fn add_hit(hits: &mut Vec<(Hit, Rect)>, hit: Hit, r: Rect, clip: Rect) {
    let x = r.x.max(clip.x);
    let y = r.y.max(clip.y);
    let (right, bottom) = (r.right().min(clip.right()), r.bottom().min(clip.bottom()));
    if right > x && bottom > y {
        hits.push((hit, Rect::new(x, y, right - x, bottom - y)));
    }
}

fn row_text_x(row: &Row) -> f32 {
    match row.id {
        RowId::File(_) | RowId::Stays => PAD,
        _ if row.indent => PAD + 40.0,
        _ => PAD + 25.0,
    }
}

/// A row's height in the list; `field` is "New note…"'s title field open under a part's row.
fn list_height(p: &mut Painter, row: &Row, width: f32, field: bool) -> f32 {
    let w = width - row_text_x(row) - PAD;
    match row.id {
        RowId::File(_) => 31.0,
        RowId::Heading(_) => 62.0,
        RowId::NewNote(_) if row.refusal.is_empty() => 62.0,
        RowId::NewNote(_) => {
            66.0 + p.paragraph_height_wrapped(
                Face::Ui,
                DETAIL_SIZE,
                w,
                &row.refusal,
                Wrap::Anywhere,
            )
        }
        _ => {
            14.0 + p.paragraph_height_wrapped(Face::Ui, TITLE_SIZE, w, &row.title, Wrap::Anywhere)
                + p.paragraph_height_wrapped(Face::Ui, DETAIL_SIZE, w, &row.detail, Wrap::Anywhere)
                + if field { PUT_FIELD_H } else { 0.0 }
        }
    }
}

fn draw_list(
    p: &mut Painter,
    pal: &Palette,
    c: &mut Review,
    body: Rect,
    hits: &mut Vec<(Hit, Rect)>,
    caret: bool,
) {
    let x = body.x + PAD;
    let mut right = body.right() - PAD;
    let cy = body.y + BAR / 2.0;
    if c.narrow {
        let label = "Show changes ›";
        let r = link_at_right(p, pal, c, hits, (Hit::Changes, label), right, cy);
        right = r.x - 14.0;
    }
    if c.heading_count() > 0 {
        let r = link_at_right(
            p,
            pal,
            c,
            hits,
            (Hit::UntickHeadings, "Untick the new headings"),
            right,
            cy,
        );
        right = r.x - 12.0;
    }
    if c.new_note_counts().0 > 0 {
        let label = if c.heading_count() > 0 && c.narrow {
            "Untick new notes"
        } else {
            "Untick the new notes"
        };
        let r = link_at_right(p, pal, c, hits, (Hit::UntickNewNotes, label), right, cy);
        right = r.x - 12.0;
    }
    p.text(
        Face::Semibold,
        11.5,
        x,
        cy,
        "WHAT MOVES",
        pal.muted,
        right - x,
    );
    let mut y = body.y + BAR;
    if let Some(notice) = c.list_notice() {
        let h = p.paragraph_wrapped(
            Face::Ui,
            DETAIL_SIZE,
            x,
            y,
            body.w - 2.0 * PAD,
            &notice,
            pal.muted,
            Wrap::Anywhere,
        );
        y += h + 8.0;
    }
    line(p, pal, body.x, y, body.w);
    let area = Rect::new(body.x, y + 1.0, body.w, (body.bottom() - y - 1.0).max(0.0));
    c.list_area = area;
    let key = (area.w.to_bits(), p.px().to_bits(), c.rows_epoch);
    if c.layout_key != Some(key) {
        c.row_edges.clear();
        let mut edge = 0.0;
        c.row_edges.push(edge);
        let field = put_field_row(c);
        for row in &c.rows {
            edge += list_height(p, row, area.w, field == Some(row.id));
            c.row_edges.push(edge);
        }
        c.layout_key = Some(key);
        if c.rename.is_some() {
            c.reveal = true;
        }
    }
    c.list.set_view((area.w as f64, area.h as f64));
    c.list.set_content((
        area.w as f64,
        c.row_edges.last().copied().unwrap_or(0.0) as f64,
    ));
    if std::mem::take(&mut c.reveal)
        && let Some(i) = c.rows.iter().position(|r| r.id == c.selected)
    {
        let top = c.row_edges[i];
        c.list
            .reveal((0., top as f64), (0., (c.row_edges[i + 1] - top) as f64));
    }
    let scroll = c.list.offset().1 as f32;
    let old = p.clip(area);
    let first = c
        .row_edges
        .partition_point(|&edge| edge <= scroll)
        .saturating_sub(1);
    for (i, row) in c.rows.iter().enumerate().skip(first) {
        let top = c.row_edges[i];
        let y = area.y + top - scroll;
        if y >= area.bottom() {
            break;
        }
        let r = Rect::new(area.x, y, area.w - 12.0, c.row_edges[i + 1] - top);
        let row_hit = Hit::Row(row.id);
        let selected = c.selected == row.id;
        let surface = if selected {
            mix(pal.popup, pal.accent, 0.13)
        } else if c.hover == Some(row_hit) {
            pal.hover
        } else if matches!(row.id, RowId::File(_) | RowId::Stays | RowId::NewNote(_)) {
            mix(pal.popup, pal.text, 0.05)
        } else {
            pal.popup
        };
        p.fill(r, surface);
        if selected {
            p.fill(Rect::new(r.x, r.y, 3.0, r.h), pal.accent);
        }
        add_hit(hits, row_hit, r, area);
        let text_x = area.x + row_text_x(row);
        if let Some((on, enabled)) = row.check {
            let bx = Rect::new(text_x - TICK - 8., r.y + 9.0, TICK, TICK);
            draw_tick(
                p,
                pal,
                bx,
                if enabled {
                    Tick::new(on)
                } else {
                    Tick::disabled(on)
                },
            );
            if enabled {
                add_hit(
                    hits,
                    Hit::Tick(row.id),
                    Rect::new(bx.x - 5.0, r.y, TICK + 11.0, 31.0),
                    area,
                );
            }
        }
        let w = area.right() - PAD - text_x;
        match row.id {
            RowId::File(_) => {
                let dw = p.measure(Face::Ui, DETAIL_SIZE, &row.detail);
                p.text(
                    Face::Semibold,
                    TITLE_SIZE,
                    text_x,
                    r.cy(),
                    &row.title,
                    pal.text,
                    w - dw - 24.0,
                );
                p.text_right(
                    Face::Ui,
                    DETAIL_SIZE,
                    area.right() - PAD - 4.0,
                    r.cy(),
                    &row.detail,
                    pal.muted,
                );
            }
            RowId::NewNote(k) => {
                let made = row.side.contains('+');
                let side_w = p.measure(Face::Semibold, 11.5, &row.side);
                p.text(
                    Face::Semibold,
                    TITLE_SIZE,
                    text_x,
                    y + 17.0,
                    &row.title,
                    if made { pal.text } else { pal.muted },
                    w - side_w - 12.0,
                );
                p.text_right(
                    Face::Semibold,
                    11.5,
                    area.right() - PAD - 4.0,
                    y + 17.0,
                    &row.side,
                    if made { pal.accent } else { pal.muted },
                );
                let by = c.title_by(k);
                if let Some(edit) = c
                    .rename
                    .as_mut()
                    .filter(|e| e.kind == Renaming::NewNote && e.id == k)
                {
                    let frame = Rect::new(text_x, y + 30.0, w, 28.0);
                    draw_rename_field(p, pal, edit, frame, area, caret, "Title words");
                } else {
                    let title_w = p.text(
                        Face::Ui,
                        TITLE_SIZE,
                        text_x,
                        y + 44.0,
                        &row.detail,
                        if made { pal.text } else { pal.muted },
                        w - 80.0,
                    );
                    p.text(
                        Face::Ui,
                        11.5,
                        text_x + title_w + 10.0,
                        y + 44.0,
                        by,
                        pal.muted,
                        (w - 80.0 - title_w - 10.0).max(0.0),
                    );
                    let label = "Rename";
                    let width = link::measure(p, label);
                    let link = link::link_rect(p, area.right() - PAD - width, y + 33.0, label);
                    link::draw_link(p, pal, link, label, link_look(c, Hit::RenameNote(k)));
                    add_hit(hits, Hit::RenameNote(k), link, area);
                }
                if !row.refusal.is_empty() {
                    let ink = mdshared_ui::infobar::severity_colors_in(
                        mdshared_ui::infobar::Severity::Error,
                        pal,
                        false,
                    )
                    .ink;
                    p.paragraph_wrapped(
                        Face::Ui,
                        DETAIL_SIZE,
                        text_x,
                        y + 62.0,
                        w,
                        &row.refusal,
                        ink,
                        Wrap::Anywhere,
                    );
                }
            }
            RowId::Heading(id) => {
                let on = row.check.is_some_and(|(on, _)| on);
                if let Some(edit) = c
                    .rename
                    .as_mut()
                    .filter(|e| e.kind == Renaming::Heading && e.id == id)
                {
                    let frame = Rect::new(text_x, y + 4.0, w, 30.0);
                    draw_rename_field(p, pal, edit, frame, area, caret, "Heading words");
                } else {
                    let ink = if on { pal.text } else { pal.muted };
                    p.text(
                        Face::Semibold,
                        TITLE_SIZE,
                        text_x,
                        y + 17.0,
                        &row.title,
                        ink,
                        w,
                    );
                    // Mouse users can reach the same rename as F2.
                    let label = "Rename";
                    let width = link::measure(p, label);
                    let link = link::link_rect(p, area.right() - PAD - width, y + 37.0, label);
                    link::draw_link(p, pal, link, label, link_look(c, Hit::Rename(id)));
                    add_hit(hits, Hit::Rename(id), link, area);
                }
                p.text(
                    Face::Semibold,
                    11.5,
                    text_x,
                    y + 46.0,
                    &row.detail,
                    if on { pal.accent } else { pal.muted },
                    w - 68.0,
                );
            }
            _ => {
                let height = p.paragraph_wrapped(
                    Face::Ui,
                    TITLE_SIZE,
                    text_x,
                    y + 6.0,
                    w,
                    &row.title,
                    if row.dim { pal.muted } else { pal.text },
                    Wrap::Anywhere,
                );
                let detail = p.paragraph_wrapped(
                    Face::Ui,
                    DETAIL_SIZE,
                    text_x,
                    y + 6.0 + height,
                    w,
                    &row.detail,
                    pal.muted,
                    Wrap::Anywhere,
                );
                if let (RowId::Part(i), Some(edit)) = (row.id, c.rename.as_mut())
                    && edit.kind == Renaming::PutNamed
                    && edit.id == i
                {
                    let frame = Rect::new(text_x, y + 6.0 + height + detail + 4.0, w, 28.0);
                    draw_rename_field(p, pal, edit, frame, area, caret, "New note's title");
                }
            }
        }
        line(p, pal, r.x + PAD, r.bottom() - p.px(), r.w - PAD);
    }
    p.restore(old);
    if let Some((track, thumb)) = c.list_bar() {
        let active = c.hover == Some(Hit::ListBar)
            || matches!(c.grab, Some((crate::parts_ui::Bar::List, _)));
        draw_scrollbar(p, pal, track, thumb, active);
        hits.push((Hit::ListBar, track));
    }
}

/// The rename's field in `frame`: the title's `#`s, then the words. It takes pointer and keys
/// only while the whole frame is in view of the list `area`.
fn draw_rename_field(
    p: &mut Painter,
    pal: &Palette,
    edit: &mut crate::parts_ui::Rename,
    frame: Rect,
    area: Rect,
    caret: bool,
    placeholder: &str,
) {
    p.frame(frame, 5.0, pal.field, pal.accent);
    let hw = p.text(
        Face::Semibold,
        TITLE_SIZE,
        frame.x + 8.0,
        frame.cy(),
        &edit.hashes,
        pal.muted,
        80.0,
    );
    let left = frame.x + 13.0 + hw;
    let text = Rect::new(left, frame.y, frame.right() - left - 7.0, frame.h);
    let colors = FieldColors {
        text: pal.text,
        placeholder: pal.faint,
        selection: pal.selection,
        caret: pal.text,
    };
    edit.field.draw(
        p,
        text,
        Face::Ui,
        TITLE_SIZE,
        &colors,
        placeholder,
        true,
        caret,
    );
    if frame.y >= area.y && frame.bottom() <= area.bottom() {
        edit.area = Some(FieldArea::new(
            frame,
            FieldHit {
                area: text,
                face: Face::Ui,
                size: TITLE_SIZE,
                scale: 1.0 / p.px(),
            },
        ));
    }
}

/// The part row "New note…"'s title field is open under, if it is.
fn put_field_row(c: &Review) -> Option<RowId> {
    c.rename
        .as_ref()
        .filter(|e| e.kind == Renaming::PutNamed)
        .map(|e| RowId::Part(e.id))
}

fn draw_changes(
    p: &mut Painter,
    pal: &Palette,
    c: &mut Review,
    body: Rect,
    hits: &mut Vec<(Hit, Rect)>,
) {
    let cy = body.y + BAR / 2.0;
    let mut x = body.x + PAD;
    if c.narrow {
        let label = "‹ Back to parts";
        let r = link::link_rect(p, x, cy - link::LINK_H / 2.0, label);
        link::draw_link(p, pal, r, label, link_look(c, Hit::Parts));
        hits.push((Hit::Parts, r));
        x = r.right() + 14.0;
    }
    let n = c.change_count();
    let mut right = body.right() - PAD;
    if n > 0 {
        let label = format!("Change {} of {n}", c.diff.current.min(n - 1) + 1);
        p.text_right(Face::Ui, DETAIL_SIZE, right, cy, &label, pal.muted);
        right -= p.measure(Face::Ui, DETAIL_SIZE, &label) + 8.0;
        for (back, label) in [(false, "›"), (true, "‹")] {
            let r = Rect::new(right - 25.0, cy - 13.0, 25.0, 26.0);
            button(p, pal, c, hits, r, (Hit::Step(back), label));
            right = r.x - 4.0;
        }
        right -= 6.0;
    }
    p.text(
        Face::Semibold,
        TITLE_SIZE,
        x,
        cy,
        c.name(c.file),
        pal.text,
        right - x,
    );
    let y = body.y + BAR;
    line(p, pal, body.x, y, body.w);
    let area = Rect::new(body.x, y + 1.0, body.w, (body.bottom() - y - 1.0).max(0.0));
    let hover = match c.hover {
        Some(Hit::Diff(hit)) => Some(hit),
        _ => None,
    };
    if let Some((hunks, marks, list)) = c.diff_draw() {
        let mut inner = Vec::new();
        hunks_ui::draw_display(p, pal, hunks, list, area, hover, &mut inner, marks);
        hits.extend(inner.into_iter().map(|(hit, r)| (Hit::Diff(hit), r)));
    } else {
        c.diff.area = area;
        p.text(
            Face::Ui,
            TITLE_SIZE,
            body.x + PAD,
            y + 29.0,
            c.preview_message(),
            pal.muted,
            body.w - 2.0 * PAD,
        );
    }
}

fn draw_footer(
    p: &mut Painter,
    pal: &Palette,
    c: &Review,
    footer: Rect,
    hits: &mut Vec<(Hit, Rect)>,
) {
    let mut right = footer.right() - PAD;
    let compact = footer.w < 600.0;
    let y = footer.y + if compact { 35.0 } else { 9.0 };
    let primary = c.apply_label();
    for (hit, label) in primary
        .as_deref()
        .filter(|_| c.rename.is_none())
        .map(|s| (Hit::Apply, s))
        .into_iter()
        .chain([(Hit::Back, "Back"), (Hit::Discard, "Discard")])
    {
        let w = dialog_button_w(p, label);
        let r = Rect::new(right - w, y, w, 30.0);
        button(p, pal, c, hits, r, (hit, label));
        right = r.x - 9.0;
    }
    let (all, ticked, headings) = c.totals();
    let (proposed, made) = c.new_note_counts();
    // A title named here is the owner's words: only the AI's are marked NEW.
    let marked = c.ai_titles_made();
    let x = footer.x + PAD;
    let words = if ticked == 0 {
        "Nothing is ticked".into()
    } else if proposed > 0 {
        let mut words = format!(
            "{all} {} · {ticked} ticked · {made} new {}",
            plural(all, "part", "parts"),
            plural(made, "note", "notes")
        );
        if headings > 0 {
            words.push_str(&format!(
                " · {headings} new {}",
                plural(headings, "heading", "headings")
            ));
        }
        words
    } else {
        format!(
            "{all} {} · {ticked} ticked · {headings} new {}",
            plural(all, "part", "parts"),
            plural(headings, "heading", "headings")
        )
    };
    let (detail, ink) = if let Some(notice) = c.notice {
        (notice, pal.accent)
    } else if c.proof_failed() {
        (
            "The proposed text did not pass its check. Nothing was written.",
            pal.accent,
        )
    } else if ticked > 0 && primary.is_none() {
        (
            "The ticked lines are already filed and the source stays whole.",
            pal.muted,
        )
    } else if marked > 0 && headings > 0 {
        (
            "The added text is yours, except the headings and titles marked NEW.",
            pal.muted,
        )
    } else if marked > 0 {
        (
            "The added text is yours, except the titles marked NEW.",
            pal.muted,
        )
    } else if headings > 0 {
        (
            "The added text is yours, except the headings marked NEW.",
            pal.muted,
        )
    } else if ticked > 0 {
        ("The added text comes from the source.", pal.muted)
    } else {
        ("Tick a part to see what will change.", pal.muted)
    };
    p.text(
        Face::Semibold,
        12.5,
        x,
        if compact { footer.y + 10.0 } else { y + 15.0 },
        &words,
        pal.text,
        if compact {
            footer.w - 2.0 * PAD
        } else {
            right - x
        },
    );
    p.text(
        Face::Ui,
        DETAIL_SIZE,
        x,
        if compact {
            footer.y + 25.0
        } else {
            footer.bottom() - 15.0
        },
        detail,
        ink,
        footer.w - 2.0 * PAD,
    );
}

fn button(
    p: &mut Painter,
    pal: &Palette,
    c: &Review,
    hits: &mut Vec<(Hit, Rect)>,
    r: Rect,
    (hit, label): (Hit, &str),
) {
    draw_dialog_button(
        p,
        pal,
        r,
        label,
        matches!(hit, Hit::Apply | Hit::CloseReport),
        c.hover == Some(hit),
        c.pressed == Some(hit),
    );
    hits.push((hit, r));
}

fn link_look(c: &Review, hit: Hit) -> Look {
    Look {
        hovered: c.hover == Some(hit),
        pressed: c.pressed == Some(hit),
        ..Look::default()
    }
}

fn link_at_right(
    p: &mut Painter,
    pal: &Palette,
    c: &Review,
    hits: &mut Vec<(Hit, Rect)>,
    (hit, label): (Hit, &str),
    right: f32,
    cy: f32,
) -> Rect {
    let width = link::measure(p, label);
    let r = link::link_rect(p, right - width, cy - link::LINK_H / 2.0, label);
    link::draw_link(p, pal, r, label, link_look(c, hit));
    hits.push((hit, r));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_800_by_560_the_card_and_body_fit() {
        let g = geometry(800.0, 560.0, false);
        assert!(g.card.x >= 0.0 && g.card.y >= 0.0);
        assert!(g.card.right() <= 800.0 && g.card.bottom() <= 560.0);
        let list = g.left.unwrap();
        assert!(list.h > 300.0 && list.bottom() < g.card.bottom());
        assert!(g.right.is_none());
    }

    #[test]
    fn at_520_the_list_and_preview_take_turns_until_900() {
        let list = geometry(520.0, 600.0, false);
        let diff = geometry(520.0, 600.0, true);
        assert!(list.narrow && list.right.is_none());
        assert!(diff.narrow && diff.left.is_none());
        assert_eq!(list.left, diff.right);
        assert!(list.left.unwrap().w > 450.0);
        let wide = geometry(900.0, 560.0, false);
        assert!(!wide.narrow && wide.left.is_some() && wide.right.is_some());
    }
}
