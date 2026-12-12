//! "Put in…" on a part of the File its parts card, through the real input: the row menu by a
//! right press, the menu key and Shift+F10; the list of places by keys and by the mouse; the
//! title field of "New note…"; what a move leaves on the card; and the frames a menu draws.

use super::*;
use crate::app::files_tests::{app, type_text};
use crate::parts_ui::Renaming;
use winit::dpi::PhysicalSize;
use winit::event::{MouseScrollDelta, WindowEvent};

fn review(a: &App) -> &Review {
    a.parts_review.as_deref().expect("the filing review")
}

fn card(demo: &str) -> App {
    let mut a = app();
    a.size = (1280, 800);
    assert!(a.parts_demo(demo));
    a.compose();
    a
}

fn key(a: &mut App, k: KeyName) {
    a.key_pressed(Key::Name(k), None);
    a.compose();
}

fn shift_f10(a: &mut App) {
    a.mods.shift = true;
    a.key_pressed(Key::Name(KeyName::F(10)), None);
    a.mods.shift = false;
    a.compose();
}

fn hit_rect(a: &App, hit: Hit) -> Rect {
    review(a)
        .hits
        .iter()
        .find_map(|(h, r)| (*h == hit).then_some(*r))
        .unwrap_or_else(|| panic!("no hit {hit:?}"))
}

fn right_click_part(a: &mut App, part: usize) {
    let r = hit_rect(a, Hit::Row(RowId::Part(part)));
    a.pointer_moved(r.x + 200.0, r.cy());
    a.right_press();
    a.compose();
}

/// The open menu's lines, headings included.
fn labels(a: &App) -> Vec<String> {
    review(a)
        .menu
        .as_ref()
        .expect("a menu is open")
        .menu
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect()
}

/// The label of the open menu's lit line.
fn lit(a: &App) -> Option<String> {
    let m = &review(a).menu.as_ref()?.menu;
    Some(m.items.get(m.hover?)?.label.clone())
}

fn menu_line(a: &App, label: &str) -> Rect {
    let m = &review(a).menu.as_ref().expect("a menu is open").menu;
    let i = m
        .items
        .iter()
        .position(|it| it.label == label)
        .unwrap_or_else(|| panic!("no line {label}"));
    m.row_rect(i)
}

fn click_line(a: &mut App, label: &str) {
    let r = menu_line(a, label);
    a.pointer_moved(r.cx(), r.cy());
    a.left_press();
    a.left_release();
    a.compose();
}

/// Down until `label` is lit, then Enter.
fn key_to(a: &mut App, label: &str) {
    for _ in 0..20 {
        if lit(a).as_deref() == Some(label) {
            key(a, KeyName::Enter);
            return;
        }
        key(a, KeyName::Down);
    }
    panic!("{label} was never lit: {:?}", labels(a));
}

fn select_part(a: &mut App, part: usize) {
    for _ in 0..30 {
        key(a, KeyName::Up);
    }
    for _ in 0..30 {
        if review(a).selected == RowId::Part(part) {
            return;
        }
        key(a, KeyName::Down);
    }
    panic!("part {part} was never selected");
}

fn new_row(a: &App, file: &str) -> Option<usize> {
    review(a)
        .plan
        .new_notes()
        .find_map(|(k, n)| (n.file_name == file).then_some(k))
}

fn source(a: &mut App) -> String {
    let c = a.parts_review.as_deref_mut().unwrap();
    c.pick(RowId::File(FileId::Source));
    c.comparison().unwrap().0.result().to_string()
}

#[test]
fn a_right_press_on_a_part_selects_it_and_opens_put_in_and_untick_and_on_a_file_row_nothing() {
    let mut a = card("parts-review");
    right_click_part(&mut a, 1);
    assert_eq!(review(&a).selected, RowId::Part(1));
    assert_eq!(
        labels(&a),
        ["Put in\u{2026}", "Untick", "Keep it in the source too"]
    );
    assert_eq!(lit(&a), None, "the mouse lights nothing");
    // A press elsewhere closes it and does nothing else.
    a.pointer_moved(5.0, 5.0);
    a.left_press();
    a.left_release();
    a.compose();
    assert!(review(&a).menu.is_none());
    let r = hit_rect(&a, Hit::Row(RowId::File(FileId::Note(0))));
    a.pointer_moved(r.cx(), r.cy());
    a.right_press();
    a.compose();
    assert!(review(&a).menu.is_none(), "a file row has no menu");
    // The menu's tick line works on an unticked part: Tick.
    right_click_part(&mut a, 4);
    assert_eq!(
        labels(&a),
        ["Put in\u{2026}", "Tick", "Keep it in the source too"]
    );
    click_line(&mut a, "Tick");
    assert!(review(&a).plan.parts()[4].ticked);
    assert!(review(&a).menu.is_none());
}

