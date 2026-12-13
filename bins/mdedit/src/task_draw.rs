//! Drawing the AI task window over files (`docs/ai-library-plan.md` 5.6): the instruction, the
//! saved prompts of the task's kind, the files under their three headings, where they go, and
//! the footer. The state and the layout numbers are `task_ui.rs`; the window's part is
//! `app/task.rs`.

use crate::notes_task::{self, Measure};
use crate::task_ui::{
    self, DestChoice, FileKind, GROUP_H, Hit, ListRow, PICTURE_ROW_H, ROW_H, THUMB, TaskKind,
    TaskScreen,
};
use mdshared_text::Bitmap;
use mdshared_ui::check::{Tick, draw_tick};
use mdshared_ui::gfx::{Face, Painter, Rect, mix};
use mdshared_ui::glyph;
use mdshared_ui::overlay::{
    DIALOG_FOOTER, DIALOG_PAD, dialog_button_w, draw_backdrop, draw_dialog_button,
    draw_dialog_button_disabled, draw_dialog_card,
};
use mdshared_ui::scroll::draw_scrollbar;
use mdshared_ui::segments::{SEGMENT_H, draw_segments, switch_width};
use mdshared_ui::textfield::FieldColors;
use mdshared_ui::theme::Palette;

const PAD: f32 = DIALOG_PAD;
/// The line over the list's foot: one line of words, and each line more.
const NOTICE_H: f32 = 32.0;
const NOTICE_LINE: f32 = 16.0;

/// The lines a notice over the list's foot is wrapped to in `room`.
pub(crate) fn notice_lines(p: &mut Painter, text: &str, room: f32) -> Vec<std::ops::Range<usize>> {
    crate::hunks_ui::wrap(text, room, &mut |t| p.measure(Face::Ui, 12.0, t))
}

/// A row's second line with "the same as …" after it, when the file's bytes are an earlier
/// row's (D-332): greyed with the line, and cut first in a narrow window, where the line's own
/// words stay.
fn with_same(sub: String, same: Option<&str>) -> String {
    match same {
        Some(name) if sub.is_empty() => format!("the same as {name}"),
        Some(name) => format!("{sub} \u{00B7} the same as {name}"),
        None => sub,
    }
}

/// The second line of a placed row whose copy is named (phase 5), fitted to `room`: "in Pasta ·
/// copied in as fresh-pasta.md"; without the place when that does not fit (the title at the
/// right says it); and then with the name cut from its left, so its end and extension stay.
fn named_sub(p: &mut Painter, place: &str, note: &str, name: &str, room: f32) -> String {
    let full = format!("{place} \u{00B7} {note} {name}");
    if p.measure(Face::Ui, 11.0, &full) <= room {
        return full;
    }
    let short = format!("{note} {name}");
    if p.measure(Face::Ui, 11.0, &short) <= room {
        return short;
    }
    let (lead, rest) = match name.strip_prefix("as ") {
        Some(rest) => (format!("{note} as "), rest),
        None => (format!("{note} "), name),
    };
    let left = (room - p.measure(Face::Ui, 11.0, &lead)).max(0.0);
    format!(
        "{lead}{}",
        crate::library_pane::elide_left(p, 11.0, rest, left)
    )
}

fn edit_off_note(p: &mut Painter, room: f32) -> &'static str {
    let full = "The AI connection is off. Edit each and File its parts need it; Write them up, File them and Cut into notes do not.";
    if p.measure(Face::Ui, 11.0, full) <= room {
        full
    } else {
        "The AI connection is off."
    }
}

pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    s: &mut TaskScreen,
    w: f32,
    h: f32,
    caret_on: bool,
    waiting: bool,
) {
    // The size the window is drawn at, for what is placed from it later (the group menu, the
    // Add menu's lines): the window may have been resized since it opened.
    s.win = (w, h);
    let r = task_ui::card(w, h);
    let inner = r.w - 2.0 * PAD;
    let full = TaskKind::ALL.map(TaskKind::label);
    let narrow = TaskKind::ALL.map(TaskKind::narrow_label);
    let files_min = ["Link", "Copy", "Move"];
    let files_need = if s.task == TaskKind::File {
        switch_width(p, &files_min) + 16.0
    } else {
        0.0
    };
    s.files_row = s.task == TaskKind::File && switch_width(p, &narrow) + files_need > inner;
    let parts_columns = (s.task == TaskKind::Parts).then(|| PartsColumns::measure(p, inner));
    s.parts.stacked = parts_columns.as_ref().is_some_and(|c| c.stacked);
    let mut g = task_ui::geo_with_rows(r, s.files_row, s.parts.stacked);
    // The first-time sentence of Write them up takes a band of the list's foot (pictures plan 13).
    let whole = crate::sent_card::shows_whole(s);
    if whole {
        g.list.h = (g.list.h - crate::sent_card::WHOLE_H).max(0.0);
    }
    let mut hits: Vec<(Hit, Rect)> = Vec::new();
    draw_backdrop(p, pal, w, h);
    hits.push((Hit::Card, r));
    let footer = draw_dialog_card(p, pal, r);
    let (hover, pressed) = (s.hover, s.pressed);
    let x = r.x + PAD;

    // ---- header ---------------------------------------------------------------------------------
    p.text(
        Face::Semibold,
        17.0,
        x,
        r.y + 30.0,
        "AI task",
        pal.text,
        inner - 130.0,
    );
    let under = match &s.from {
        Some(from) => format!("{from} Read here and sent only to the provider you chose."),
        // The window opens none of them in a tab; other tabs may well be open (finding 17).
        None => task_ui::HEADER_UNDER.to_string(),
    };
    // The line under the title is drawn with the footer's link, which may take its room.
    let add_w = dialog_button_w(p, "Add files\u{2026}");
    let add = Rect::new(r.right() - PAD - add_w, r.y + 19.0, add_w, 30.0);
    draw_dialog_button(
        p,
        pal,
        add,
        "Add\u{2026}",
        false,
        hover == Some(Hit::AddFiles) || s.add_open,
        pressed == Some(Hit::AddFiles),
    );
    hits.push((Hit::AddFiles, add));

    // ---- what to do -----------------------------------------------------------------------------
    // On File them reserve room for the three ways the files go before choosing task labels.
    let labels = if switch_width(p, &full) + files_need <= inner {
        &full
    } else {
        &narrow
    };
    let sw_w = switch_width(p, labels).min(inner);
    let sw = Rect::new(x, g.task.y, sw_w, SEGMENT_H);
    let selected = TaskKind::ALL.iter().position(|k| *k == s.task);
    let hovered = TaskKind::ALL
        .iter()
        .position(|k| hover == Some(Hit::Kind(*k)));
    let segs = draw_segments(p, pal, sw, labels, selected, hovered);
    for (k, seg) in TaskKind::ALL.iter().zip(segs) {
        hits.push((Hit::Kind(*k), seg));
    }
    if s.task == TaskKind::File {
        // THE FILES (pictures plan 4.3, D-209): beside the task, right-aligned in the room the
        // task switch leaves; short words when the full ones do not fit, no caption without
        // room for it.
        use mdedit_core::prefs::FilesGo;
        let room = if s.files_row {
            inner
        } else {
            inner - sw_w - 16.0
        };
        let full = ["Link them", "Copy them in", "Move them in"];
        let short = ["Link", "Copy in", "Move in"];
        let labels: &[&str] = if switch_width(p, &full) <= room {
            &full
        } else if switch_width(p, &short) <= room {
            &short
        } else {
            &files_min
        };
        let fw = switch_width(p, labels).min(room.max(0.0));
        let caption = "THE FILES";
        let cw = p.measure(Face::Semibold, 11.0, caption) + 10.0;
        let y = if s.files_row {
            g.task.y + 44.0
        } else {
            g.task.y
        };
        let left = if s.files_row && fw + cw <= room {
            x + cw
        } else {
            x + inner - fw
        };
        let fr = Rect::new(left, y, fw, SEGMENT_H);
        if fw + cw <= room {
            p.text_right(
                Face::Semibold,
                11.0,
                fr.x - 10.0,
                fr.cy(),
                caption,
                pal.muted,
            );
        }
        let selected = FilesGo::ALL.iter().position(|v| *v == s.files_go);
        let hovered = FilesGo::ALL
            .iter()
            .position(|v| hover == Some(Hit::FilesGo(*v)));
        let segs = draw_segments(p, pal, fr, labels, selected, hovered);
        for (v, seg) in FilesGo::ALL.iter().zip(segs) {
            hits.push((Hit::FilesGo(*v), seg));
        }
    }

    // ---- the instruction ------------------------------------------------------------------------
    let field = g.field;
    let busy = s.busy();
    p.frame(
        field,
        6.0,
        pal.field,
        if busy { pal.line } else { pal.accent },
    );
    // The prompt history's button at the box's right end (D-312): the field is the rest.
    let history_button = (s.history_on && !busy).then(|| {
        Rect::new(
            field.right() - task_ui::HISTORY_BUTTON_W,
            field.y,
            task_ui::HISTORY_BUTTON_W,
            field.h,
        )
    });
    let text_box = match history_button {
        Some(b) => Rect::new(field.x, field.y, b.x - field.x, field.h),
        None => field,
    };
    hits.push((Hit::Field, text_box));
    if let Some(b) = history_button {
        let lit = s.history_open || hover == Some(Hit::HistoryButton);
        if lit {
            p.rbox(b.inset(3.0), 4.0, pal.hover);
        }
        p.fill(Rect::new(b.x, b.y + 6.0, 1.0, b.h - 12.0), pal.line);
        let icon = if s.history_open {
            glyph::UP
        } else {
            glyph::DOWN
        };
        p.icon(
            icon,
            14.0,
            b.cx(),
            b.cy(),
            if lit { pal.text } else { pal.muted },
        );
        hits.push((Hit::HistoryButton, b));
    }
    let colors = FieldColors {
        text: pal.text,
        placeholder: pal.faint,
        selection: pal.selection,
        caret: pal.text,
    };
    let enabled = !busy;
    // While a request is out the field says what it is doing instead of the instruction: the
    // two drawn together read as neither.
    if enabled {
        s.instruction.draw(
            p,
            Rect::new(field.x + 12.0, field.y, text_box.w - 24.0, field.h),
            Face::Ui,
            13.5,
            &colors,
            s.task.placeholder(),
            enabled,
            caret_on && s.focus == crate::task_ui::Focus::Instruction,
        );
    } else {
        // What the request is doing, over the field: the window says it where the instruction was.
        let notes_progress;
        let what = if let Some(a) = &s.asking {
            a.what.as_str()
        } else if let Some(run) = &s.notes_run {
            notes_progress = notes_task::progress(run, &s.via);
            &notes_progress
        } else {
            ""
        };
        let chars = s.asking.as_ref().and_then(task_ui::Asking::chars_back);
        let chars_w = chars
            .as_ref()
            .map_or(0.0, |t| p.measure(Face::Ui, 12.5, t) + 16.0);
        if let Some(chars) = chars {
            p.text_right(
                Face::Ui,
                12.5,
                field.right() - 12.0,
                field.cy(),
                &chars,
                pal.muted,
            );
        }
        p.text(
            Face::Ui,
            12.5,
            field.x + 12.0,
            field.cy(),
            what,
            pal.muted,
            (field.w - 24.0 - chars_w).max(0.0),
        );
    }

    // ---- the saved prompts ----------------------------------------------------------------------
    let prompts = g.prompts;
    p.text(
        Face::Semibold,
        11.0,
        x,
        prompts.y + 8.0,
        "SAVED PROMPTS",
        pal.muted,
        inner,
    );
    let list = Rect::new(prompts.x, prompts.y + 16.0, prompts.w, prompts.h - 16.0);
    if s.prompts.is_empty() && task_ui::examples::of(s.task).is_empty() {
        // Right under its label, and on a second line in a narrow window rather than cut.
        let text = task_ui::prompts_empty(s.task);
        let rows = crate::hunks_ui::wrap(&text, inner, &mut |t| p.measure(Face::Ui, 12.0, t));
        for (k, row) in rows.into_iter().take(2).enumerate() {
            let line = text.get(row).unwrap_or("").trim();
            p.text(
                Face::Ui,
                12.0,
                x,
                list.y + 12.0 + k as f32 * 18.0,
                line,
                pal.faint,
                inner,
            );
        }
    } else if s.prompts.is_empty() {
        // No saved prompt of this kind: the task's examples, a quiet tag at each one's right.
        // The area scrolls when fewer than five fit (a stacked, narrow window).
        let examples = &task_ui::examples::of(s.task)[..task_ui::examples::of(s.task)
            .len()
            .min(task_ui::examples::MAX)];
        let content = examples.len() as f32 * task_ui::EXAMPLE_ROW;
        s.prompt_scroll = s.prompt_scroll.clamp(0.0, (content - list.h).max(0.0));
        let tag_w = p.measure(Face::Ui, 11.0, task_ui::examples::TAG);
        let old = p.clip(list);
        for (k, text) in examples.iter().enumerate() {
            let row = Rect::new(
                list.x,
                list.y + k as f32 * task_ui::EXAMPLE_ROW - s.prompt_scroll,
                list.w,
                task_ui::EXAMPLE_ROW,
            );
            if row.bottom() < list.y || row.y > list.bottom() {
                continue;
            }
            if hover == Some(Hit::Example(k)) {
                p.rbox(row, 4.0, pal.hover);
            }
            p.text(
                Face::Ui,
                12.0,
                row.x + 4.0,
                row.cy(),
                text,
                pal.muted,
                (row.w - tag_w - 24.0).max(0.0),
            );
            p.text_right(
                Face::Ui,
                11.0,
                row.right() - 6.0,
                row.cy(),
                task_ui::examples::TAG,
                pal.faint,
            );
            // Only the part of the row inside the list takes a click: a row scrolled half out
            // gives none over the heading or the destination row (review of #47, 2).
            if let Some(hit) = within(row, list) {
                hits.push((Hit::Example(k), hit));
            }
        }
        p.restore(old);
    } else {
        let content = s.prompts.len() as f32 * task_ui::PROMPT_ROW;
        s.prompt_scroll = s.prompt_scroll.clamp(0.0, (content - list.h).max(0.0));
        let old = p.clip(list);
        for (k, sp) in s.prompts.iter().enumerate() {
            let row = Rect::new(
                list.x,
                list.y + k as f32 * task_ui::PROMPT_ROW - s.prompt_scroll,
                list.w,
                task_ui::PROMPT_ROW,
            );
            if row.bottom() < list.y || row.y > list.bottom() {
                continue;
            }
            let on = s.prompt_sel == Some(k) || hover == Some(Hit::Prompt(k));
            if on {
                p.rbox(row.inset(2.0), 6.0, pal.hover);
            }
            p.text(
                Face::Semibold,
                13.0,
                row.x + 12.0,
                row.y + 15.0,
                &sp.name,
                pal.text,
                row.w - 160.0,
            );
            p.text(
                Face::Ui,
                11.5,
                row.x + 12.0,
                row.y + 31.0,
                &sp.summary(),
                pal.muted,
                row.w - 160.0,
            );
            if let Some(hit) = within(row, list) {
                hits.push((Hit::Prompt(k), hit));
            }
        }
        p.restore(old);
    }

    // ---- where it goes --------------------------------------------------------------------------
    if let Some(cols) = parts_columns {
        draw_parts_controls(p, pal, s, g.dest, cols, &mut hits);
    } else if let Some(field) = s.new_group.as_mut() {
        p.text(
            Face::Semibold,
            11.0,
            x,
            g.dest.y + 12.0,
            "NEW GROUP",
            pal.muted,
            90.0,
        );
        let f = Rect::new(x + 100.0, g.dest.y + 4.0, 260.0, 30.0);
        p.frame(f, 6.0, pal.field, pal.accent);
        hits.push((Hit::NewGroupField, f));
        let colors = FieldColors {
            text: pal.text,
            placeholder: pal.faint,
            selection: pal.selection,
            caret: pal.text,
        };
        field.draw(
            p,
            Rect::new(f.x + 10.0, f.y, f.w - 20.0, f.h),
            Face::Ui,
            13.0,
            &colors,
            "A name for the group",
            true,
            caret_on && s.focus == crate::task_ui::Focus::NewGroup,
        );
        p.text(
            Face::Ui,
            11.5,
            f.right() + 10.0,
            f.cy(),
            "Enter makes it; Esc leaves it.",
            pal.faint,
            (x + inner - f.right() - 20.0).max(0.0),
        );
    } else if s.task == TaskKind::Rewrite {
        p.text(
            Face::Semibold,
            11.0,
            x,
            g.dest.y + 12.0,
            "WHERE IT GOES",
            pal.muted,
            100.0,
        );
        p.text(
            Face::Ui,
            12.5,
            x + 100.0,
            g.dest.y + 16.0,
            "In place: each file is rewritten where it is, and its original goes to AI runs.",
            pal.muted,
            inner - 100.0,
        );
    } else {
        p.text(
            Face::Semibold,
            11.0,
            x,
            g.dest.y + 12.0,
            "WHERE IT GOES",
            pal.muted,
            100.0,
        );
        // Write them up keeps its Options at the row's end (pictures plan 5).
        let options = (s.task == TaskKind::Notes).then(|| {
            let w = dialog_button_w(p, "Options\u{2026}");
            Rect::new(x + inner - w, g.dest.y + 2.0, w, 30.0)
        });
        let row_w = options.map_or(inner, |o| o.x - 12.0 - x);
        let row = task_ui::dest_row(x, row_w, g.dest.y, s.task == TaskKind::File);
        if let Some(o) = options {
            draw_dialog_button(
                p,
                pal,
                o,
                "Options\u{2026}",
                false,
                hover == Some(Hit::Options) || s.options_open,
                pressed == Some(Hit::Options),
            );
            hits.push((Hit::Options, o));
        }
        let button = row.button;
        let open = s.dest_open;
        let fill = if hover == Some(Hit::Dest) || open {
            mix(pal.accent, pal.popup, 0.82)
        } else {
            pal.field
        };
        p.frame(button, 6.0, fill, if open { pal.accent } else { pal.line });
        p.text(
            Face::Ui,
            13.0,
            button.x + 10.0,
            button.cy(),
            &s.dest_text(),
            pal.text,
            button.w - 30.0,
        );
        p.icon(
            glyph::DOWN,
            12.0,
            button.right() - 18.0,
            button.cy(),
            pal.muted,
        );
        hits.push((Hit::Dest, button));

        if let Some(sec) = row.section {
            p.frame(sec, 6.0, pal.field, pal.line);
            hits.push((Hit::Section, sec));
            let colors = FieldColors {
                text: pal.text,
                placeholder: pal.faint,
                selection: pal.selection,
                caret: pal.text,
            };
            s.section.draw(
                p,
                Rect::new(sec.x + 10.0, sec.y, sec.w - 20.0, sec.h),
                Face::Ui,
                12.5,
                &colors,
                "under a section (none)",
                true,
                caret_on && s.focus == crate::task_ui::Focus::Section,
            );
        }
        // The arrow, then the path; each plan deciding has no path.
        let (lead, folder) = match s.dest_folder() {
            Some(path) => ("\u{2192} ", shown(&path)),
            None => match s.dest {
                DestChoice::Decide => ("", "each plan decides".to_string()),
                _ => ("", String::new()),
            },
        };
        // Right-aligned in the room the row leaves it, the path cut from its left so its end
        // (the group's folder, the section's) stays readable; left out with no room.
        if let (false, Some(room)) = (folder.is_empty(), row.folder) {
            let lead_w = p.measure(Face::Ui, 11.5, lead);
            let fit = crate::library_pane::elide_left(p, 11.5, &folder, room.w - lead_w);
            if !fit.is_empty() {
                let text = format!("{lead}{fit}");
                p.text_right(Face::Ui, 11.5, room.right(), room.cy(), &text, pal.faint);
            }
        }
    }

    // ---- what the window says, the width of the card, over the list's foot -------------------
    // Measured before the list, so the list ends above it and scrolls, and no row is drawn
    // under it. What was just done in it first (finding 7), then what stopped Write them up.
    let run_notice = s
        .notes_run
        .as_ref()
        .filter(|_| s.task == TaskKind::Notes)
        .and_then(|run| {
            if let Some(why) = run.fault.as_ref() {
                Some(why.clone())
            } else if let Some(why) = run.arrange_failed.as_ref().filter(|_| !s.busy()) {
                Some(format!(
                    "The notes could not be arranged: {why} What was looked at is kept."
                ))
            } else if let Some((b, why)) = run.failed.first().filter(|_| !s.busy()) {
                Some(format!(
                    "Request {} of {} failed: {why} What was looked at is kept.",
                    b + 1,
                    s.notes_run_requests(run)
                ))
            } else {
                None
            }
        });
    let ask = s.ask_line();
    let stacked = s.ask.is_none() && s.parts.peers.is_some() && inner < 580.0;
    let notice = if ask.is_some() {
        None
    } else {
        s.reading_line().or_else(|| s.notice.clone()).or(run_notice)
    };
    // A notice takes as many lines as its words need, so it is read whole at every width; in a
    // list too low for them all, the last line it has room for is cut.
    let notice_lines = notice
        .as_deref()
        .map(|n| notice_lines(p, n, inner - 22.0))
        .unwrap_or_default();
    let foot_h: f32 = if ask.is_some() {
        if stacked { 58.0 } else { 32.0 }
    } else if notice.is_some() {
        let room = ((g.list.h - NOTICE_H) / NOTICE_LINE).floor().max(0.0) as usize + 1;
        NOTICE_H + notice_lines.len().clamp(1, room).saturating_sub(1) as f32 * NOTICE_LINE
    } else {
        0.0
    };
    // In a list lower than the bar, the bar keeps to the list's top: it is never drawn over the
    // rows above the list (review of the task fixes, 13).
    let whole_list = g.list;
    let foot = Rect::new(
        whole_list.x,
        (whole_list.bottom() - foot_h).max(whole_list.y),
        whole_list.w,
        foot_h.min(whole_list.h.max(0.0)),
    );
    g.list.h = (foot.y - g.list.y).max(0.0);
    s.foot = (foot_h > 0.0).then_some((foot, notice_lines.len()));

    // ---- the files ------------------------------------------------------------------------------
    let rows = task_ui::rows(s);
    let content = task_ui::content_h(&rows);
    s.list.area = g.list;
    s.list.view = g.list.h;
    s.list.content = content;
    s.list.scroll = s.list.scroll.clamp(0.0, s.list.max_scroll());
    hits.push((Hit::Body, g.list));
    let old = p.clip(g.list);
    let mut y = g.list.y + 4.0 - s.list.scroll;
    // The title being typed on a row (F2), drawn over that row once the rows are.
    let mut title_field: Option<Rect> = None;
    for row in &rows {
        match row {
            ListRow::PartsSourceHeading => {
                p.text(
                    Face::Semibold,
                    10.5,
                    g.list.x + PAD,
                    y + GROUP_H / 2.0,
                    if s.ai_on {
                        "TAKEN FROM · SENT WHOLE"
                    } else {
                        "TAKEN FROM · NOT SENT"
                    },
                    pal.muted,
                    g.list.w - 2.0 * PAD,
                );
                y += GROUP_H;
            }
            ListRow::PartsSource(i) => {
                if let Some(f) = s.files.get(*i) {
                    let x = g.list.x + PAD;
                    p.text(Face::Ui, 13.0, x, y + 12.0, "●", pal.accent, 18.0);
                    p.text(
                        Face::Ui,
                        13.0,
                        x + 24.0,
                        y + 12.0,
                        &f.name,
                        pal.text,
                        inner - 24.0,
                    );
                    let size = format!(
                        "{} · {}",
                        task_ui::size_text(f.size),
                        crate::import_ui::count(s.parts.source_lines, "line", "lines")
                    );
                    p.text(
                        Face::Ui,
                        11.5,
                        x + 24.0,
                        y + 26.0,
                        &size,
                        pal.muted,
                        inner - 24.0,
                    );
                }
                y += ROW_H;
            }
            ListRow::Heading(kind) => {
                if y + GROUP_H > g.list.y && y < g.list.bottom() {
                    p.text(
                        Face::Semibold,
                        10.5,
                        g.list.x + PAD,
                        y + GROUP_H / 2.0,
                        if *kind == FileKind::Picture && s.task == TaskKind::Notes {
                            notes_task::pictures_heading(s.notes.strip, s.ai_on)
                        } else if *kind == FileKind::Text && s.task == TaskKind::Notes && !s.ai_on {
                            "TEXT \u{00B7} NOT USED WITH THE AI OFF"
                        } else if *kind == FileKind::Text && s.task == TaskKind::Parts && !s.ai_on {
                            "FILED INTO · NOT SENT"
                        } else if *kind == FileKind::Text
                            && s.task == TaskKind::Parts
                            && s.parts.source().is_some()
                            && s.count() == 0
                        {
                            crate::task_ui::parts_state::NOTHING_TICKED
                        } else if *kind == FileKind::Text
                            && s.parts
                                .pending
                                .as_ref()
                                .is_some_and(|r| r.request.headings_only)
                        {
                            "FILED INTO · ONLY THE HEADINGS ARE SENT"
                        } else {
                            kind.heading(s.task)
                        },
                        pal.muted,
                        g.list.w - 2.0 * PAD,
                    );
                }
                y += GROUP_H;
            }
            ListRow::Placed => {
                if y + GROUP_H > g.list.y && y < g.list.bottom() {
                    p.text(
                        Face::Semibold,
                        10.5,
                        g.list.x + PAD,
                        y + GROUP_H / 2.0,
                        "PLACED \u{00B7} WHAT EACH BECOMES",
                        pal.muted,
                        g.list.w - 2.0 * PAD,
                    );
                }
                y += GROUP_H;
            }
            ListRow::NotSent => {
                if y + GROUP_H > g.list.y && y < g.list.bottom() {
                    p.fill(
                        Rect::new(g.list.x + 1.0, y + GROUP_H - p.px(), g.list.w - 2.0, p.px()),
                        pal.popup_line,
                    );
                    p.text(
                        Face::Semibold,
                        10.5,
                        g.list.x + PAD,
                        y + GROUP_H / 2.0,
                        if s.answers.is_empty() {
                            "LEFT OUT \u{00B7} EACH ROW SAYS WHY"
                        } else {
                            "NOT SENT \u{00B7} EACH ROW SAYS WHY"
                        },
                        pal.muted,
                        g.list.w - 2.0 * PAD,
                    );
                }
                y += GROUP_H;
            }
            ListRow::Unplaced => {
                if y + GROUP_H > g.list.y && y < g.list.bottom() {
                    p.fill(
                        Rect::new(g.list.x + 1.0, y + GROUP_H - p.px(), g.list.w - 2.0, p.px()),
                        pal.popup_line,
                    );
                    p.text(
                        Face::Semibold,
                        10.5,
                        g.list.x + PAD,
                        y + GROUP_H / 2.0,
                        "NOT PLACED \u{00B7} THE MODEL DID NOT SAY WHERE THEY GO",
                        pal.muted,
                        g.list.w - 2.0 * PAD,
                    );
                }
                y += GROUP_H;
            }
            ListRow::Picture(i) => {
                draw_picture_row(p, pal, s, *i, y, g.list, &mut hits);
                y += PICTURE_ROW_H;
            }
            ListRow::File(i) => {
                let f = &s.files[*i];
                let row = Rect::new(g.list.x + 8.0, y + 1.0, g.list.w - 16.0, ROW_H - 2.0);
                if row.bottom() > g.list.y && row.y < g.list.bottom() {
                    if hover == Some(Hit::File(*i)) {
                        p.rbox(row, 5.0, mix(pal.popup, pal.text, 0.05));
                    }
                    let reason = s.reason_of(*i);
                    // The same bytes (D-332): on File them, the row of a file whose bytes are an
                    // earlier row's says so at the foot of its line, greyed with the line.
                    let same = if s.task == TaskKind::File {
                        s.same_as_of(*i)
                    } else {
                        None
                    };
                    let enabled = reason.is_none() && !f.done && !busy;
                    let tick_at = Rect::new(row.x + 12.0, row.cy() - 8.0, 16.0, 16.0);
                    draw_tick(
                        p,
                        pal,
                        tick_at,
                        Tick {
                            on: (f.ticked && reason.is_none()) || f.done,
                            enabled,
                            focused: false,
                        },
                    );
                    hits.push((Hit::File(*i), row));
                    let name_x = tick_at.right() + 12.0;
                    // Where it goes, on the plan face and after the answers.
                    let mut dest = if f.done {
                        "written".to_string()
                    } else if s.planned {
                        match (f.title.as_ref(), f.sections.first()) {
                            (Some(t), Some(sec)) => format!("{t} \u{2192} {sec}"),
                            (Some(t), None) => t.clone(),
                            (None, Some(sec)) => format!("\u{2192} {sec}"),
                            (None, None) if s.was_sent(*i) => "not placed".to_string(),
                            (None, None) => String::new(),
                        }
                    } else if f.kind == FileKind::Other {
                        if reason.is_some() {
                            String::new()
                        } else {
                            "linked by name".to_string()
                        }
                    } else {
                        String::new()
                    };
                    let titled = s.can_edit_title(*i);
                    let field_w = s
                        .title_edit
                        .as_ref()
                        .filter(|e| e.row == *i)
                        .map(|_| (row.w * 0.5).clamp(160.0, 360.0));
                    let right = row.right() - 12.0;
                    let title_room = row.w * 0.5;
                    let mut dest_w = if dest.is_empty() {
                        0.0
                    } else {
                        p.measure(Face::Ui, 11.5, &dest)
                    };
                    if titled && dest_w > title_room {
                        dest = p.elide(Face::Ui, 11.5, &dest, title_room);
                        dest_w = p.measure(Face::Ui, 11.5, &dest);
                    }
                    // On File them's plan the second line may run up to where the title at the
                    // right begins: a copy's name or a refusal is read whole where it fits. Where
                    // it does not, the title goes up to the name's line and the second line has
                    // the row's whole width (phase 5).
                    let plan_row = s.planned && s.task == TaskKind::File && !f.done;
                    let copy_name = s.copy_name(*i);
                    let copy_note = if plan_row { s.copy_note(*i) } else { None };
                    let named = copy_note.zip(task_ui::copy_name_note(copy_name));
                    let place = if let Some(w) = f.with {
                        let target = s
                            .files
                            .get(w)
                            .map(|t| t.title.as_deref().unwrap_or(&t.name))
                            .unwrap_or_default();
                        Some(format!("with {target}"))
                    } else if !f.sections.is_empty() {
                        Some(format!("in {}", f.sections.join(" \u{203A} ")))
                    } else if s.planned && f.title.is_some() {
                        Some("in the group".to_string())
                    } else {
                        None
                    };
                    let refused =
                        plan_row && matches!(copy_name, task_ui::CopyName::Refused { .. });
                    let beside = if plan_row {
                        // The editor can be wider than the text it covers.
                        let occupied = field_w.map_or(dest_w, |w| w + 4.0);
                        let spare = right - name_x - occupied;
                        if occupied == 0.0 { spare } else { spare - 14.0 }
                    } else {
                        (row.w - 260.0).max(80.0)
                    };
                    let whole = if refused {
                        reason.clone()
                    } else {
                        named
                            .as_ref()
                            .zip(place.as_ref())
                            .map(|((note, name), place)| format!("{place} \u{00B7} {note} {name}"))
                    };
                    let lift = (field_w.is_some() || !dest.is_empty())
                        && whole.is_some_and(|t| p.measure(Face::Ui, 11.0, &t) > beside);
                    let sub_room = if lift { right - name_x } else { beside };
                    // With the title lifted to its line, the name keeps clear of it.
                    let name_room = (row.w - 260.0).max(80.0);
                    let name_room = if lift {
                        name_room.min(beside)
                    } else {
                        name_room
                    };
                    p.text(
                        Face::Ui,
                        13.0,
                        name_x,
                        row.y + 12.0,
                        &f.name,
                        if enabled || f.done {
                            pal.text
                        } else {
                            pal.muted
                        },
                        name_room,
                    );
                    let sub = if let Some(why) = &reason {
                        with_same(why.clone(), same)
                    } else if s.task == TaskKind::Parts {
                        task_ui::size_text(f.size)
                    } else if let Some(place) = place {
                        let sub = match (named, copy_note) {
                            (Some((note, name)), _) => named_sub(p, &place, note, &name, sub_room),
                            (None, Some(note)) if f.with.is_none() => {
                                format!("{place} \u{00B7} {note}")
                            }
                            _ => place,
                        };
                        with_same(sub, same)
                    } else if s.planned && !s.was_sent(*i) {
                        with_same(s.left_out_note().to_string(), same)
                    } else if s.planned {
                        with_same("not placed".to_string(), same)
                    } else if f.done {
                        with_same("written".to_string(), same)
                    } else if f.kind == FileKind::Text {
                        // The mark takes the place of "read and sent": it says more about the
                        // same file, and the row keeps its room in a narrow window (D-332).
                        match same {
                            Some(name) => {
                                format!(
                                    "{} \u{00B7} the same as {name}",
                                    task_ui::size_text(f.size)
                                )
                            }
                            None => {
                                format!("{} \u{00B7} read and sent", task_ui::size_text(f.size))
                            }
                        }
                    } else {
                        with_same(task_ui::size_text(f.size), same)
                    };
                    p.text(
                        Face::Ui,
                        11.0,
                        name_x,
                        row.y + 26.0,
                        &sub,
                        if reason.is_some() {
                            pal.faint
                        } else {
                            pal.muted
                        },
                        sub_room,
                    );
                    // On the plan a row's title is typed anew by a click on it, as by F2.
                    if let Some(fw) = field_w {
                        // Over the title's place: its own line when it was lifted, so the
                        // second line stays in sight below it.
                        let (fy, fh) = if lift {
                            (row.y + 1.0, 21.0)
                        } else {
                            (row.y + 4.0, row.h - 8.0)
                        };
                        if fy < g.list.bottom() && fy + fh > g.list.y {
                            title_field = Some(Rect::new(row.right() - 8.0 - fw, fy, fw, fh));
                        }
                    } else if !dest.is_empty() {
                        let lit = titled && hover == Some(Hit::Title(*i));
                        let dest_y = if lift { row.y + 12.0 } else { row.cy() };
                        p.text(
                            Face::Ui,
                            11.5,
                            right - dest_w,
                            dest_y,
                            &dest,
                            if f.done || lit { pal.accent } else { pal.muted },
                            f32::INFINITY,
                        );
                        if titled {
                            let (ty, th) = if lift {
                                (row.y + 3.0, 18.0)
                            } else {
                                (row.y + 3.0, row.h - 6.0)
                            };
                            hits.push((
                                Hit::Title(*i),
                                Rect::new(right - 4.0 - dest_w, ty, dest_w + 8.0, th),
                            ));
                        }
                    }
                }
                y += ROW_H;
            }
        }
    }
    let title_caret = caret_on && s.focus == crate::task_ui::Focus::Title;
    if let (Some(frame), Some(edit)) = (title_field, s.title_edit.as_mut()) {
        p.frame(frame, 5.0, pal.field, pal.accent);
        let colors = FieldColors {
            text: pal.text,
            placeholder: pal.faint,
            selection: pal.selection,
            caret: pal.text,
        };
        edit.field.draw(
            p,
            Rect::new(frame.x + 8.0, frame.y, frame.w - 16.0, frame.h),
            Face::Ui,
            task_ui::TITLE_FIELD_SIZE,
            &colors,
            "the file's own title",
            true,
            title_caret,
        );
        hits.push((Hit::TitleField, frame));
    } else if s.title_edit.is_some() {
        // The draft can still be kept or cancelled by keyboard. Its hidden field holds no press.
        s.field_inputs[3].cancel();
    }
    p.restore(old);
    if let Some((track, thumb)) = s.list.bar() {
        draw_scrollbar(
            p,
            pal,
            track,
            thumb,
            hover == Some(Hit::Track) || s.list.bar.held().is_some(),
        );
        hits.push((Hit::Track, track));
        hits.push((Hit::Thumb, thumb));
    }
    if s.files.is_empty() {
        p.text_center(
            Face::Ui,
            13.0,
            Rect::new(g.list.x, g.list.y + 40.0, g.list.w, 24.0),
            "Add\u{2026} a file, or drop files here from File Explorer.",
            pal.faint,
        );
    }

    // ---- the line over the list's foot, measured above ------------------------------------------
    if let Some(ask) = ask {
        // A folder add of more than ASK_FILES files asks first, where the window says things
        // (D-249): the question, then its two buttons. Nothing is in the window yet.
        let bar = foot;
        p.fill(bar, pal.popup);
        p.fill(Rect::new(bar.x, bar.y, bar.w, p.px()), pal.popup_line);
        if bar.h >= 16.0 {
            let add_label = "Add them";
            let leave_label = "Leave them out";
            let aw = dialog_button_w(p, add_label);
            let lw = dialog_button_w(p, leave_label);
            let bh = 24.0_f32.min(bar.h - 6.0);
            let by = if stacked {
                bar.bottom() - bh - 5.0
            } else {
                bar.cy() - bh / 2.0
            };
            let add = Rect::new(bar.right() - 8.0 - aw, by, aw, bh);
            let leave = Rect::new(add.x - 8.0 - lw, by, lw, bh);
            let ty = if stacked { bar.y + 16.0 } else { bar.cy() };
            p.icon(glyph::WARN, 13.0, x + 7.0, ty, pal.muted);
            let room = if stacked {
                inner - 22.0
            } else {
                (leave.x - 12.0 - (x + 22.0)).max(0.0)
            };
            p.text(Face::Ui, 12.0, x + 22.0, ty, &ask, pal.text, room);
            draw_dialog_button(
                p,
                pal,
                leave,
                leave_label,
                false,
                hover == Some(Hit::AskLeave),
                pressed == Some(Hit::AskLeave),
            );
            draw_dialog_button(
                p,
                pal,
                add,
                add_label,
                true,
                hover == Some(Hit::AskAdd),
                pressed == Some(Hit::AskAdd),
            );
            hits.push((Hit::AskLeave, leave));
            hits.push((Hit::AskAdd, add));
        }
    } else if let Some(notice) = notice {
        let bar = foot;
        p.fill(bar, pal.popup);
        p.fill(Rect::new(bar.x, bar.y, bar.w, p.px()), pal.popup_line);
        // Too low for a line of text, the bar is a band only (Fable's second review, 2).
        if bar.h >= 16.0 {
            let first = bar.y + NOTICE_H / 2.0;
            p.icon(glyph::WARN, 13.0, x + 7.0, first, pal.muted);
            let shown = ((bar.h - NOTICE_H) / NOTICE_LINE).round().max(0.0) as usize + 1;
            let last = notice_lines.len().min(shown);
            for (k, range) in notice_lines.iter().take(last).enumerate() {
                // The last line there is room for takes the rest of the words, cut at its end.
                let line = if k + 1 == last {
                    notice.get(range.start..).unwrap_or_default()
                } else {
                    notice.get(range.clone()).unwrap_or_default()
                };
                p.text(
                    Face::Ui,
                    12.0,
                    x + 22.0,
                    first + k as f32 * NOTICE_LINE,
                    line.trim(),
                    pal.text,
                    inner - 22.0,
                );
            }
        }
    }

    // ---- footer --------------------------------------------------------------------------------
    let ai_off = s.task.needs_ai() && !s.ai_on;
    let parts = s.task == TaskKind::Parts && !ai_off;
    let mut bx = r.right() - PAD;
    let notes = s.task == TaskKind::Notes;
    let run = s.notes_run.as_ref().filter(|_| notes);
    // Write them up: Stop while it looks or arranges; after a failed look, "Try it again", and
    // "Go on with N" beside it; when the model reads no pictures, the settings.
    let stopping = busy;
    let failed = run.filter(|r| !stopping && !r.failed.is_empty());
    let arrange_failed = run.is_some_and(|r| !stopping && r.arrange_failed.is_some());
    let fault = run.and_then(|r| r.fault.clone()).filter(|_| !stopping);
    let notes_blocked = if notes { s.notes_blocked() } else { None };
    // No file, or no group for the plan face: the button is off and the footer says why.
    let primary_blocked = s.primary_blocked();
    let primary_enabled = !s.filing
        && if stopping {
            true
        } else {
            !ai_off
                && primary_blocked.is_none()
                && !busy
                && !s.has_offer()
                && !waiting
                && (notes_blocked.is_none() || !s.ai_on)
        };
    let label = if ai_off {
        "The AI connection is off".to_string()
    } else if stopping {
        "Stop".to_string()
    } else if failed.is_some() || arrange_failed {
        "Try it again".to_string()
    } else {
        s.primary_label()
    };
    let primary_hit = if failed.is_some() || arrange_failed {
        Hit::TryAgain
    } else {
        Hit::Primary
    };
    let pw = dialog_button_w(p, &label);
    // File its parts' first line: the source, the count and the size, or why it cannot start.
    let parts_line = (parts && s.blocked.is_none()).then(|| {
        primary_blocked
            .clone()
            .filter(|_| !stopping)
            .unwrap_or_else(|| s.summary())
    });
    // It sits beside the buttons, as every task's does, when it fits there. A longer one has the
    // footer's whole first row, and the buttons and the provider share the second.
    let cw = dialog_button_w(p, "Cancel");
    let link_w = p.measure(Face::Ui, 12.5, "Show what is sent");
    let beside = r.right() - PAD - (pw + 10.0 + cw + 16.0 + link_w) - x - 12.0;
    let two_rows = parts_line
        .as_deref()
        .is_some_and(|l| p.measure(Face::Semibold, 12.0, l) > beside);
    let by = if two_rows {
        footer.y + 27.0
    } else {
        footer.y + (DIALOG_FOOTER - 32.0) / 2.0
    };
    bx -= pw;
    let primary = Rect::new(bx, by, pw, 32.0);
    if primary_enabled {
        draw_dialog_button(
            p,
            pal,
            primary,
            &label,
            true,
            hover == Some(primary_hit),
            pressed == Some(primary_hit),
        );
        hits.push((primary_hit, primary));
    } else {
        draw_dialog_button_disabled(p, pal, primary, &label, true);
        if !s.filing && !ai_off && s.task != TaskKind::Parts && s.blocked.is_none() {
            // Off, it still takes a click: on the plan face the click says in the window what is
            // missing (a group, a placed file); with no file it does nothing. The footer says
            // why either way.
            hits.push((Hit::Primary, primary));
        }
    }
    bx -= 10.0;
    let go_on = if arrange_failed {
        // With text files only, or no picture looked at, there is no picture to make a note of.
        let looked = s
            .notes_parts()
            .0
            .into_iter()
            .any(|i| run.is_some_and(|r| r.look(i).is_some()));
        looked.then(|| "One note per picture instead".to_string())
    } else {
        // Going on with nothing to make notes of is not offered: "Try it again" is the way.
        failed
            .filter(|run| run.can_go_on())
            .map(|run| run.go_on_label())
    };
    if let Some(go_on) = go_on {
        let w = dialog_button_w(p, &go_on);
        bx -= w;
        let b = Rect::new(bx, by, w, 32.0);
        draw_dialog_button(
            p,
            pal,
            b,
            &go_on,
            false,
            hover == Some(Hit::GoOn),
            pressed == Some(Hit::GoOn),
        );
        hits.push((Hit::GoOn, b));
        bx -= 10.0;
    }
    if ai_off || fault.is_some() {
        let w = dialog_button_w(p, "Open AI settings");
        bx -= w;
        let b = Rect::new(bx, by, w, 32.0);
        draw_dialog_button(
            p,
            pal,
            b,
            "Open AI settings",
            false,
            hover == Some(Hit::OpenSettings),
            pressed == Some(Hit::OpenSettings),
        );
        hits.push((Hit::OpenSettings, b));
        bx -= 10.0;
    }
    bx -= cw;
    let cancel = Rect::new(bx, by, cw, 32.0);
    if s.filing {
        draw_dialog_button_disabled(p, pal, cancel, "Cancel", false);
    } else {
        draw_dialog_button(
            p,
            pal,
            cancel,
            "Cancel",
            false,
            hover == Some(Hit::Cancel),
            pressed == Some(Hit::Cancel),
        );
        hits.push((Hit::Cancel, cancel));
    }
    bx -= 16.0;
    // "Show what is sent", a link at the left of the buttons; in the header, left of Add…,
    // when the buttons leave the footer too little room for it and the summary (finding 20).
    let in_footer = bx - link_w - 12.0 >= x + 140.0;
    let link = if in_footer {
        Rect::new(bx - link_w, by, link_w + 12.0, 32.0)
    } else {
        Rect::new(add.x - 12.0 - link_w - 12.0, add.y, link_w + 12.0, 30.0)
    };
    p.text(
        Face::Ui,
        12.5,
        link.x + 6.0,
        link.cy(),
        "Show what is sent",
        if hover == Some(Hit::ShowSent) {
            pal.accent
        } else {
            mix(pal.accent, pal.text, 0.25)
        },
        link.w,
    );
    if !s.filing {
        hits.push((Hit::ShowSent, link));
    }
    // The line under the title, up to the link when the link is in the header, else up to Add…;
    // in words short enough to be read whole when the long ones would be cut (review of the
    // task fixes, 12).
    let under_room = if in_footer {
        add.x - x - 12.0
    } else {
        link.x - x - 4.0
    };
    // With the Add menu open, the line stops short of it too, in shorter words rather than
    // running under it (Fable's second review, 1).
    let under_room = if s.add_open {
        under_room.min(add.right() - ADD_MENU_W - 8.0 - x)
    } else {
        under_room
    }
    .max(0.0);
    let under = if s.from.is_none() {
        let shorter = [
            under.as_str(),
            "Read where they are, sent only to your provider.",
            "Sent only to the provider you chose.",
            "Sent only to your provider.",
        ];
        shorter
            .iter()
            .find(|t| p.measure(Face::Ui, 12.5, t) <= under_room)
            .or(shorter.last())
            .map_or_else(String::new, |t| t.to_string())
    } else {
        under
    };
    p.text(Face::Ui, 12.5, x, r.y + 50.0, &under, pal.muted, under_room);
    // What goes and what it costs, and why it cannot, at the left.
    let room = if in_footer {
        (link.x - x - 12.0).max(0.0)
    } else {
        (bx - x).max(0.0)
    };
    let (note_y, note_room) = if ai_off {
        // The disabled task has no request to count. Use the width below the buttons for
        // the explanation rather than squeezing it into the space beside them.
        (footer.bottom() - 10.0, inner)
    } else if two_rows {
        (by + 16.0, room)
    } else {
        (footer.cy() + 9.0, room)
    };
    let moving = s.task == TaskKind::File && s.files_go == mdedit_core::prefs::FilesGo::Move;
    let note = if ai_off {
        edit_off_note(p, note_room).to_string()
    } else if s.task == TaskKind::Parts && s.blocked.is_some() {
        "Nothing was written.".to_string()
    } else if let Some(why) = &s.blocked {
        why.clone()
    } else if parts && !stopping && primary_blocked.is_some() {
        String::new()
    } else if let Some(why) = primary_blocked.as_ref().filter(|_| !stopping) {
        why.clone()
    } else if fault.is_some() {
        "Choose a model that reads pictures in Settings \u{203A} AI.".to_string()
    } else if let Some(run) = failed {
        s.notes_failed_note(run)
    } else if let Some(why) = notes_blocked.as_ref().filter(|_| s.ai_on) {
        why.clone()
    } else if notes && s.ai_on && s.notes_parts().0.is_empty() {
        format!("{} \u{00B7} sent to it, no picture", s.via)
    } else if notes && s.ai_on {
        format!("{} \u{00B7} the pictures themselves are sent", s.via)
    } else if notes {
        "The AI is off: the notes are made here, and nothing is sent.".to_string()
    } else if moving {
        task_ui::MOVE_WARNING.to_string()
    } else if s.task == TaskKind::Parts && !stopping && s.parts_ready_for_setup() {
        if s.parts.take {
            "Nothing written · Take the lines out"
        } else {
            "Nothing written · Leave it whole"
        }
        .to_string()
    } else {
        format!(
            "{} \u{00B7} {}",
            s.via,
            if s.asks_ai() {
                "sent to it"
            } else {
                "no request"
            }
        )
    };
    // A line alone in its row is centred on the buttons, as a pair is.
    let note_y = if !ai_off && !two_rows && parts && (note.is_empty() || parts_line.is_none()) {
        footer.cy()
    } else {
        note_y
    };
    if let Some(line) = parts_line.as_deref().filter(|_| two_rows) {
        p.text(
            Face::Semibold,
            12.0,
            x,
            footer.y + 13.0,
            line,
            pal.text,
            inner,
        );
    } else if !ai_off {
        let alone = parts && note.is_empty();
        if let Some(line) = parts_line.as_deref().or((!parts).then_some("")) {
            let summary;
            let line = if parts {
                line
            } else {
                summary = s.summary();
                &summary
            };
            let y = if alone {
                footer.cy()
            } else {
                footer.cy() - 8.0
            };
            p.text(Face::Semibold, 12.0, x, y, line, pal.text, room);
        }
    }
    p.text(
        Face::Ui,
        11.0,
        x,
        note_y,
        &note,
        if moving && s.blocked.is_none() {
            pal.text
        } else if s.blocked.is_some()
            || (primary_blocked.is_some() && !stopping)
            || ai_off
            || fault.is_some()
            || failed.is_some()
            || (notes_blocked.is_some() && s.ai_on)
        {
            pal.faint
        } else {
            pal.muted
        },
        note_room,
    );
    if s.task == TaskKind::Parts
        && let Some(why) = s.blocked.as_deref()
    {
        let width = g.list.w - 2.0 * PAD;
        let lines = crate::hunks_ui::wrap(why, width, &mut |t| p.measure(Face::Ui, 12.0, t));
        let band_h = (lines.len().min(3) as f32 * 16.0 + 12.0).min(whole_list.h);
        let bar = Rect::new(
            whole_list.x,
            whole_list.bottom() - band_h,
            whole_list.w,
            band_h,
        );
        p.fill(bar, pal.popup);
        p.fill(Rect::new(bar.x, bar.y, bar.w, p.px()), pal.popup_line);
        let old = p.clip(bar);
        for (i, range) in lines.into_iter().take(3).enumerate() {
            p.text(
                Face::Ui,
                12.0,
                x,
                bar.y + 14.0 + i as f32 * 16.0,
                why.get(range).unwrap_or_default().trim(),
                pal.text,
                width,
            );
        }
        p.restore(old);
    }

    // ---- once ever: a picture is sent whole, above the button --------------------------------
    if whole {
        let band = Rect::new(
            x,
            whole_list.bottom() + 2.0,
            inner,
            crate::sent_card::WHOLE_H,
        );
        let text_w = p.measure(Face::Semibold, 12.0, crate::sent_card::WHOLE);
        let right = band.right().min(primary.right());
        let left = (right - text_w).max(band.x + 18.0);
        p.icon(glyph::WARN, 13.0, left - 11.0, band.cy(), pal.muted);
        p.text(
            Face::Semibold,
            12.0,
            left,
            band.cy(),
            crate::sent_card::WHOLE,
            pal.text,
            right - left,
        );
    }

    // The menus and Options last, over the notice, the footer and the line under the title
    // (drawn with the footer's link), so nothing is drawn over them and their hits come first
    // (finding 15; Fable's second review, 1).
    if s.dest_open {
        draw_dest_menu(p, pal, s, &mut hits, hover);
    }
    if s.add_open {
        draw_add_menu(p, pal, s, add, &mut hits, hover);
    }
    if s.options_open && s.task == TaskKind::Notes {
        draw_options(p, pal, s, &mut hits, hover);
    }
    if s.history_open && history_button.is_some() {
        let mut place = task_ui::history_place(field, s.history.len(), s.history_top, s.win.1);
        // A new number of lines (the window resized, or the list just opened) keeps the keys'
        // line in view; the wheel alone may scroll it out.
        if place.rows != s.history_rows
            && let Some(k) = s.history_sel
        {
            place.first = task_ui::history_keep(place.first, k, place.rows);
        }
        s.history_top = place.first;
        s.history_rows = place.rows;
        draw_history(p, pal, s, place, &mut hits, hover);
    }
    let picker_room = Rect::new(r.x + 6.0, r.y + 6.0, r.w - 12.0, g.footer.y - r.y - 12.0);
    mdshared_ui::dropdown::draw_dropdown_menu(p, pal, &mut s.parts.picker, picker_room);
    for input in &mut *s.field_inputs {
        input.draw_menu(p, pal, r.inset(6.0));
    }

    s.hits = hits;
    s.caret_on = caret_on;

    // ---- "What is sent", over the window ----------------------------------------------------------
    if let Some(card) = s.sent.as_mut() {
        crate::sent_card_draw::draw(p, pal, card, &s.files, w, h);
    }
}

