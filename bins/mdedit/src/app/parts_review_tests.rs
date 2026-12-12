use super::*;
use crate::app::files_tests::{app, type_text};
use crate::hunks_ui::Item;

fn review(a: &App) -> &Review {
    a.parts_review.as_deref().expect("the filing review")
}

fn pane(a: &mut App) -> &mut Review {
    a.parts_review.as_deref_mut().expect("the filing review")
}

fn card(w: u32, h: u32) -> App {
    let mut a = app();
    a.size = (w, h);
    assert!(a.parts_demo("parts-review"));
    a.compose();
    a
}

fn key(a: &mut App, k: KeyName) {
    a.key_pressed(Key::Name(k), None);
    a.compose();
}

fn row(a: &App, id: RowId) -> &parts_ui::Row {
    review(a).rows.iter().find(|r| r.id == id).expect("the row")
}

fn click(a: &mut App, x: f32, y: f32) {
    a.pointer_moved(x, y);
    a.left_press();
    a.left_release();
    a.compose();
}

fn click_hit(a: &mut App, hit: Hit) {
    let r = review(a)
        .hits
        .iter()
        .find_map(|(h, r)| (*h == hit).then_some(*r))
        .expect("hit");
    click(a, r.cx(), r.cy());
}

fn field(a: &App) -> Rect {
    review(a)
        .rename
        .as_ref()
        .and_then(|e| e.area)
        .expect("drawn rename")
        .text()
        .area
}

fn text(a: &App) -> &str {
    review(a)
        .comparison()
        .expect("there are changes")
        .0
        .result()
}

fn vertical_bar(a: &App) -> (Rect, Rect) {
    let c = review(a);
    c.list
        .bars(c.list_area)
        .0
        .expect("fixture list overflows vertically")
}

#[test]
fn an_overflowing_list_draws_the_vertical_thumb() {
    for (w, h) in [(1280, 800), (800, 560), (520, 600)] {
        let a = card(w, h);
        let (track, thumb) = vertical_bar(&a);
        assert_eq!(review(&a).hit((track.cx(), thumb.cy())), Some(Hit::ListBar));
        let x = track.right() as usize - 4;
        let y = thumb.cy() as usize;
        let at = (y * a.screen.width as usize + x) * 4;
        let [r, g, b] = a.pal.popup;
        assert_ne!(
            a.screen.pixels[at..at + 4],
            [b, g, r, 255],
            "thumb pixels at {w}×{h}"
        );
    }
}

fn grab_vertical_thumb(a: &mut App) -> (Rect, Rect) {
    let (track, thumb) = vertical_bar(a);
    a.pointer_moved(thumb.cx(), thumb.cy());
    a.left_press();
    assert!(review(a).list.held().is_some(), "the thumb is taken");
    (track, thumb)
}

#[test]
fn dragging_the_vertical_thumb_scrolls_the_parts_list() {
    let mut a = card(520, 600);
    let (track, thumb) = grab_vertical_thumb(&mut a);
    let before = review(&a).list.offset().1;
    a.pointer_moved(thumb.cx(), track.bottom());
    a.left_release();
    a.compose();
    assert!(review(&a).list.offset().1 > before);
    assert_eq!(review(&a).list.offset().1, review(&a).list.max().1);
    assert!(
        review(&a)
            .hits
            .iter()
            .any(|(hit, _)| *hit == Hit::Row(RowId::Stays))
    );
}

#[test]
fn losing_focus_releases_the_list_thumb_without_scrolling_again() {
    let mut a = card(520, 600);
    let (track, thumb) = grab_vertical_thumb(&mut a);
    let before = review(&a).list.offset();
    a.end_held();
    assert!(review(&a).list.held().is_none());
    a.pointer_moved(thumb.cx(), track.bottom());
    a.left_release();
    assert_eq!(review(&a).list.offset(), before);
}