#[test]
fn the_menu_key_and_shift_f10_open_the_row_menu_lit_and_escape_closes_it() {
    let mut a = card("parts-review");
    select_part(&mut a, 2);
    a.key_pressed(Key::Menu, None);
    a.compose();
    assert_eq!(
        labels(&a),
        ["Put in\u{2026}", "Untick", "Keep it in the source too"]
    );
    assert_eq!(lit(&a).as_deref(), Some("Put in\u{2026}"));
    // Under the selected row, inside the list.
    let menu = review(&a).menu.as_ref().unwrap().menu.rect();
    let row = hit_rect(&a, Hit::Row(RowId::Part(2)));
    assert!(
        menu.y >= row.bottom() - 1.0 && menu.y <= row.bottom() + 1.0,
        "{menu:?} {row:?}"
    );
    key(&mut a, KeyName::Escape);
    assert!(review(&a).menu.is_none());
    assert!(a.parts_review_open(), "Escape closed only the menu");
    shift_f10(&mut a);
    assert_eq!(lit(&a).as_deref(), Some("Put in\u{2026}"));
    // The menu key again closes it; Space on Untick unticks.
    a.key_pressed(Key::Menu, None);
    assert!(review(&a).menu.is_none());
    shift_f10(&mut a);
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Space);
    assert!(!review(&a).plan.parts()[2].ticked);
    // On a row that is not a part's the keys open nothing.
    key(&mut a, KeyName::Up);
    assert!(!matches!(review(&a).selected, RowId::Part(_)));
    shift_f10(&mut a);
    a.key_pressed(Key::Menu, None);
    assert!(review(&a).menu.is_none());
}

#[test]
fn put_in_lists_the_other_notes_and_the_new_notes_and_leaves_out_its_own_and_refused_ones() {
    let mut a = card("parts-review-new");
    // Line 3–4 goes to pasta.md: every other sent note, the two new notes that are made, and a
    // new note named here. shopping.md is taken, so it is not made: left out.
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    assert_eq!(
        labels(&a),
        [
            "NOTES",
            "bread.md",
            "soups.md",
            "NEW NOTES",
            "sourdough-starter.md",
            "quick-dinners.md",
            "New note\u{2026}"
        ]
    );
    let m = &review(&a).menu.as_ref().unwrap().menu;
    assert!(m.is_heading(0) && m.is_heading(3) && !m.is_heading(1));
    // Lines 8–9 are in quick-dinners.md: not offered their own note, but pasta.md.
    key(&mut a, KeyName::Escape);
    right_click_part(&mut a, 2);
    click_line(&mut a, "Put in\u{2026}");
    let list = labels(&a);
    assert!(list.contains(&"pasta.md".to_string()), "{list:?}");
    assert!(!list.contains(&"quick-dinners.md".to_string()), "{list:?}");
    // An answer that proposed no new note: the sent notes, and a new note named here.
    let mut a = card("parts-review");
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    assert_eq!(
        labels(&a),
        ["NOTES", "bread.md", "soups.md", "New note\u{2026}"]
    );
}