const SOURCE_MODES: [&str; 2] = ["Take the lines out", "Leave it whole"];

struct PartsColumns {
    take_from: f32,
    source: f32,
    modes: f32,
    stacked: bool,
}

impl PartsColumns {
    fn measure(p: &mut Painter, inner: f32) -> Self {
        let take_from = p.measure(Face::Semibold, 11.0, "TAKE FROM") + 10.0;
        let source = p.measure(Face::Semibold, 11.0, "THE SOURCE") + 10.0;
        let modes = switch_width(p, &SOURCE_MODES);
        let stacked = inner - take_from - source - modes - 12.0 < 160.0;
        Self {
            take_from,
            source,
            modes,
            stacked,
        }
    }
}

fn draw_parts_controls(
    p: &mut Painter,
    pal: &Palette,
    s: &mut TaskScreen,
    row: Rect,
    cols: PartsColumns,
    hits: &mut Vec<(Hit, Rect)>,
) {
    use mdshared_ui::dropdown::{self, Look};
    let label_w = if cols.stacked {
        cols.take_from.max(cols.source)
    } else {
        cols.take_from
    };
    let field_x = row.x + label_w;
    let rest = if cols.stacked {
        0.0
    } else {
        cols.source + cols.modes + 12.0
    };
    let field_w = (row.w - label_w - rest).clamp(0.0, 240.0);
    let field = Rect::new(field_x, row.y + 2.0, field_w, dropdown::DROPDOWN_H);
    let (mode_x, mode_y) = if cols.stacked {
        (row.x, field.y + 36.0)
    } else {
        (field.right() + 12.0, field.y)
    };
    let mode_label = if cols.stacked { label_w } else { cols.source };
    let modes = Rect::new(mode_x + mode_label, mode_y, cols.modes, SEGMENT_H);
    p.text(
        Face::Semibold,
        11.0,
        row.x,
        field.cy(),
        "TAKE FROM",
        pal.muted,
        label_w,
    );
    p.text(
        Face::Semibold,
        11.0,
        mode_x,
        modes.cy(),
        "THE SOURCE",
        pal.muted,
        mode_label,
    );
    s.parts.picker.set_field(field);
    dropdown::draw_dropdown(
        p,
        pal,
        field,
        &s.parts.picker,
        Look {
            hovered: s.hover == Some(Hit::PartsSource),
            focused: s.parts.key_focus && s.focus == task_ui::Focus::TakeFrom,
            disabled: s.busy(),
        },
    );
    hits.push((Hit::PartsSource, field));
    let hover = match s.hover {
        Some(Hit::PartsTake(true)) => Some(0),
        Some(Hit::PartsTake(false)) => Some(1),
        _ => None,
    };
    let selected = Some(usize::from(!s.parts.take));
    if s.parts.key_focus && s.focus == task_ui::Focus::SourceMode && !s.busy() {
        mdshared_ui::focus::draw_ring(p, pal, modes, 6.0);
    }
    let rects = draw_segments(p, pal, modes, &SOURCE_MODES, selected, hover);
    hits.extend(
        [true, false]
            .into_iter()
            .zip(rects)
            .map(|(take, r)| (Hit::PartsTake(take), r)),
    );
}