#[test]
fn a_mouse_tick_in_another_note_composes_only_its_post_tick_preview() {
    let mut a = card(1280, 800);
    review(&a).take_composed_notes();
    click_hit(&mut a, Hit::Tick(RowId::Part(1)));
    assert_eq!(review(&a).file, FileId::Note(1));
    assert_eq!(review(&a).take_composed_notes(), [1]);
    assert!(
        review(&a).comparison().is_none(),
        "its one part was turned off"
    );
}

#[test]
fn a_tick_with_identical_note_bytes_keeps_the_hunks() {
    let mut a = card(1280, 800);
    let c = pane(&mut a);
    c.pick_and_toggle(RowId::Part(4));
    let before = c.comparison().unwrap().0.stamp();
    // The other tick only changes the source: the soups note already holds these lines.
    c.pick_and_toggle(RowId::Part(6));
    let after = c.comparison().unwrap().0.stamp();
    assert_eq!(before, after);
}

#[test]
fn a_stable_review_tick_damages_only_the_card_and_matches_a_full_redraw() {
    for (w, h, scale) in [(1280, 800, 1.0), (520, 600, 1.0), (650, 750, 1.25)] {
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            let mut a = app();
            a.size = (w, h);
            a.scale = scale;
            a.docs.theme = theme;
            assert!(a.parts_demo("parts-review"));
            a.compose();
            // Start from a painted, steady card with the part selected.
            key(&mut a, KeyName::Down);
            a.key_pressed(Key::Name(KeyName::Space), None);
            let (damage, _) = a.compose();
            assert_eq!(damage.len(), 2, "{w}×{h}: {damage:?}");
            assert!(
                damage
                    .iter()
                    .all(|d| d.0 > 0 && d.1 > 0 && d.2 < w as i32 && d.3 < h as i32)
            );
            let after = a.screen.pixels.clone();
            a.full = true;
            a.compose();
            let difference = after
                .as_chunks::<4>()
                .0
                .iter()
                .zip(a.screen.pixels.as_chunks::<4>().0)
                .position(|(p, q)| p != q);
            assert_eq!(
                difference.map(|i| (i % w as usize, i / w as usize)),
                None,
                "{w}×{h} {scale}× {theme:?}: first differing pixel"
            );
        }
    }
}

/// A frame of the card alone: something was sent, and nothing reaches the window's edge, as
/// a whole frame's regions do.
fn card_only(a: &App, damage: &[(i32, i32, i32, i32)]) -> bool {
    !damage.is_empty()
        && damage
            .iter()
            .all(|d| d.0 > 0 && d.1 > 0 && d.2 < a.size.0 as i32 && d.3 < a.size.1 as i32)
}

fn first_difference(a: &mut App) -> Option<(usize, usize)> {
    let before = a.screen.pixels.clone();
    a.full = true;
    a.compose();
    let w = a.size.0 as usize;
    before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(a.screen.pixels.as_chunks::<4>().0)
        .position(|(p, q)| p != q)
        .map(|i| (i % w, i / w))
}