#[test]
fn a_note_chosen_by_keys_takes_the_part_ticked_and_the_right_side_shows_it_there() {
    let mut a = card("parts-review");
    select_part(&mut a, 0);
    a.key_pressed(Key::Menu, None);
    a.compose();
    let menu = review(&a).menu.as_ref().unwrap().menu.rect();
    key(&mut a, KeyName::Enter);
    assert_eq!(
        lit(&a).as_deref(),
        Some("bread.md"),
        "the first place is lit"
    );
    let list = review(&a).menu.as_ref().unwrap().menu.rect();
    assert_eq!(
        (list.x, list.y),
        (menu.x, menu.y),
        "the list opens where the menu was"
    );
    key_to(&mut a, "bread.md");
    assert!(review(&a).menu.is_none());
    let c = review(&a);
    let part = &c.plan.parts()[0];
    assert_eq!(part.note, Some(1));
    assert!(part.ticked && part.by_hand());
    assert_eq!(c.selected, RowId::Part(0));
    assert_eq!(c.file, FileId::Note(1));
    let row = c.rows.iter().find(|r| r.id == RowId::Part(0)).unwrap();
    assert_eq!(row.title, "lines 3–4 · at the end of the note");
    assert_eq!(row.detail, "put here by you");
    assert!(
        c.comparison()
            .unwrap()
            .0
            .result()
            .contains("Simmer the tomatoes with basil until thick.\nFinish with olive oil.\n")
    );
    // The row sits under bread.md now, and pasta.md no longer gets it.
    let at = |id: RowId| c.rows.iter().position(|r| r.id == id).unwrap();
    assert!(at(RowId::File(FileId::Note(1))) < at(RowId::Part(0)));
    assert!(at(RowId::Part(0)) < at(RowId::File(FileId::Note(2))));
    assert!(!source(&mut a).contains("Simmer the tomatoes"));
    assert!(review(&a).apply_label().is_some());
}

#[test]
fn a_part_put_in_another_note_leaves_its_new_heading_and_its_empty_new_note_behind() {
    // pasta.md's new heading "Quick dinners" holds two parts: it goes when both have left.
    let mut a = card("parts-review");
    let quick = |a: &App| {
        review(a)
            .rows
            .iter()
            .any(|r| matches!(r.id, RowId::Heading(_)) && r.title.ends_with(" Quick dinners"))
    };
    assert_eq!(review(&a).heading_count(), 1);
    assert!(quick(&a));
    for part in [2, 3] {
        right_click_part(&mut a, part);
        click_line(&mut a, "Put in\u{2026}");
        click_line(&mut a, "soups.md");
    }
    assert_eq!(review(&a).heading_count(), 0);
    assert!(!quick(&a));
    // sourdough-starter.md holds one part: its row goes when the part leaves.
    let mut a = card("parts-review-new");
    let k = new_row(&a, "sourdough-starter.md").unwrap();
    assert_eq!(review(&a).new_note_counts(), (3, 2));
    right_click_part(&mut a, 1);
    click_line(&mut a, "Put in\u{2026}");
    click_line(&mut a, "bread.md");
    assert_eq!(new_row(&a, "sourdough-starter.md"), None);
    assert!(!review(&a).rows.iter().any(|r| r.id == RowId::NewNote(k)));
    assert_eq!(review(&a).new_note_counts(), (2, 1));
    // Into a new note of the card: it joins its parts in source order.
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    click_line(&mut a, "quick-dinners.md");
    let quick = new_row(&a, "quick-dinners.md").unwrap();
    assert_eq!(review(&a).file, FileId::New(quick));
    let text = review(&a).comparison().unwrap().0.result().to_string();
    assert!(
        text.starts_with("# Quick dinners\n\nSimmer the tomatoes"),
        "{text}"
    );
}

#[test]
fn new_note_opens_a_title_field_on_the_row_and_enter_makes_a_note_in_your_words() {
    let mut a = card("parts-review-new");
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    click_line(&mut a, "New note\u{2026}");
    let e = review(&a).rename.as_ref().expect("the title field");
    assert_eq!((e.kind, e.id), (Renaming::PutNamed, 0));
    let frame = e
        .area
        .expect("drawn on the row, so it takes the pointer")
        .text()
        .area;
    let row = hit_rect(&a, Hit::Row(RowId::Part(0)));
    assert!(
        frame.y > row.y + 30.0 && frame.bottom() <= row.bottom(),
        "under the row's words, inside the row grown for it: {frame:?} in {row:?}"
    );
    assert_eq!(
        review(&a).list_notice().as_deref(),
        Some("The AI proposed 3 new notes for 6 parts.")
    );
    assert!(
        review(&a).hits.iter().all(|(h, _)| *h != Hit::Apply),
        "no apply while typing"
    );
    type_text(&mut a, "Tomato sauces");
    key(&mut a, KeyName::Enter);
    let c = review(&a);
    assert!(c.rename.is_none());
    let k = new_row(&a, "tomato-sauces.md").expect("a new note");
    assert!(c.new_note(k).unwrap().by_hand());
    assert_eq!(c.file, FileId::New(k));
    let (hunks, marks) = c.comparison().unwrap();
    assert_eq!(
        hunks.result(),
        "# Tomato sauces\n\nSimmer the tomatoes with basil until thick.\nFinish with olive oil.\n"
    );
    assert!(marks.is_empty(), "the title is your words, not the AI's");
    let row = c.rows.iter().find(|r| r.id == RowId::NewNote(k)).unwrap();
    assert_eq!(row.detail, "# Tomato sauces");
    assert_eq!(row.check, Some((true, true)));
    assert_eq!(c.title_by(k), "your title");
    let quick = new_row(&a, "quick-dinners.md").unwrap();
    assert_eq!(c.title_by(quick), "the AI's title");
    // Three notes are made, two of them with the AI's title, which alone is marked NEW; the
    // line over the list still counts what the AI proposed.
    assert_eq!(c.new_note_counts(), (4, 3));
    assert_eq!(c.ai_titles_made(), 2);
    assert_eq!(
        c.list_notice().as_deref(),
        Some("The AI proposed 3 new notes for 6 parts.")
    );
}