/// A picture's row on Write them up: its tick, its thumbnail as the engine made it, its name, what
/// the model said of it (or its own pixels and size), and at the right what is sent.
fn draw_picture_row(
    p: &mut Painter,
    pal: &Palette,
    s: &TaskScreen,
    i: usize,
    y: f32,
    list: Rect,
    hits: &mut Vec<(Hit, Rect)>,
) {
    let Some(f) = s.files.get(i) else { return };
    let row = Rect::new(list.x + 8.0, y + 1.0, list.w - 16.0, PICTURE_ROW_H - 2.0);
    if row.bottom() <= list.y || row.y >= list.bottom() {
        return;
    }
    let hover = s.hover;
    if hover == Some(Hit::File(i)) {
        p.rbox(row, 5.0, mix(pal.popup, pal.text, 0.05));
    }
    let reason = s.reason_of(i);
    let enabled = reason.is_none() && !f.done && !s.busy();
    let tick_at = Rect::new(row.x + 12.0, row.cy() - 8.0, 16.0, 16.0);
    draw_tick(
        p,
        pal,
        tick_at,
        Tick {
            on: (f.ticked && reason.is_none()) || f.done,
            enabled,
            focused: false,
        },
    );
    hits.push((Hit::File(i), row));
    let thumb = Rect::new(tick_at.right() + 12.0, row.cy() - THUMB / 2.0, THUMB, THUMB);
    draw_thumb(p, pal, thumb, f.thumb.as_ref());
    let name_x = thumb.right() + 12.0;
    let right_w = 250.0;
    let text_w = (row.right() - 12.0 - right_w - name_x).max(80.0);
    let run = s.notes_run.as_ref();
    let look = run.and_then(|r| r.look(i));
    p.text(
        Face::Ui,
        13.0,
        name_x,
        row.y + 17.0,
        &f.name,
        if enabled || f.done || s.busy() {
            pal.text
        } else {
            pal.muted
        },
        text_w,
    );
    let sub = match (&reason, look) {
        (Some(why), _) => why.clone(),
        (None, Some(l)) if !l.says.is_empty() => format!("{}: {}", l.title, l.says),
        (None, Some(l)) => l.title.clone(),
        (None, None) => notes_task::picture_line(f, &f.measure),
    };
    p.text(
        Face::Ui,
        11.0,
        name_x,
        row.y + 34.0,
        &sub,
        if reason.is_some() {
            pal.faint
        } else if look.is_some() {
            pal.text
        } else {
            pal.muted
        },
        text_w,
    );
    let out = run.is_some_and(|r| {
        r.in_flight
            .iter()
            .any(|(_, b)| r.batches.get(*b).is_some_and(|ids| ids.contains(&i)))
    });
    let right = if reason.is_some() {
        String::new()
    } else if !s.ai_on {
        "nothing is sent".to_string()
    } else if out {
        "looking\u{2026}".to_string()
    } else if run.is_some_and(|r| r.failed_at(i)) {
        "not looked at: the request failed".to_string()
    } else if look.is_some() {
        "looked at".to_string()
    } else {
        notes_task::sent_as(&f.measure)
    };
    if !right.is_empty() {
        let right = p.elide(Face::Ui, 11.5, &right, right_w);
        p.text_right(
            Face::Ui,
            11.5,
            row.right() - 12.0,
            row.cy(),
            &right,
            if matches!(f.measure, Measure::Waiting) || out {
                pal.faint
            } else {
                pal.muted
            },
        );
    }
}