/// While a heading is renamed, typing, the caret and its edit menu redraw only the card's inside
/// and the menu, unless the menu reaches past the card's body; closing the menu sends all it
/// covered. Each frame matches a full redraw, so no menu pixel is left behind.
#[test]
fn a_rename_and_its_edit_menu_damage_only_the_card_until_the_menu_closes() {
    // At 520×400 the menu reaches past the card's footer.
    for (w, h, scale) in [
        (1280, 800, 1.0),
        (520, 600, 1.0),
        (650, 750, 1.25),
        (520, 400, 1.0),
    ] {
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            let at = format!("{w}×{h} {scale}× {theme:?}");
            let mut a = app();
            a.size = (w, h);
            a.scale = scale;
            a.docs.theme = theme;
            assert!(a.parts_demo("parts-review"));
            a.compose();
            key(&mut a, KeyName::F(2));
            a.compose();
            type_text(&mut a, "s");
            let (damage, _) = a.compose();
            assert!(card_only(&a, &damage), "{at} typed: {damage:?}");
            assert_eq!(first_difference(&mut a), None, "{at} typed");
            a.ui.caret_on = !a.ui.caret_on;
            let (damage, _) = a.compose();
            assert!(card_only(&a, &damage), "{at} caret: {damage:?}");
            assert_eq!(first_difference(&mut a), None, "{at} caret");
            let f = field(&a);
            a.pointer_moved(f.x + 12.0, f.cy());
            a.right_press();
            let (damage, _) = a.compose();
            assert!(card_only(&a, &damage), "{at} opened: {damage:?}");
            assert_eq!(first_difference(&mut a), None, "{at} opened");
            // A frame while it stands: Down lights its first row.
            let row = |a: &App| {
                review(a)
                    .rename
                    .as_ref()
                    .and_then(|e| e.input.menu())
                    .and_then(|m| m.menu(0))
                    .and_then(|m| m.hover)
            };
            // Only a menu wholly inside the card's body is drawn again there; one reaching past
            // it would lay its shadow over its own, so it takes a whole frame.
            let placed = review(&a)
                .rename
                .as_ref()
                .and_then(|e| e.input.edit_menu_bounds())
                .expect("the placed menu");
            let body = crate::parts_draw::inside(w as f32 / scale, h as f32 / scale, review(&a));
            let spills = placed.x < body.x
                || placed.y < body.y
                || placed.right() > body.right()
                || placed.bottom() > body.bottom();
            assert_eq!(spills, (w, h) == (520, 400), "{at}: {placed:?} in {body:?}");
            a.key_pressed(Key::Name(KeyName::Down), None);
            assert!(row(&a).is_some(), "{at}: Down lights a row");
            let (damage, _) = a.compose();
            assert_eq!(card_only(&a, &damage), !spills, "{at} lit: {damage:?}");
            assert_eq!(first_difference(&mut a), None, "{at} lit");
            let menu = review(&a)
                .rename
                .as_ref()
                .and_then(|e| e.input.edit_menu_bounds())
                .expect("the placed menu");
            let m = (
                (menu.x * a.scale).floor() as i32,
                (menu.y * a.scale).floor() as i32,
                (menu.right() * a.scale).ceil() as i32,
                (menu.bottom() * a.scale).ceil() as i32,
            );
            a.key_pressed(Key::Name(KeyName::Escape), None);
            assert!(
                review(&a).rename.is_some(),
                "{at}: Escape closes only the menu"
            );
            let (damage, _) = a.compose();
            // Every device pixel the menu covered is sent again.
            let w_dev = a.size.0 as i32;
            let h_dev = a.size.1 as i32;
            let cleared = (m.1.max(0)..m.3.min(h_dev)).all(|y| {
                (m.0.max(0)..m.2.min(w_dev)).all(|x| {
                    damage
                        .iter()
                        .any(|d| d.0 <= x && x < d.2 && d.1 <= y && y < d.3)
                })
            });
            assert!(cleared, "{at} closed: {damage:?} {m:?}");
            assert_eq!(first_difference(&mut a), None, "{at} closed");
        }
    }
}

fn two_renames() -> App {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    assert!(a.plan_demo("split-gaps"));
    let plan = a.plan.as_ref().unwrap();
    let r = plan.rows().rect(plan.geo().list, 3);
    click(&mut a, r.x + 100.0, r.cy());
    key(&mut a, KeyName::F(2));
    assert!(a.plan.as_ref().unwrap().edit.is_some());
    a
}

#[test]
fn ime_preedit_prefers_the_plan_screen_to_the_parts_card() {
    let mut a = two_renames();
    a.ime_preedit("中".into(), Some((0, "中".len())));
    assert!(
        a.plan
            .as_ref()
            .unwrap()
            .edit
            .as_ref()
            .unwrap()
            .field
            .preedit()
            .is_some()
    );
    assert!(
        review(&a)
            .rename
            .as_ref()
            .unwrap()
            .field
            .preedit()
            .is_none()
    );
}