#[test]
fn a_name_the_plan_refuses_says_why_in_the_footer_and_the_field_stays_until_escape() {
    let mut a = card("parts-review-new");
    select_part(&mut a, 0);
    shift_f10(&mut a);
    key(&mut a, KeyName::Enter);
    key_to(&mut a, "New note\u{2026}");
    assert!(review(&a).rename.is_some());
    type_text(&mut a, "Shopping");
    key(&mut a, KeyName::Enter);
    assert_eq!(
        review(&a).notice,
        Some("A file of that name is in the folder already.")
    );
    let e = review(&a).rename.as_ref().expect("the field stays");
    assert_eq!(e.field.text(), "Shopping");
    assert_eq!(review(&a).plan.parts()[0].note, Some(0), "nothing moved");
    // Words that name a sent note put the part there.
    a.parts_review
        .as_deref_mut()
        .unwrap()
        .rename
        .as_mut()
        .unwrap()
        .field
        .set_text("Bread");
    key(&mut a, KeyName::Enter);
    assert!(review(&a).rename.is_none());
    assert_eq!(review(&a).plan.parts()[0].note, Some(1));
    // Escape closes the field and moves nothing; the row is as tall as before.
    select_part(&mut a, 2);
    let edges = review(&a).row_edges.clone();
    shift_f10(&mut a);
    key(&mut a, KeyName::Enter);
    key_to(&mut a, "New note\u{2026}");
    type_text(&mut a, "Weeknights");
    assert_ne!(review(&a).row_edges, edges, "the field made its row taller");
    key(&mut a, KeyName::Escape);
    assert!(review(&a).rename.is_none());
    assert_eq!(review(&a).row_edges, edges);
    assert!(a.parts_review_open());
    assert_eq!(new_row(&a, "weeknights.md"), None);
}

#[test]
fn the_title_field_is_wired_whole_with_the_apps_edit_menu() {
    let mut a = card("parts-review-new");
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    click_line(&mut a, "New note\u{2026}");
    type_text(&mut a, "Tomato sauces");
    let f = review(&a)
        .rename
        .as_ref()
        .unwrap()
        .area
        .unwrap()
        .text()
        .area;
    // A drag selects, as in any field.
    a.pointer_moved(f.x + 2.0, f.cy());
    a.left_press();
    a.pointer_moved(f.right() - 2.0, f.cy());
    a.left_release();
    a.compose();
    assert_eq!(
        review(&a).rename.as_ref().unwrap().field.selected_text(),
        "Tomato sauces"
    );
    a.right_press();
    a.compose();
    let menu = review(&a)
        .rename
        .as_ref()
        .unwrap()
        .input
        .menu()
        .expect("the field's edit menu");
    let labels: Vec<_> = menu
        .menu(0)
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, ["Cut", "Copy", "Paste", "Select all"]);
    assert!(review(&a).menu.is_none(), "no row menu over the field");
}