/// A thumbnail in its square, kept to its shape on the field's colour; an empty square while
/// there is none (measuring, or a GIF the engine makes none of). Drawn through a bitmap of its
/// own so the list's clip holds for it.
pub(crate) fn draw_thumb(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    thumb: Option<&(Vec<u8>, u32, u32)>,
) {
    p.frame(r, 4.0, pal.field, pal.line);
    let Some((rgba, w, h)) = thumb.filter(|t| t.1 > 0 && t.2 > 0) else {
        return;
    };
    let (x0, y0, x1, y1) = p.dev_rect(r.inset(2.0));
    let (dw, dh) = (x1 - x0, y1 - y0);
    if dw <= 0 || dh <= 0 {
        return;
    }
    let fit = (dw as f32 / *w as f32).min(dh as f32 / *h as f32);
    let (iw, ih) = (*w as f32 * fit, *h as f32 * fit);
    let mut bmp = Bitmap::new(dw as u32, dh as u32);
    bmp.clear(pal.field);
    bmp.image(
        rgba,
        *w,
        *h,
        (dw as f32 - iw) / 2.0,
        (dh as f32 - ih) / 2.0,
        iw,
        ih,
    );
    p.blit(&bmp, 0, dh, x0, y0);
}

/// The Options for Write them up (pictures plan 12): How many notes, then seven ticks, each with
/// a line under it. Under the Options button, inside the card.
fn draw_options(
    p: &mut Painter,
    pal: &Palette,
    s: &TaskScreen,
    hits: &mut Vec<(Hit, Rect)>,
    hover: Option<Hit>,
) {
    use crate::notes_task::{HOW_MANY, Tick as Opt, how_many_label};
    let g = task_ui::geo(task_ui::card(s.win.0, s.win.1));
    let width = 440.0;
    // Its lines are 40 px, closer (down to 34) in a window too low for them: it is always
    // drawn whole (finding 15).
    let fixed = 16.0 + 18.0 + SEGMENT_H + 14.0 + 8.0;
    let lines = Opt::ALL.len() as f32;
    let row_h = ((s.win.1 - 16.0 - fixed) / lines).clamp(34.0, 40.0);
    let h = fixed + row_h * lines;
    // Under the button while the card has room for it; else as high as the card lets it go,
    // not above the header; and in a low window inside the window, whatever the card.
    let card = task_ui::card(s.win.0, s.win.1);
    let r = Rect::new(
        g.dest.right() - width,
        (g.dest.bottom() + 2.0)
            .min(g.footer.y - h - 4.0)
            .max(card.y + task_ui::HEADER_H)
            .min(s.win.1 - 8.0 - h)
            .max(8.0),
        width,
        h,
    );
    p.frame(r, 8.0, pal.popup, pal.popup_line);
    hits.push((Hit::Popover, r));
    let x = r.x + 16.0;
    p.text(
        Face::Semibold,
        11.0,
        x,
        r.y + 22.0,
        "HOW MANY NOTES",
        pal.muted,
        r.w - 32.0,
    );
    let labels: Vec<&str> = HOW_MANY.iter().map(|h| how_many_label(*h)).collect();
    let sw = Rect::new(
        x,
        r.y + 34.0,
        switch_width(p, &labels).min(r.w - 32.0),
        SEGMENT_H,
    );
    let selected = HOW_MANY.iter().position(|h| *h == s.notes.how_many);
    let hovered = HOW_MANY
        .iter()
        .position(|h| hover == Some(Hit::HowMany(*h)));
    let segs = draw_segments(p, pal, sw, &labels, selected, hovered);
    for (h, seg) in HOW_MANY.iter().zip(segs) {
        hits.push((Hit::HowMany(*h), seg));
    }
    let mut y = sw.bottom() + 14.0;
    for t in Opt::ALL {
        let row = Rect::new(r.x + 4.0, y, r.w - 8.0, row_h);
        let enabled = t.enabled(&s.notes);
        if enabled && hover == Some(Hit::Tick(t)) {
            p.rbox(row, 5.0, pal.hover);
        }
        draw_tick(
            p,
            pal,
            Rect::new(x, row.y + 6.0, 16.0, 16.0),
            Tick {
                on: t.on(&s.notes),
                enabled,
                focused: false,
            },
        );
        p.text(
            Face::Ui,
            13.0,
            x + 28.0,
            row.y + 14.0,
            t.label(),
            if enabled { pal.text } else { pal.faint },
            r.w - 60.0,
        );
        p.text(
            Face::Ui,
            11.0,
            x + 28.0,
            row.y + 30.0,
            t.line(),
            pal.faint,
            r.w - 60.0,
        );
        hits.push((Hit::Tick(t), row));
        y += row_h;
    }
}