#[test]
fn ime_commit_prefers_the_plan_screen_to_the_parts_card() {
    let mut a = two_renames();
    a.ime_commit("中文");
    assert!(
        a.plan
            .as_ref()
            .unwrap()
            .edit
            .as_ref()
            .unwrap()
            .field
            .text()
            .contains("中文")
    );
    assert_eq!(
        review(&a).rename.as_ref().unwrap().field.text(),
        "Quick dinners"
    );
}

#[test]
fn a_middle_press_while_a_dialog_is_open_does_not_dismiss_the_rename_menu() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    a.mods.shift = true;
    key(&mut a, KeyName::F(10));
    a.mods.shift = false;
    assert!(review(&a).rename.as_ref().unwrap().input.menu_open());
    a.ui.dialog = Some(crate::ui::Dialog::new(crate::ui::DialogKind::About));
    a.middle_press();
    assert!(review(&a).rename.as_ref().unwrap().input.menu_open());
}

#[test]
fn a_tick_changes_the_note_and_source_in_opposite_directions() {
    let mut a = card(1280, 800);
    let r = RowId::Part(0);
    let line = "Simmer the tomatoes with basil until thick.";
    assert!(text(&a).contains(line));
    click_hit(&mut a, Hit::Tick(r));
    assert!(!text(&a).contains(line));
    pane(&mut a).pick(RowId::File(FileId::Source));
    assert!(text(&a).contains(line));
    pane(&mut a).pick(r);
    key(&mut a, KeyName::Space);
    assert!(text(&a).contains(line));
    pane(&mut a).pick(RowId::File(FileId::Source));
    assert!(!text(&a).contains(line));
}

#[test]
fn nothing_ticked_has_no_apply_hit_and_enter_does_nothing() {
    let mut a = card(1280, 800);
    assert!(a.parts_demo("parts-review-nothing"));
    a.compose();
    assert_eq!(review(&a).totals(), (7, 0, 0));
    assert!(!review(&a).hits.iter().any(|(h, _)| *h == Hit::Apply));
    key(&mut a, KeyName::Enter);
    assert!(a.parts_review_open());
}

#[test]
fn changes_can_be_selected_but_are_not_ticks() {
    let mut a = card(1280, 800);
    let before = text(&a).to_owned();
    let hits = &review(&a).hits;
    assert!(
        !hits
            .iter()
            .any(|(h, _)| matches!(h, Hit::Diff(hunks_ui::Hit::Tick(_))))
    );
    assert_eq!(hunks_ui::header_note_drawn(1), Some(None));
    let selected = review(&a).selected;
    click_hit(&mut a, Hit::Diff(hunks_ui::Hit::Change(1)));
    assert_eq!(review(&a).selected, selected);
    assert_eq!(text(&a), before);
}

#[test]
fn f7_and_shift_f7_step_the_changes_on_the_right() {
    let mut a = card(1280, 800);
    let c = review(&a);
    assert_eq!(c.change_count(), 2);
    let before = c.diff.current;
    key(&mut a, KeyName::F(7));
    assert_ne!(review(&a).diff.current, before);
    assert!(review(&a).diff.visible(review(&a).diff.current));
    a.mods.shift = true;
    key(&mut a, KeyName::F(7));
    assert_eq!(review(&a).diff.current, before);
}

#[test]
fn escape_parks_the_edited_plan_with_the_task_button_label() {
    let mut a = card(800, 560);
    let r = review(&a).selected;
    key(&mut a, KeyName::Space);
    assert_eq!(row(&a, r).check, Some((false, true)));
    key(&mut a, KeyName::Escape);
    assert!(!a.parts_review_open());
    assert_eq!(a.parts_review_label(), Some("Review the plan"));
    assert!(a.parts_reopen_review());
    assert_eq!(row(&a, r).check, Some((false, true)));
    assert!(a.parts_review_open());
}