#[test]
fn a_row_menu_and_its_list_are_drawn_on_whole_frames_that_match_a_full_redraw() {
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        let mut a = app();
        a.size = (520, 600);
        a.docs.theme = theme;
        assert!(a.parts_demo("parts-review-new"));
        a.compose();
        let same = |a: &mut App| {
            let before = a.screen.pixels.clone();
            a.full = true;
            a.compose();
            before == a.screen.pixels
        };
        select_part(&mut a, 0);
        let closed = a.screen.pixels.clone();
        a.key_pressed(Key::Menu, None);
        a.compose();
        assert!(same(&mut a), "{theme:?}: the menu");
        // The menu is drawn: its middle is not the card under it.
        let m = review(&a).menu.as_ref().unwrap().menu.rect();
        let at = ((m.cy() as usize) * a.screen.width as usize + m.cx() as usize) * 4;
        let row = (m.cy() as usize) * a.screen.width as usize * 4;
        let w = a.screen.width as usize * 4;
        assert_ne!(
            a.screen.pixels[row..row + w],
            closed[row..row + w],
            "{theme:?}: the menu's line at {at}"
        );

        key(&mut a, KeyName::Down);
        assert!(same(&mut a), "{theme:?}: a line lit");
        key(&mut a, KeyName::Up);
        key(&mut a, KeyName::Enter);
        assert!(labels(&a).contains(&"New note\u{2026}".to_string()));
        assert!(same(&mut a), "{theme:?}: the list");
        // The wheel over it turns the list of places, not the parts list under it.
        let list = review(&a).list.offset();
        let m = review(&a).menu.as_ref().unwrap().menu.rect();
        a.pointer_moved(m.cx(), m.cy());
        a.wheel(MouseScrollDelta::LineDelta(0.0, -3.0));
        a.compose();
        assert_eq!(review(&a).list.offset(), list);
        assert!(review(&a).menu.is_some());
        key(&mut a, KeyName::Escape);
        assert!(review(&a).menu.is_none());
        assert!(same(&mut a), "{theme:?}: closed, no pixel of it left");
    }
}

#[test]
fn a_part_the_answer_left_in_the_source_can_be_put_and_its_row_moves_under_the_note() {
    let mut a = card("parts-review");
    // Line 17 named a heading line that is not one: unticked, but it can still be put.
    let before = review(&a).plan.parts()[5].clone();
    assert!(!before.ticked);
    right_click_part(&mut a, 5);
    click_line(&mut a, "Put in\u{2026}");
    click_line(&mut a, "pasta.md");
    let part = &review(&a).plan.parts()[5];
    assert_eq!((part.note, part.ticked), (Some(0), true));
    let row = review(&a)
        .rows
        .iter()
        .find(|r| r.id == RowId::Part(5))
        .unwrap();
    assert!(!row.detail.contains("not a heading"), "{}", row.detail);
    assert!(review(&a).menu.is_none());
}

#[test]
fn lines_that_hold_an_unclosed_code_block_can_go_nowhere_so_put_in_is_greyed() {
    let mut a = card("parts-review");
    let (_, mut files) = crate::parts_ui::demo("parts-review").unwrap();
    files.source = crate::parts_ui::File::new(
        "uncategorized.md".into(),
        "uncategorized.md".into(),
        "# Loose\n\nFeed the starter.\n\n```\nnot closed\n".into(),
    );
    let plan = files
        .parse_in(
            r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":0.9},
                {"from":5,"to":6,"note":0,"confidence":0.9}]}"#,
            &[],
        )
        .unwrap();
    a.parts_open_review(plan, files);
    a.compose();
    right_click_part(&mut a, 1);
    let m = &review(&a).menu.as_ref().unwrap().menu;
    assert_eq!(
        labels(&a),
        ["Put in\u{2026}", "Tick", "Keep it in the source too"]
    );
    assert!(
        m.items.iter().all(|i| !i.enabled),
        "nowhere to go, and no tick"
    );
    key(&mut a, KeyName::Escape);
    // The other part goes anywhere but its own note, a new note too.
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    assert_eq!(
        labels(&a),
        ["NOTES", "bread.md", "soups.md", "New note\u{2026}"]
    );
}

#[test]
fn the_list_opens_where_the_menu_was_even_before_a_frame_placed_the_menu() {
    let mut a = card("parts-review-new");
    select_part(&mut a, 0);
    let (x, y) = review(&a).row_menu_at(RowId::Part(0)).unwrap();
    // The two keys come before any frame is drawn.
    a.key_pressed(Key::Menu, None);
    a.key_pressed(Key::Name(KeyName::Enter), None);
    a.compose();
    let list = review(&a).menu.as_ref().unwrap().menu.rect();
    assert!(
        (list.x - x).abs() <= 1.0 && (list.y - y).abs() <= 1.0,
        "{list:?} at {x}, {y}"
    );
}

