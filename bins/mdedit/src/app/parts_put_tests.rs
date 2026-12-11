//! "Put in…" on a part of the File its parts card, through the real input: the row menu by a
//! right press, the menu key and Shift+F10; the list of places by keys and by the mouse; the
//! title field of "New note…"; what a move leaves on the card; and the frames a menu draws.

use super::*;
use crate::app::files_tests::{app, type_text};
use crate::parts_ui::Renaming;
use winit::event::MouseScrollDelta;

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

fn click_line(a: &mut App, label: &str) {
    let m = &review(a).menu.as_ref().expect("a menu is open").menu;
    let i = m
        .items
        .iter()
        .position(|it| it.label == label)
        .unwrap_or_else(|| panic!("no line {label}"));
    let r = m.row_rect(i);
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
    assert_eq!(labels(&a), ["Put in\u{2026}", "Untick"]);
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
    assert_eq!(labels(&a), ["Put in\u{2026}", "Tick"]);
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
    assert_eq!(labels(&a), ["Put in\u{2026}", "Untick"]);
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
    assert_eq!(labels(&a), ["Put in\u{2026}", "Tick"]);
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