#[test]
fn the_narrow_panes_do_not_offer_hits_over_each_other() {
    let mut a = card(520, 600);
    assert!(review(&a).narrow && !review(&a).changes);
    assert!(
        !review(&a)
            .hits
            .iter()
            .any(|(h, _)| matches!(h, Hit::Diff(_)))
    );
    click_hit(&mut a, Hit::Changes);
    assert!(review(&a).changes);
    assert!(
        !review(&a)
            .hits
            .iter()
            .any(|(h, _)| matches!(h, Hit::Row(_) | Hit::Tick(_)))
    );
    click_hit(&mut a, Hit::Parts);
    assert!(!review(&a).changes);
}

#[test]
fn a_new_heading_has_its_own_row_level_mark_and_ticked_parts() {
    let a = card(1280, 800);
    let r = review(&a).selected;
    assert!(matches!(r, RowId::Heading(_)));
    let h = row(&a, r);
    assert_eq!(h.title, "## Quick dinners");
    assert_eq!(h.detail, "NEW · the AI's words");
    assert_eq!(h.check, Some((true, true)));
    assert_eq!(row(&a, RowId::Part(2)).check, Some((true, true)));
    assert_eq!(row(&a, RowId::Part(3)).check, Some((true, true)));
}

#[test]
fn unticking_the_heading_keeps_both_parts_at_the_note_end_and_reticking_restores_it() {
    let mut a = card(1280, 800);
    let h = review(&a).selected;
    key(&mut a, KeyName::Space);
    assert_eq!(row(&a, h).check, Some((false, true)));
    for i in [2, 3] {
        let part = row(&a, RowId::Part(i));
        assert_eq!(part.check, Some((true, true)));
        assert!(part.title.contains("at the end of the note"));
    }
    assert!(!text(&a).contains("## Quick dinners"));
    assert!(text(&a).ends_with("Cacio e pepe: add the cheese off the heat.\n"));
    key(&mut a, KeyName::Space);
    assert!(text(&a).contains("## Quick dinners\n\nAglio e olio"));
}

#[test]
fn a_heading_without_a_ticked_part_is_not_in_the_note() {
    let mut a = card(1280, 800);
    let h = review(&a).selected;
    for i in [2, 3] {
        click_hit(&mut a, Hit::Tick(RowId::Part(i)));
    }
    assert_eq!(row(&a, h).check, Some((true, true)));
    assert!(review(&a).comparison().unwrap().1.is_empty());
    assert!(!text(&a).contains("## Quick dinners"));
}

#[test]
fn f2_rename_refuses_addresses_and_cleans_the_line() {
    let mut a = card(1280, 800);
    let h = review(&a).selected;
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "www.example.com");
    key(&mut a, KeyName::Enter);
    assert!(review(&a).rename.is_some());
    assert!(review(&a).notice.unwrap().contains("held a link"));
    assert_eq!(row(&a, h).title, "## Quick dinners");
    a.mods.ctrl = true;
    key(&mut a, KeyName::Char('a'));
    a.mods.ctrl = false;
    type_text(&mut a, "## C#\u{2028} recipes ##");
    key(&mut a, KeyName::Enter);
    assert!(review(&a).rename.is_none());
    assert_eq!(row(&a, h).title, "## C\\# recipes");
    assert!(text(&a).contains("## C\\# recipes\n"));
}

#[test]
fn renaming_onto_an_existing_heading_retires_the_new_row_and_places_its_parts_there() {
    let mut a = card(1280, 800);
    let h = review(&a).selected;
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "sauce");
    key(&mut a, KeyName::Enter);
    assert!(!review(&a).rows.iter().any(|r| r.id == h));
    let t = text(&a);
    let start = t.find("## Sauces").unwrap();
    let end = t.find("## Shapes").unwrap();
    assert!(t[start..end].contains("Cacio e pepe"));
    assert!(!t.contains("## Quick dinners"));
    assert!(
        row(&a, RowId::Part(2))
            .detail
            .contains("the AI proposed “sauce”")
    );
}