#[test]
fn put_review_ignores_repeated_action_keys_at_each_step() {
    for (demo, expected_menu, field) in [
        ("parts-review-new-put-menu", Some("Put in\u{2026}"), false),
        ("parts-review-new-put-list", Some("bread.md"), false),
        ("parts-review-new-put-field", None, true),
        ("parts-review-new-put-moved", None, false),
    ] {
        let mut a = card(demo);
        for _ in 0..5 {
            a.key_event(Key::Name(KeyName::Enter), None, true);
        }
        assert!(a.parts_review_open(), "{demo}: the card stays open");
        assert_eq!(lit(&a).as_deref(), expected_menu, "{demo}");
        assert_eq!(review(&a).rename.is_some(), field, "{demo}");
        assert!(review(&a).report.is_none(), "{demo}");
    }
}

#[test]
fn put_click_uses_the_pointer_row_even_after_keyboard_highlight_moves() {
    let mut a = card("parts-review-new-put-list");
    let r = menu_line(&a, "bread.md");
    a.pointer_moved(r.cx(), r.cy());
    key(&mut a, KeyName::Down);
    assert_eq!(lit(&a).as_deref(), Some("soups.md"));
    a.left_press();
    a.left_release();
    assert_eq!(review(&a).plan.parts()[0].note, Some(1));
}

#[test]
fn put_click_requires_press_and_release_on_the_same_row() {
    let mut a = card("parts-review-new-put-list");
    let bread = menu_line(&a, "bread.md");
    let soups = menu_line(&a, "soups.md");
    a.pointer_moved(bread.cx(), bread.cy());
    a.left_press();
    a.pointer_moved(soups.cx(), soups.cy());
    a.left_release();
    assert_eq!(review(&a).plan.parts()[0].note, Some(0));
    assert!(review(&a).menu.is_some());
    a.left_release();
    assert_eq!(review(&a).plan.parts()[0].note, Some(0));
}

#[test]
fn put_menu_opening_cancels_a_held_card_button() {
    let mut a = card("parts-review-new");
    select_part(&mut a, 0);
    let apply = hit_rect(&a, Hit::Apply);
    a.pointer_moved(apply.cx(), apply.cy());
    a.left_press();
    assert_eq!(review(&a).pressed, Some(Hit::Apply));
    a.key_pressed(Key::Menu, None);
    assert!(review(&a).menu.is_some());
    assert!(review(&a).pressed.is_none());
    key(&mut a, KeyName::Escape);
    a.left_release();
    assert!(review(&a).report.is_none());
    assert!(review(&a).pressed.is_none());
}

#[test]
fn put_menu_opening_cancels_a_held_card_bar() {
    let mut a = card("parts-review-new-520");
    a.window_event_here(WindowEvent::Resized(PhysicalSize::new(520, 600)));
    a.compose();
    select_part(&mut a, 0);
    let (_, thumb) = review(&a).list_bar().unwrap();
    a.pointer_moved(thumb.cx(), thumb.cy());
    a.left_press();
    assert!(review(&a).list.held().is_some());
    a.key_pressed(Key::Menu, None);
    assert!(review(&a).menu.is_some());
    assert!(review(&a).list.held().is_none());
    assert!(review(&a).list.deadline().is_none());
}

#[test]
fn put_row_menu_and_places_close_on_focus_loss() {
    for demo in ["parts-review-new-put-menu", "parts-review-new-put-list"] {
        let mut a = card(demo);
        a.window_event_here(WindowEvent::Focused(false));
        assert!(review(&a).menu.is_none(), "{demo} on focus loss");
    }
}

#[test]
fn put_row_menu_and_places_close_on_resize() {
    for demo in ["parts-review-new-put-menu", "parts-review-new-put-list"] {
        let mut a = card(demo);
        a.window_event_here(WindowEvent::Resized(PhysicalSize::new(800, 600)));
        assert!(review(&a).menu.is_none(), "{demo} on resize");
    }
}

#[test]
fn put_title_accepts_typing_before_its_first_paint() {
    let mut a = card("parts-review-new-put-list");
    let named = menu_line(&a, "New note\u{2026}");
    a.pointer_moved(named.cx(), named.cy());
    a.left_press();
    a.left_release();
    assert!(review(&a).rename.as_ref().unwrap().area.is_none());
    type_text(&mut a, "First");
    assert_eq!(review(&a).rename.as_ref().unwrap().field.text(), "First");
}

