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
fn enter_with_a_plan_closes_the_review_without_leaving_it_parked() {
    let mut a = card(1280, 800);
    assert!(review(&a).apply_label().is_some());
    key(&mut a, KeyName::Enter);
    assert!(!a.parts_review_open());
    assert_eq!(a.parts_review_label(), None);
}