#[test]
fn the_rename_field_takes_drag() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    let f = field(&a);
    let x = f.x + 11.0;
    a.pointer_moved(x, f.cy());
    a.left_press();
    a.pointer_moved(x + 23.0, f.cy());
    a.left_release();
    let edit = review(&a).rename.as_ref().unwrap();
    assert!(!edit.field.selected_text().is_empty());
    assert_ne!(edit.field.selected_text(), "Quick dinners");
}

#[test]
fn the_rename_field_takes_a_triple_click() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    let f = field(&a);
    for _ in 0..3 {
        click(&mut a, f.x + 25.0, f.cy());
    }
    assert_eq!(
        review(&a).rename.as_ref().unwrap().field.selected_text(),
        "Quick dinners"
    );
}

#[test]
fn a_right_press_opens_the_app_edit_menu_and_escape_only_closes_that_menu() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    let f = field(&a);
    a.pointer_moved(f.x + 12.0, f.cy());
    a.right_press();
    a.compose();
    let menu = review(&a)
        .rename
        .as_ref()
        .unwrap()
        .input
        .menu()
        .expect("rename edit menu");
    let labels: Vec<_> = menu
        .menu(0)
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, ["Cut", "Copy", "Paste", "Select all"]);
    key(&mut a, KeyName::Escape);
    assert!(a.parts_review_open());
    assert!(!review(&a).rename.as_ref().unwrap().input.menu_open());
}

#[test]
fn lost_focus_cancels_the_rename_drag_and_its_deadline() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    a.ime_commit(&"dinners ".repeat(100));
    a.compose();
    let r = field(&a);
    a.pointer_moved(r.right() - 20.0, r.cy());
    a.left_press();
    a.pointer_moved(r.x - 50.0, r.cy());
    assert!(review(&a).rename.as_ref().unwrap().input.is_dragging());
    assert!(a.parts_rename_deadline().is_some());
    let selected = review(&a)
        .rename
        .as_ref()
        .unwrap()
        .field
        .selected_text()
        .to_owned();
    a.end_held();
    assert!(!review(&a).rename.as_ref().unwrap().input.is_dragging());
    assert!(a.parts_rename_deadline().is_none());
    a.pointer_moved(r.x + 95.0, r.cy());
    assert_eq!(
        review(&a).rename.as_ref().unwrap().field.selected_text(),
        selected
    );
}

#[test]
fn the_bulk_link_unticks_every_heading_but_no_part() {
    let mut a = card(1280, 800);
    assert!(a.parts_demo("parts-review-headings"));
    a.compose();
    let total = review(&a).totals();
    assert_eq!(total, (5, 5, 5));
    assert_eq!(
        review(&a).list_notice().as_deref(),
        Some("The AI proposed 5 new headings for 5 parts.")
    );
    click_hit(&mut a, Hit::UntickHeadings);
    assert_eq!(review(&a).totals(), (5, 5, 0));
    assert_eq!(review(&a).heading_count(), 5);
    assert!(
        review(&a)
            .rows
            .iter()
            .filter(|r| matches!(r.id, RowId::Heading(_)))
            .all(|r| r.check == Some((false, true)))
    );
}