#[test]
fn put_title_accepts_editing_when_scrolled_out() {
    let mut a = card("parts-review-new-put-field");
    a.window_event_here(WindowEvent::Resized(PhysicalSize::new(520, 450)));
    a.compose();
    a.parts_review
        .as_mut()
        .unwrap()
        .list
        .scroll_by((0., 10_000.));
    a.full = true;
    a.compose();
    assert!(review(&a).rename.as_ref().unwrap().area.is_none());
    type_text(&mut a, " and herbs");
    let title = |a: &App| review(a).rename.as_ref().unwrap().field.text().to_owned();
    assert_eq!(title(&a), "Tomato sauces and herbs");
    a.key_pressed(Key::Name(KeyName::Backspace), None);
    assert_eq!(title(&a), "Tomato sauces and herb");
}

#[test]
fn put_rebuild_drops_old_row_hits_before_the_next_paint() {
    let mut a = card("parts-review-new-put-list");
    let old = hit_rect(&a, Hit::Tick(RowId::Part(0)));
    let bread = menu_line(&a, "bread.md");
    a.pointer_moved(bread.cx(), bread.cy());
    a.left_press();
    a.left_release();
    assert_eq!(review(&a).plan.parts()[0].note, Some(1));
    a.pointer_moved(old.cx(), old.cy());
    a.left_press();
    a.left_release();
    assert!(review(&a).plan.parts()[0].ticked);
}