/// The Add menu under its button (D-207): the open tabs' files, the one in front first, then
/// "Files…". Its rows are hit before anything under them, being pushed last.
/// The part of `r` inside `bounds`, or `None` when nothing of it is: a row of a clipped list
/// takes a click only where it is drawn.
pub(crate) fn within(r: Rect, bounds: Rect) -> Option<Rect> {
    let x = r.x.max(bounds.x);
    let y = r.y.max(bounds.y);
    let right = r.right().min(bounds.right());
    let bottom = r.bottom().min(bounds.bottom());
    (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
}

/// The width of the Add menu, under the right of Add….
const ADD_MENU_W: f32 = 320.0;

fn draw_add_menu(
    p: &mut Painter,
    pal: &Palette,
    s: &TaskScreen,
    button: Rect,
    hits: &mut Vec<(Hit, Rect)>,
    hover: Option<Hit>,
) {
    let row_h = task_ui::ADD_ROW_H;
    let h = row_h * s.add_items.len() as f32 + 8.0;
    let width = ADD_MENU_W;
    let r = Rect::new(button.right() - width, button.bottom() + 4.0, width, h);
    p.frame(r, 7.0, pal.popup, pal.popup_line);
    for (k, item) in s.add_items.iter().enumerate() {
        let row = Rect::new(r.x + 4.0, r.y + 4.0 + k as f32 * row_h, r.w - 8.0, row_h);
        if hover == Some(Hit::AddItem(k)) {
            p.rbox(row, 5.0, pal.hover);
        }
        p.text(
            Face::Ui,
            13.0,
            row.x + 10.0,
            row.cy(),
            &item.label(),
            pal.text,
            row.w - 20.0,
        );
        hits.push((Hit::AddItem(k), row));
    }
}

/// The destination list: the groups, "A new group…", and "Decide on the plan".
fn draw_dest_menu(
    p: &mut Painter,
    pal: &Palette,
    s: &mut TaskScreen,
    hits: &mut Vec<(Hit, Rect)>,
    hover: Option<Hit>,
) {
    let mut items: Vec<(String, bool)> = s.groups.iter().map(|g| (g.name.clone(), true)).collect();
    items.push(("A new group\u{2026}".to_string(), true));
    items.push(("Decide on the plan".to_string(), s.task == TaskKind::Split));
    let row_h = 30.0;
    let h = row_h * items.len() as f32 + 8.0;
    let g = task_ui::geo_with_files_row(task_ui::card(s.win.0, s.win.1), s.files_row);
    let width = 300.0;
    let below = g.dest.bottom() + 2.0;
    let above = g.dest.y - h - 2.0;
    let y = if below + h < g.footer.y {
        below
    } else {
        above.max(g.header.bottom())
    };
    let r = Rect::new(g.dest.x + 100.0, y, width, h);
    p.frame(r, 7.0, pal.popup, pal.popup_line);
    // Its ground first: a click on a disabled line or between lines reaches nothing under the
    // menu, an example or a saved prompt (review of #47, 7).
    hits.push((Hit::Popover, r));
    for (k, (label, enabled)) in items.iter().enumerate() {
        let row = Rect::new(r.x + 4.0, r.y + 4.0 + k as f32 * row_h, r.w - 8.0, row_h);
        let hot = hover == Some(Hit::DestItem(k)) && *enabled;
        if hot {
            p.rbox(row, 5.0, pal.hover);
        }
        p.text(
            Face::Ui,
            13.0,
            row.x + 10.0,
            row.cy(),
            label,
            if *enabled { pal.text } else { pal.faint },
            row.w - 20.0,
        );
        if *enabled {
            hits.push((Hit::DestItem(k), row));
        }
    }
}

/// The prompt history (D-312), open under the instruction box and as wide as it: RECENT and the
/// task's name, its last instructions newest first with when each ran (no dates in a narrow
/// window), then "Save this one…" and "Clear this list". Above the box when there is no room
/// under it; in a window too short for every line, as many as fit, the heading saying which.
/// Its hits are pushed last, over everything under it.
fn draw_history(
    p: &mut Painter,
    pal: &Palette,
    s: &TaskScreen,
    place: task_ui::HistoryPlace,
    hits: &mut Vec<(Hit, Rect)>,
    hover: Option<Hit>,
) {
    let r = place.rect;
    p.frame(r, 7.0, pal.popup, pal.popup_line);
    hits.push((Hit::HistoryList, r));
    let inner = r.inset(4.0);
    let head_y = inner.y + task_ui::HISTORY_HEAD_H / 2.0;
    let mut head_w = inner.w - 20.0;
    if place.rows > 0 && place.rows < s.history.len() {
        let which = format!(
            "{}\u{2013}{} of {}",
            place.first + 1,
            place.first + place.rows,
            s.history.len()
        );
        p.text_right(
            Face::Ui,
            11.5,
            inner.right() - 10.0,
            head_y,
            &which,
            pal.muted,
        );
        head_w -= p.measure(Face::Ui, 11.5, &which) + 12.0;
    }
    let head = format!("RECENT \u{00B7} {}", s.task.label().to_uppercase());
    p.text(
        Face::Semibold,
        11.0,
        inner.x + 10.0,
        head_y,
        &head,
        pal.muted,
        head_w.max(0.0),
    );
    let top = inner.y + task_ui::HISTORY_HEAD_H;
    if s.history.is_empty() {
        p.text(
            Face::Ui,
            12.5,
            inner.x + 10.0,
            top + task_ui::HISTORY_ROW_H / 2.0,
            "Nothing yet: an instruction is kept here when it runs.",
            pal.faint,
            inner.w - 20.0,
        );
        return;
    }
    let dates = s.win.0 > task_ui::HISTORY_NO_DATES_W;
    let (now, offset) = s.history_now;
    for (k, e) in s
        .history
        .iter()
        .enumerate()
        .skip(place.first)
        .take(place.rows)
    {
        let row = Rect::new(
            inner.x,
            top + (k - place.first) as f32 * task_ui::HISTORY_ROW_H,
            inner.w,
            task_ui::HISTORY_ROW_H,
        );
        let on = s.history_sel == Some(k);
        if on || hover == Some(Hit::HistoryRow(k)) {
            p.rbox(row, 5.0, pal.hover);
        }
        if on {
            p.icon(glyph::RIGHT, 10.0, row.x + 11.0, row.cy(), pal.text);
        }
        let mut right = row.right() - 10.0;
        if dates {
            let when = mdedit_core::prompt_history::when(e.at, now, offset);
            p.text_right(Face::Ui, 12.0, right, row.cy(), &when, pal.muted);
            right -= p.measure(Face::Ui, 12.0, "yesterday") + 12.0;
        }
        let line = e.text.lines().next().unwrap_or("");
        p.text(
            Face::Ui,
            13.0,
            row.x + 22.0,
            row.cy(),
            line,
            pal.text,
            (right - row.x - 22.0).max(0.0),
        );
        hits.push((Hit::HistoryRow(k), row));
    }
    let sep_y = top + place.rows as f32 * task_ui::HISTORY_ROW_H + 4.0;
    p.fill(
        Rect::new(inner.x + 8.0, sep_y, inner.w - 16.0, 1.0),
        pal.line,
    );
    let foot = Rect::new(inner.x, sep_y + 5.0, inner.w, task_ui::HISTORY_FOOT_H);
    let save = "Save this one\u{2026}";
    let clear = "Clear this list";
    let save_w = p.measure(Face::Ui, 12.5, save) + 20.0;
    let clear_w = p.measure(Face::Ui, 12.5, clear) + 20.0;
    let save_r = Rect::new(foot.x + 12.0, foot.y + 2.0, save_w, foot.h - 4.0);
    let clear_r = Rect::new(
        foot.right() - 12.0 - clear_w,
        foot.y + 2.0,
        clear_w,
        foot.h - 4.0,
    );
    for (hit, rect, label) in [
        (Hit::HistorySave, save_r, save),
        (Hit::HistoryClear, clear_r, clear),
    ] {
        if hover == Some(hit) {
            p.rbox(rect, 5.0, pal.hover);
        }
        p.text_center(Face::Ui, 12.5, rect, label, pal.accent);
        hits.push((hit, rect));
    }
}

/// A path as a row shows it: its last three parts, closing with the separator.
fn shown(path: &std::path::Path) -> String {
    let mut parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let sep = std::path::MAIN_SEPARATOR.to_string();
    let cut = parts.len().saturating_sub(3);
    let tail = parts.split_off(cut);
    let lead = if cut > 0 {
        "\u{2026}".to_string()
    } else {
        String::new()
    };
    format!("{lead}{}{}", tail.join(&sep), std::path::MAIN_SEPARATOR)
}

#[cfg(test)]
pub(crate) fn same_pixels_in(a: &Bitmap, b: &Bitmap, r: Rect) -> bool {
    let (x0, y0) = (r.x.floor() as u32, r.y.floor() as u32);
    let (x1, y1) = (r.right().ceil() as u32, r.bottom().ceil() as u32);
    (y0..y1.min(a.height)).all(|y| {
        (x0..x1.min(a.width)).all(|x| {
            let o = ((y * a.width + x) * 4) as usize;
            a.pixels[o..o + 3] == b.pixels[o..o + 3]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task_ui::Group;
    use mdshared_text::Bitmap;
    use mdshared_ui::gfx::Gfx;
    use std::path::PathBuf;

    /// File them over a group whose folder is `home`, drawn into a `w` x 800 bitmap: the
    /// pixels, and the button's and the section field's places.
    fn drawn(home: &str, w: u32) -> (Bitmap, Rect, Rect) {
        let mut s = TaskScreen::new(
            TaskKind::File,
            Vec::new(),
            DestChoice::Group(0),
            Vec::new(),
            "Claude".into(),
        );
        s.groups = vec![Group {
            name: "test".into(),
            file: PathBuf::from("test.md"),
            home: PathBuf::from(home),
        }];
        let mut bm = Bitmap::new(w, 800);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
            draw(
                &mut p,
                &mdshared_ui::theme::LIGHT,
                &mut s,
                w as f32,
                800.0,
                false,
                false,
            );
        }
        let at = |h: Hit| {
            s.hits
                .iter()
                .find(|(k, _)| *k == h)
                .map(|(_, r)| *r)
                .unwrap()
        };
        (bm, at(Hit::Dest), at(Hit::Section))
    }

    /// The owner's report (2026-11-24): the folder the files go to was drawn over the "under a
    /// section (none)" field. At every width the window allows, the button and the field draw
    /// the same with a long folder beside them as with a one-letter one, and both stay inside the card;
    /// where there is room the folder is drawn.
    #[test]
    fn the_folder_never_draws_over_the_section_field_or_the_button() {
        let long = if cfg!(windows) {
            r"C:\Users\someone\AppData\Local\mdedit\library\Recipes from my grandmother's kitchen"
        } else {
            "/home/someone/.local/share/mdedit/library/Recipes from my grandmother's kitchen"
        };
        let mut shown_somewhere = false;
        for w in (520..=1600).step_by(40) {
            let (with, button, section) = drawn(long, w);
            // A one-letter folder, drawn at the row's right end, far from both.
            let (without, button2, section2) = drawn("x", w);
            assert_eq!((button, section), (button2, section2), "{w}");
            let card = task_ui::card(w as f32, 800.0);
            let right = card.right() - PAD;
            assert!(
                button.right() <= section.x && section.right() <= right,
                "{w}"
            );
            assert!(
                same_pixels_in(&with, &without, button.inset(-1.0)),
                "button at {w}"
            );
            assert!(
                same_pixels_in(&with, &without, section.inset(-1.0)),
                "section at {w}"
            );
            let folder = Rect::new(
                section.right() + 1.0,
                section.y,
                right - section.right(),
                30.0,
            );
            shown_somewhere |= folder.w > 1.0 && !same_pixels_in(&with, &without, folder);
        }
        assert!(shown_somewhere, "the folder is drawn where there is room");
    }
}

#[cfg(test)]
mod flow_tests {
    use super::*;
    use crate::notes_task::Run;
    use mdshared_text::Bitmap;
    use mdshared_ui::gfx::Gfx;

    fn screen(task: TaskKind) -> TaskScreen {
        TaskScreen::new(
            task,
            Vec::new(),
            DestChoice::Decide,
            Vec::new(),
            "Claude".into(),
        )
    }

    fn draw_at(s: &mut TaskScreen, w: u32, h: u32) -> Bitmap {
        let mut bm = Bitmap::new(w, h);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
        draw(
            &mut p,
            &mdshared_ui::theme::LIGHT,
            s,
            w as f32,
            h as f32,
            false,
            false,
        );
        bm
    }

    fn at(s: &TaskScreen, hit: Hit) -> Option<Rect> {
        s.hits.iter().find(|(k, _)| *k == hit).map(|(_, r)| *r)
    }

    fn meets(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn the_task_switch_shows_the_full_names_when_they_fit() {
        let labels = [
            "Write them up",
            "File them",
            "Cut into notes",
            "Edit each",
            "File its parts",
        ];
        assert_eq!(TaskKind::ALL.map(TaskKind::label), labels);
        assert_task_switch_widths(1280, labels);
    }

    #[test]
    fn the_narrow_task_switch_leaves_all_the_file_choices_whole() {
        assert_task_switch_widths(520, ["Write up", "File", "Cut", "Edit", "File parts"]);
    }

    #[test]
    fn all_task_segments_and_parts_source_modes_fit_at_520_px() {
        let mut bm = Bitmap::new(1, 1);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
        for task in TaskKind::ALL {
            let mut s = screen(task);
            draw_at(&mut s, 520, 600);
            let rect = task_ui::card(520.0, 600.0).inset(PAD);
            for kind in TaskKind::ALL {
                let r = at(&s, Hit::Kind(kind)).unwrap();
                assert!(r.x >= rect.x && r.right() <= rect.right());
                assert!(r.w >= switch_width(&mut p, &[kind.narrow_label()]) - 0.01);
            }
            if task == TaskKind::Parts {
                let picker = at(&s, Hit::PartsSource).unwrap();
                let first = at(&s, Hit::PartsTake(true)).unwrap();
                let last = at(&s, Hit::PartsTake(false)).unwrap();
                assert!(picker.bottom() < first.y && last.right() <= rect.right() + 0.01);
                assert!(picker.w >= 160.0, "the source filename has room");
                assert!(first.w >= switch_width(&mut p, &[SOURCE_MODES[0]]) - 0.01);
                assert!(last.w >= switch_width(&mut p, &[SOURCE_MODES[1]]) - 0.01);
            }
        }
    }

    #[test]
    fn asking_draws_an_enabled_stop_and_changes_progress_pixels() {
        let pal = &mdshared_ui::theme::LIGHT;
        for task in [TaskKind::File, TaskKind::Rewrite, TaskKind::Parts] {
            let mut s = screen(task);
            s.ai_on = true;
            s.asking = Some(task_ui::Asking {
                task,
                request: 1,
                what: "Asking the model…".into(),
                chars: 0,
                index: 0,
                prompt: String::new(),
                batch: Vec::new(),
            });
            let before = draw_at(&mut s, 520, 600);
            let button = at(&s, Hit::Primary).unwrap();
            let field = at(&s, Hit::Field).unwrap();
            s.asking.as_mut().unwrap().chars = 1240;
            let after = draw_at(&mut s, 520, 600);
            let mut expected = Bitmap::new(520, 600);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut expected, &mut gfx, 1.0);
            draw_dialog_card(&mut p, pal, task_ui::card(520.0, 600.0));
            assert_eq!(button.w, dialog_button_w(&mut p, "Stop"));
            draw_dialog_button(&mut p, pal, button, "Stop", true, false, false);
            assert!(
                same_pixels_in(&after, &expected, button),
                "{task:?} shows Stop"
            );
            assert!(
                !same_pixels_in(&before, &after, field),
                "{task:?} shows streamed progress"
            );
        }
    }

    fn assert_task_switch_widths(w: u32, labels: [&str; 5]) {
        use mdedit_core::prefs::FilesGo;

        let mut s = screen(TaskKind::File);
        draw_at(&mut s, w, 800);
        let mut bm = Bitmap::new(1, 1);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
        for (kind, label) in TaskKind::ALL.into_iter().zip(labels) {
            let segment = at(&s, Hit::Kind(kind)).expect("task segment");
            let expected = switch_width(&mut p, &[label]);
            assert!(
                (segment.w - expected).abs() < 0.01,
                "{label} at {w}: expected {expected}, got {segment:?}"
            );
        }
        let first_file = at(&s, Hit::FilesGo(FilesGo::Link)).expect("first file choice");
        let last_task = at(&s, Hit::Kind(TaskKind::Parts)).expect("last task");
        if w == 520 {
            assert!(first_file.y >= last_task.bottom() + 7.99);
            for (choice, label) in
                FilesGo::ALL
                    .into_iter()
                    .zip(["Link them", "Copy them in", "Move them in"])
            {
                let segment = at(&s, Hit::FilesGo(choice)).expect("file choice");
                assert!(segment.w >= switch_width(&mut p, &[label]) - 0.01);
            }
        } else {
            assert!(first_file.x >= last_task.right() + 15.99);
        }
    }

    #[test]
    fn edit_each_draws_d143s_disabled_button_whole() {
        let pal = &mdshared_ui::theme::LIGHT;
        for (w, h) in [(1280, 800), (520, 600)] {
            let mut s = screen(TaskKind::Rewrite);
            let actual = draw_at(&mut s, w, h);
            let settings = at(&s, Hit::OpenSettings).expect("settings button");
            assert!(at(&s, Hit::Primary).is_none(), "Edit each is disabled");
            let r = task_ui::card(w as f32, h as f32);
            let mut expected = Bitmap::new(w, h);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut expected, &mut gfx, 1.0);
            draw_dialog_card(&mut p, pal, r);
            let label = "The AI connection is off";
            let bw = dialog_button_w(&mut p, label);
            let button = Rect::new(r.right() - PAD - bw, settings.y, bw, settings.h);
            assert!(settings.right() <= button.x, "buttons overlap at {w}");
            draw_dialog_button_disabled(&mut p, pal, button, label, true);
            assert!(
                same_pixels_in(&actual, &expected, button),
                "the disabled button's caption at {w}"
            );
        }
    }

    #[test]
    fn the_ai_off_footer_names_the_two_tasks_that_need_it() {
        assert_ai_off_footer(1280, 800);
    }

    #[test]
    fn the_narrow_ai_off_footer_keeps_the_first_sentence_whole() {
        assert_ai_off_footer(520, 600);
    }

    fn assert_ai_off_footer(w: u32, h: u32) {
        let pal = &mdshared_ui::theme::LIGHT;
        let mut s = screen(TaskKind::Rewrite);
        let actual = draw_at(&mut s, w, h);
        let r = task_ui::card(w as f32, h as f32);
        let mut expected = Bitmap::new(w, h);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut expected, &mut gfx, 1.0);
        let footer = draw_dialog_card(&mut p, pal, r);
        let full = "The AI connection is off. Edit each and File its parts need it; Write them up, File them and Cut into notes do not.";
        let inner = r.w - 2.0 * PAD;
        let note = if w == 520 && p.measure(Face::Ui, 11.0, full) > inner {
            "The AI connection is off."
        } else {
            full
        };
        assert!(p.measure(Face::Ui, 11.0, note) <= inner);
        let x = r.x + PAD;
        let y = footer.bottom() - 10.0;
        p.text(Face::Ui, 11.0, x, y, note, pal.faint, inner);
        let band = Rect::new(x, y - 8.0, inner, 16.0);
        assert!(
            same_pixels_in(&actual, &expected, band),
            "the footer should draw {note:?} at {w}"
        );
    }

    /// File its parts' footer line sits beside the buttons, centred on them as every task's is,
    /// when it fits there (the owner: "bottom text and buttons are misaligned"). A line too
    /// long for that has the first row, and the buttons the second.
    #[test]
    fn the_parts_footer_line_is_centred_on_the_buttons_when_it_fits_beside_them() {
        let pal = &mdshared_ui::theme::LIGHT;
        for (w, h, two) in [(1280, 800, false), (1153, 903, false), (520, 600, true)] {
            let mut s = screen(TaskKind::Parts);
            s.ai_on = true;
            let actual = draw_at(&mut s, w, h);
            let r = task_ui::card(w as f32, h as f32);
            let mut expected = Bitmap::new(w, h);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut expected, &mut gfx, 1.0);
            let footer = draw_dialog_card(&mut p, pal, r);
            let cancel = at(&s, Hit::Cancel).unwrap();
            let line = crate::task_ui::parts_state::CHOOSE_SOURCE;
            let x = r.x + PAD;
            let (y, room) = if two {
                (footer.y + 13.0, r.w - 2.0 * PAD)
            } else {
                (footer.cy(), cancel.x - x)
            };
            if two {
                assert!(
                    (cancel.y - (footer.y + 27.0)).abs() < 0.01,
                    "{w}: buttons on the second row"
                );
            } else {
                assert!(
                    (cancel.cy() - footer.cy()).abs() <= 0.5,
                    "{w}: buttons centred in the footer"
                );
            }
            p.text(Face::Semibold, 12.0, x, y, line, pal.text, room);
            let width = p.measure(Face::Semibold, 12.0, line);
            let band = Rect::new(x, y - 9.0, width, 18.0);
            assert!(
                same_pixels_in(&actual, &expected, band),
                "{w}: {line:?} at y {y}"
            );
        }
    }

    /// Finding 20: "Show what is sent" never overlaps a button, at any width the window allows,
    /// with the most buttons the footer has, and stays in the card.
    #[test]
    fn show_what_is_sent_never_meets_a_button() {
        let mut failed = screen(TaskKind::Notes);
        failed.ai_on = true;
        failed.notes_run = Some(Run {
            batches: vec![vec![0], vec![1]],
            next: 2,
            answered: vec![0],
            failed: vec![(1, "Lost.".into())],
            stopped: true,
            texts: vec![5],
            ..Run::default()
        });
        let off = screen(TaskKind::Rewrite);
        for mut s in [failed, off] {
            for w in (520..=1600).step_by(20) {
                draw_at(&mut s, w, 700);
                let link = at(&s, Hit::ShowSent).expect("drawn");
                let card = task_ui::card(w as f32, 700.0);
                assert!(link.x >= card.x && link.right() <= card.right(), "{w}");
                for hit in [
                    Hit::Primary,
                    Hit::TryAgain,
                    Hit::GoOn,
                    Hit::OpenSettings,
                    Hit::Cancel,
                    Hit::AddFiles,
                ] {
                    if let Some(b) = at(&s, hit) {
                        assert!(!meets(link, b), "{hit:?} at {w}");
                    }
                }
            }
        }
    }

    /// Finding 15: the Options popover for Write them up is drawn whole at every height the
    /// window allows, and last, so the hit on it comes before anything under it.
    #[test]
    fn the_options_popover_is_inside_the_card_and_on_top() {
        for h in (360..=1000).step_by(40) {
            let mut s = screen(TaskKind::Notes);
            s.options_open = true;
            s.notice = Some("A line over the foot of the list.".into());
            draw_at(&mut s, 1280, h);
            let pop = at(&s, Hit::Popover).expect("drawn");
            let card = task_ui::card(1280.0, h as f32);
            // Whole in the window always; in the card where the card is tall enough.
            assert!(pop.y >= 0.0 && pop.bottom() <= h as f32, "{h}");
            if card.h >= pop.h + task_ui::HEADER_H {
                assert!(pop.y >= card.y && pop.bottom() <= card.bottom(), "{h}");
            }
            assert!(
                matches!(s.hits.last(), Some((Hit::Tick(_), _))),
                "its lines are the last hit"
            );
        }
    }

    /// Finding 11: the card grows with a large window, within limits, and is as before at the
    /// default size.
    #[test]
    fn the_card_grows_with_the_window() {
        let small = task_ui::card(1280.0, 800.0);
        assert_eq!((small.w, small.h), (task_ui::CARD_W, task_ui::CARD_H));
        let big = task_ui::card(1920.0, 1080.0);
        assert!(big.w > small.w + 300.0 && big.h > small.h + 200.0);
        let huge = task_ui::card(4000.0, 3000.0);
        assert_eq!((huge.w, huge.h), (task_ui::CARD_W_MAX, task_ui::CARD_H_MAX));
    }

    /// Findings 13 and 16: an empty window's footer does not say the summary twice, and the
    /// button says the same with the AI on or off and is off with no file.
    #[test]
    fn an_empty_window_says_what_to_do_and_its_button_is_off() {
        let mut s = screen(TaskKind::Notes);
        s.ai_on = true;
        assert_eq!(s.summary(), "No file takes part.");
        assert_ne!(s.notes_blocked().as_deref(), Some("No file takes part."));
        for task in [TaskKind::File, TaskKind::Split] {
            let mut s = screen(task);
            s.ai_on = true;
            let on = s.primary_label();
            s.ai_on = false;
            assert_eq!(s.primary_label(), on);
            assert_eq!(on, "Make the plan", "no count of nothing");
            assert!(s.primary_blocked().is_some());
        }
    }

    /// Fable's second review, 1: the Add menu is drawn over the line under the title, whatever
    /// that line says: inside the menu the pixels are the same with a short line or a long one.
    #[test]
    fn the_add_menu_is_drawn_over_the_line_under_the_title() {
        let pixels = |from: Option<&str>| {
            let mut s = screen(TaskKind::File);
            s.from = from.map(str::to_string);
            s.add_items = vec![
                task_ui::AddItem::Tab {
                    path: "a.md".into(),
                    name: "a.md".into(),
                    front: true,
                },
                task_ui::AddItem::Files,
            ];
            s.add_open = true;
            let (w, h) = (800u32, 700u32);
            let mut bm = Bitmap::new(w, h);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
                draw(
                    &mut p,
                    &mdshared_ui::theme::LIGHT,
                    &mut s,
                    w as f32,
                    h as f32,
                    false,
                    false,
                );
            }
            let rows: Vec<Rect> = s
                .hits
                .iter()
                .filter(|(k, _)| matches!(k, Hit::AddItem(_)))
                .map(|(_, r)| *r)
                .collect();
            assert_eq!(rows.len(), 2, "the menu is drawn");
            let top = rows[0].y.floor() as usize;
            let bottom = rows[1].bottom().ceil() as usize;
            let (left, right) = (rows[0].x.floor() as usize, rows[0].right().ceil() as usize);
            let mut inside = Vec::new();
            for y in top..bottom {
                for x in left..right {
                    let at = (y * w as usize + x) * 4;
                    inside.extend_from_slice(&bm.pixels[at..at + 4]);
                }
            }
            inside
        };
        let long = "The 12 notes of Recipes \u{203A} Pasta \u{203A} Sauces and their many friends, \
                    from the Notes pane.";
        assert!(
            pixels(None) == pixels(Some(long)),
            "no letter of the line under the title is drawn over the menu"
        );
    }
}