#[test]
fn only_the_composer_heading_line_gets_the_ai_mark() {
    let a = card(1280, 800);
    let c = review(&a);
    let (_, numbers) = c.comparison().unwrap();
    let layout = c.diff.layout().unwrap();
    let marked: Vec<_> = layout
        .items
        .iter()
        .filter_map(|r| match &r.item {
            Item::Line {
                new: Some(n),
                text,
                marked: true,
                ..
            } => Some((*n, text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(marked, [(numbers[0], "## Quick dinners")]);
    assert_eq!(numbers.len(), 1);
}

#[test]
fn part_rows_explain_placement_and_refusals() {
    let a = card(1280, 800);
    assert!(row(&a, RowId::Part(0)).title.contains("under “Sauces”"));
    assert_eq!(
        row(&a, RowId::Part(0)).detail,
        "94% confidence · “a tomato sauce”"
    );
    let unsure = row(&a, RowId::Part(4));
    assert_eq!(unsure.check, Some((false, true)));
    assert!(unsure.detail.contains("not sure · 44% confidence"));
    let bad = row(&a, RowId::Part(5));
    assert_eq!(bad.check, Some((false, true)));
    assert!(bad.detail.contains("line 40, which is not a heading"));
    assert!(
        row(&a, RowId::Part(6))
            .title
            .contains("already in soups.md")
    );
    assert!(row(&a, RowId::Stays).detail.contains("10–12"));
}

#[test]
fn discard_closes_the_review_without_leaving_it_parked() {
    let mut a = card(1280, 800);
    assert!(review(&a).apply_label().is_some());
    click_hit(&mut a, Hit::Discard);
    assert!(!a.parts_review_open());
    assert_eq!(a.parts_review_label(), None);
}

/// How far a check may be from its number.
fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-3, "{what}: {got} is not {want}");
}

/// A window on the bench fixture (a 200000-byte note), so the lists have pages to turn.
fn bench(w: u32, h: u32) -> App {
    let mut a = app();
    a.size = (w, h);
    assert!(a.parts_demo("parts-review-bench"));
    a.compose();
    a
}

/// The filing review of a note of 300 lines with every other line filed: the comparison has
/// changes down its whole length, so its diff overflows by pages.
pub(crate) fn long_diff(w: u32, h: u32) -> App {
    use crate::parts_ui::File;
    let mut a = app();
    a.size = (w, h);
    // The source carries fifty parts; the note has a heading for each of them to be filed
    // under, so the composed note, and with it the diff, grows by fifty parts.
    let mut source = String::new();
    for k in 0..50usize {
        source.push_str(&format!(
            "Intro line {k} one.\nIntro line {k} two.\n\n## Source section {k}\n\nA line of the section.\n\n"
        ));
    }
    let mut note = String::new();
    for k in 0..50usize {
        note.push_str(&format!("## Section {k}\n\nExisting text {k}.\n\n"));
    }
    let parts: Vec<String> = (0..50usize)
        .map(|k| {
            format!(
                "{{\"from\":{},\"to\":{},\"note\":0,\"under\":{},\"confidence\":0.9}}",
                7 * k + 1,
                7 * k + 2,
                5 * k + 1
            )
        })
        .collect();
    let answer = format!("{{\"version\":1,\"parts\":[{}]}}", parts.join(","));
    let files = crate::parts_ui::Files {
        source: File::new("src.md".into(), "src.md".into(), source),
        notes: vec![File::new("note.md".into(), "note.md".into(), note)],
        take: true,
        instruction: String::new(),
    };
    let plan = files.parse(&answer).expect("the plan parses");
    a.parts_open_review(plan, files);
    a.compose();
    a
}

/// A held track on the rows list pages once at the press, again 200 ms later, and the release
/// stops it (the fixture's list is two pages long, so the third page has no room). Time is the
/// `now` the timers are given, as `bars_tests.rs` does. The list is the toolkit's `ScrollArea`,
/// whose own `BarPointer` takes the press.
#[test]
fn the_parts_list_track_pages_again_while_held_and_stops_at_release() {
    let mut a = bench(520, 400);
    let (track, thumb) = vertical_bar(&a);
    let page = review(&a).list.view().1 - mdshared_ui::scrollarea::LINE;
    assert!(
        review(&a).list.max().1 >= 2.0 * page,
        "{:?} has two pages of room",
        review(&a).list.max()
    );
    assert!(
        track.bottom() - 4.0 > thumb.bottom() + 20.0,
        "the press is far below the thumb"
    );
    a.pointer_moved(track.cx(), track.bottom() - 4.0);
    a.left_press();
    let offset = |a: &App| review(a).list.offset().1;
    near(offset(&a), page, "one page at the press");
    let due = review(&a).list.deadline().expect("a repeat is waiting");
    let pressed_at = due - std::time::Duration::from_millis(200);
    a.timers(pressed_at + std::time::Duration::from_millis(199));
    near(offset(&a), page, "nothing at 199 ms");
    a.timers(due);
    near(offset(&a), 2.0 * page, "a page at 200 ms");
    // Let go: the repeat ends and no wake is asked for.
    a.left_release();
    assert!(
        review(&a).list.deadline().is_none() && review(&a).list.held().is_none(),
        "nothing held after the release"
    );
    a.timers(due + std::time::Duration::from_millis(500));
    near(offset(&a), 2.0 * page, "nothing after the release");
}

/// The same held-track paging on the comparison's bar, the plain `BarPointer` of the diff list.
/// The review is of a note of 300 lines, every other one filed, so the comparison has changes
/// down its whole length and the diff has pages to turn.
#[test]
fn the_parts_diff_track_pages_again_while_held_and_stops_at_release() {
    let mut a = long_diff(1280, 800);
    let (track, thumb) = {
        let c = review(&a);
        hunks_ui::bar(c.diff.area, &c.diff).unwrap_or_else(|| {
            panic!(
                "no diff bar: area {:?}, content {}, view {}, parts {}, changes {}, comparison {}",
                c.diff.area,
                c.diff.content,
                c.diff.view,
                c.plan.parts().len(),
                c.change_count(),
                c.comparison().map_or(0, |(h, _)| h.len()),
            )
        })
    };
    let page = f64::from(review(&a).diff.area.h) * 0.9;
    assert!(
        track.bottom() - 4.0 > thumb.bottom() + 20.0,
        "the press is far below the thumb"
    );
    a.pointer_moved(track.cx(), track.bottom() - 4.0);
    a.left_press();
    let scroll = |a: &App| f64::from(review(a).diff.scroll);
    near(scroll(&a), page, "one page at the press");
    let due = review(&a).diff.bar.deadline().expect("a repeat is waiting");
    let pressed_at = due - std::time::Duration::from_millis(200);
    a.timers(pressed_at + std::time::Duration::from_millis(199));
    near(scroll(&a), page, "nothing at 199 ms");
    a.timers(due);
    near(scroll(&a), 2.0 * page, "a page at 200 ms");
    assert_eq!(
        review(&a).diff.bar.deadline(),
        Some(due + std::time::Duration::from_millis(50))
    );
    a.timers(due + std::time::Duration::from_millis(50));
    near(scroll(&a), 3.0 * page, "then one every 50 ms");
    // Let go: the repeat ends and no wake is asked for.
    a.left_release();
    assert!(
        review(&a).diff.bar.deadline().is_none() && review(&a).diff.bar.held().is_none(),
        "nothing held after the release"
    );
    a.timers(due + std::time::Duration::from_millis(500));
    near(scroll(&a), 3.0 * page, "nothing after the release");
}

/// Release review 1.8.0, 10: the rename box's deadline is not asked for while the box has no
/// area to be ticked in.
#[test]
fn a_rename_deadline_is_not_armed_while_the_box_has_no_area() {
    let mut a = card(1280, 800);
    key(&mut a, KeyName::F(2));
    a.ime_commit(&"dinners ".repeat(100));
    a.compose();
    let r = field(&a);
    a.pointer_moved(r.right() - 20.0, r.cy());
    a.left_press();
    a.pointer_moved(r.x - 50.0, r.cy());
    assert!(a.parts_rename_deadline().is_some());
    let area = a
        .parts_review
        .as_mut()
        .and_then(|c| c.rename.as_mut())
        .and_then(|e| e.area.take());
    assert!(area.is_some());
    assert!(
        a.parts_rename_deadline().is_none(),
        "no wake-up with no area"
    );
    a.end_held();
}