#[test]
fn put_places_disambiguate_sent_notes_with_the_same_filename() {
    let (_, mut files) = parts_ui::demo("parts-review").unwrap();
    for (i, folder) in [(1, "Baking"), (2, "Recipes")] {
        files.notes[i].path = PathBuf::from(folder).join("bread.md");
        files.notes[i].name = "bread.md".into();
    }
    let mut a = app();
    a.size = (1280, 800);
    let plan = files
        .parse(r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#)
        .unwrap();
    a.parts_open_review(plan, files);
    a.compose();
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in\u{2026}");
    assert_eq!(
        labels(&a),
        [
            "NOTES",
            "bread.md — Baking",
            "bread.md — Recipes",
            "New note\u{2026}"
        ]
    );
    click_line(&mut a, "bread.md — Recipes");
    assert_eq!(review(&a).plan.parts()[0].note, Some(2));
}

#[test]
fn put_recounts_over_limit_parts_that_still_stay_in_the_source() {
    let (_, mut files) = parts_ui::demo("parts-review").unwrap();
    let max = mdshared_app::parts::MAX_NEW_NOTES;
    files.source.text = (0..max + 2)
        .map(|i| format!("Paragraph {i}.\n\n"))
        .collect();
    let entries: Vec<_> = (0..max + 2)
        .map(|i| {
            let line = 2 * i + 1;
            format!(r#"{{"from":{line},"to":{line},"new":"Note {i}","confidence":1}}"#)
        })
        .collect();
    let plan = files
        .parse_in(&format!(r#"{{"parts":[{}]}}"#, entries.join(",")), &[])
        .unwrap();
    let mut c = Review::new(plan, files, None);
    assert!(c.list_notice().unwrap().contains("stay in the source"));
    c.put(max, Target::Note(0)).unwrap();
    assert!(
        c.list_notice()
            .unwrap()
            .contains("1 part stays in the source")
    );
    c.put(max + 1, Target::Note(0)).unwrap();
    assert!(
        !c.list_notice()
            .unwrap_or_default()
            .contains("past the limit")
    );
}

#[test]
fn put_batched_menu_keys_paint_the_changed_header() {
    let mut a = app();
    let (_, files) = parts_ui::demo("parts-review").unwrap();
    let plan = files
        .parse(
            r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1},
        {"from":6,"to":6,"note":1,"confidence":1}]}"#,
        )
        .unwrap();
    a.parts_open_review(plan, files);
    a.compose();
    select_part(&mut a, 0);
    assert_eq!(review(&a).note_count(), 2);
    a.key_pressed(Key::Menu, None);
    a.key_pressed(Key::Name(KeyName::Enter), None);
    a.key_pressed(Key::Name(KeyName::Enter), None);
    assert_eq!(review(&a).plan.parts()[0].note, Some(1));
    assert_eq!(review(&a).note_count(), 1);
    a.compose();
    let batched = a.screen.pixels.clone();
    a.full = true;
    a.compose();
    assert!(
        batched == a.screen.pixels,
        "the partial frame left the old header"
    );
}

#[test]
fn put_replacing_the_title_field_with_rename_releases_the_extra_row_height() {
    let mut a = card("parts-review-new-put-field");
    let row = |a: &App| hit_rect(a, Hit::Row(RowId::Part(0))).h;
    let expanded = row(&a);
    let k = new_row(&a, "quick-dinners.md").unwrap();
    let r = hit_rect(&a, Hit::RenameNote(k));
    a.pointer_moved(r.cx(), r.cy());
    a.left_press();
    a.left_release();
    a.compose();
    assert_eq!(review(&a).rename.as_ref().unwrap().kind, Renaming::NewNote);
    assert!(row(&a) < expanded);
}

#[test]
fn put_hand_placement_drops_the_ais_uncertainty() {
    let (_, files) = parts_ui::demo("parts-review").unwrap();
    let plan = files
        .parse(r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":0.44}]}"#)
        .unwrap();
    let mut c = Review::new(plan, files, None);
    let detail = |c: &Review| {
        c.rows
            .iter()
            .find(|r| r.id == RowId::Part(0))
            .unwrap()
            .detail
            .clone()
    };
    assert!(detail(&c).contains("not sure"));
    c.put(0, Target::Note(1)).unwrap();
    assert_eq!(detail(&c), "put here by you");
}

#[test]
fn put_footer_credits_a_hand_named_title_to_the_user() {
    let (_, files) = parts_ui::demo("parts-review").unwrap();
    let plan = files
        .parse(r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#)
        .unwrap();
    let mut c = Review::new(plan, files, None);
    c.put(0, Target::Named("My title")).unwrap();
    assert_eq!(c.footer_note().0, "The added text comes from the source.");
    let note = c.plan.new_notes().next().unwrap().0;
    assert_eq!(c.title_by(note), "your title");
}

#[test]
fn put_places_use_one_scan_and_revalidate_the_chosen_destination() {
    let mut a = card("parts-review-new-put-menu");
    let c = a.parts_review.as_mut().unwrap();
    let k = c
        .plan
        .new_notes()
        .find(|(_, n)| n.file_name == "quick-dinners.md")
        .unwrap()
        .0;
    // Change the plan behind the open menu to tell whether opening the list rescans it.
    // The final move must still validate the current plan before committing anything.
    assert!(c.plan.set_new_note_ticked(k, false));
    key(&mut a, KeyName::Enter);
    click_line(&mut a, "quick-dinners.md");
    assert_eq!(review(&a).plan.parts()[0].note, Some(0));
    assert!(review(&a).notice.is_some());
}

#[test]
fn k_marks_the_selected_part_and_refreshes_only_the_source_preview() {
    let mut a = card("parts-review");
    select_part(&mut a, 0);
    let original_note = review(&a).comparison().unwrap().0.result().to_owned();
    let _ = review(&a).take_composed_notes();
    key(&mut a, KeyName::Char('k'));
    let c = review(&a);
    assert!(c.plan.parts()[0].keep_in_source());
    assert!(c.plan.parts()[0].ticked);
    assert!(
        c.rows
            .iter()
            .any(|r| r.id == RowId::Part(0) && r.title.ends_with("Keep in source"))
    );
    assert_eq!(c.comparison().unwrap().0.result(), original_note);
    assert!(c.take_composed_notes().is_empty());
    a.parts_review
        .as_mut()
        .unwrap()
        .pick(RowId::File(FileId::Source));
    let c = review(&a);
    let source = c.comparison().unwrap().0.result();
    assert!(source.contains(c.files.source.text.lines().nth(2).unwrap()));
    assert!(!source.contains(c.files.source.text.lines().nth(5).unwrap()));
    select_part(&mut a, 0);
    key(&mut a, KeyName::Char('K'));
    assert!(!review(&a).plan.parts()[0].keep_in_source());
}

#[test]
fn a_part_menu_sets_and_clears_the_mark_and_put_in_keeps_it_with_the_part() {
    let mut a = card("parts-review-new");
    right_click_part(&mut a, 0);
    click_line(&mut a, "Keep it in the source too");
    assert!(review(&a).plan.parts()[0].keep_in_source());
    right_click_part(&mut a, 0);
    click_line(&mut a, "Put in…");
    click_line(&mut a, "bread.md");
    assert!(review(&a).plan.parts()[0].keep_in_source());
    right_click_part(&mut a, 0);
    click_line(&mut a, "Use the run’s source setting");
    assert!(!review(&a).plan.parts()[0].keep_in_source());
}
