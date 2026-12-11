//! Settings opened during an AI review: the review waits behind it, neither drawn nor taking a
//! key or a click, and comes back as it was, its ticks, scroll and renames with it. A change in
//! Settings that would make the review wrong is refused (the library folder) or said when it
//! matters (Run again with the AI off).

use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::ai::{Hit as AiHit, Panel};
use crate::commands::CommandId as C;
use crate::keys::{Key, KeyName};
use crate::parts_ui::RowId;
use crate::task_ui::TaskKind;
use mdedit_core::ai::Connection;
use mdshared_ui::settings::Outcome as Out;

/// What a review shows and holds: each change's tick, the list's scroll, the change selected
/// and the result.
type ReviewState = (Vec<bool>, f32, usize, String);

fn review_state(a: &App) -> ReviewState {
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("no review");
    };
    let ticks = (0..rv.hunks.len()).map(|i| rv.hunks.is_ticked(i)).collect();
    (ticks, rv.list.scroll, rv.list.current, rv.hunks.compose())
}

fn key(a: &mut App, k: KeyName) {
    a.key_pressed(Key::Name(k), None);
    a.compose();
}

fn frame(a: &mut App) -> Vec<u8> {
    a.full = true;
    a.compose();
    a.screen.pixels.to_vec()
}

/// The editor's own rewrite review over a 400-line file with twenty-eight changes (the shots'
/// `review-long`), one unticked and the list scrolled down.
fn editor_review(tag: &str) -> App {
    let dir = scratch(tag);
    let line = |i: usize, colour: &str| {
        format!("Line {i} of the notes: the quick {colour} fox jumps over the lazy dog.\n")
    };
    let old: String = (1..=400).map(|i| line(i, "brown")).collect();
    let new: String = (1..=400)
        .filter(|i| i % 50 != 7)
        .map(|i| line(i, if i % 20 == 0 { "red" } else { "brown" }))
        .collect();
    std::fs::write(dir.join("a.md"), old).expect("a.md");
    std::fs::write(dir.join("a-after.md"), new).expect("a-after.md");
    let mut a = app();
    a.size = (1280, 800);
    open_now(&mut a, &dir.join("a.md"));
    a.ai_demo("review-long");
    a.compose();
    assert!(
        matches!(a.ai.panel, Some(Panel::Review(_))),
        "a review is open"
    );
    key(&mut a, KeyName::F(7));
    key(&mut a, KeyName::Space);
    key(&mut a, KeyName::PageDown);
    let (ticks, scroll, _, _) = review_state(&a);
    assert!(ticks.contains(&false), "a change is unticked");
    assert!(scroll > 0.0, "the list is scrolled");
    a
}

/// AI › Settings… (the task window's "Open AI settings" takes the same route) during the
/// editor's review: the review was dropped. Now it waits behind Settings and comes back with its
/// ticks and scroll, drawn as before.
#[test]
fn the_editors_review_survives_ai_settings() {
    let mut a = editor_review("settings-review-editor");
    let state = review_state(&a);
    let before = frame(&mut a);
    a.command(C::AiSettings);
    assert!(a.ui.settings.is_some(), "Settings opens");
    assert!(!a.ai_panel_open(), "the review is behind it");
    // Nothing of the review is drawn over Settings.
    let with = frame(&mut a);
    let kept = a.ai.panel.take();
    let without = frame(&mut a);
    a.ai.panel = kept;
    assert!(
        with == without,
        "the review is not drawn while Settings is open"
    );
    a.close_settings();
    assert!(a.ai_panel_open(), "the review is in front again");
    assert_eq!(review_state(&a), state, "its ticks, scroll and result");
    assert!(frame(&mut a) == before, "drawn as it was");
}

/// Settings opened over the review by another route (the menu; on a Mac the app menu takes
/// Cmd+, whatever is open): a press on Settings is Settings', never the review's under it. The
/// press here is at the top of the review's scroll bar, which scrolls the list on the press.
#[test]
fn a_press_on_settings_never_reaches_the_review_behind_it() {
    let mut a = editor_review("settings-review-click");
    let state = review_state(&a);
    let (track, thumb) = {
        let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
            panic!("no review");
        };
        crate::hunks_ui::bar(rv.list.area, &rv.list).expect("the list has a scroll bar")
    };
    assert!(thumb.y > track.y + 4.0, "room above the thumb");
    a.command(C::Settings);
    a.compose();
    a.pointer_moved(track.cx(), track.y + 2.0);
    a.left_press();
    a.left_release();
    if a.ui.settings.is_some() {
        a.close_settings();
    }
    a.compose();
    assert_eq!(
        review_state(&a),
        state,
        "the press did not scroll the review"
    );
}

/// Settings › AI rewrite › Saved prompts › Edit… opens the prompts file in a tab: a review that
/// waited behind Settings is kept as Escape keeps it, for "AI: Show the last result".
#[test]
fn editing_the_saved_prompts_from_settings_keeps_the_review() {
    let mut a = editor_review("settings-review-prompts");
    let dir = scratch("settings-review-prompts-home");
    a.session_path = Some(dir.join("settings.ini"));
    let state = review_state(&a);
    a.command(C::AiSettings);
    a.settings_outcome(Out::Action(crate::app::modal::AI_PROMPTS));
    assert!(a.ui.settings.is_none(), "Settings closed for the file");
    assert!(a.ai.panel.is_none(), "the file is in front");
    assert!(a.ai.kept.is_some(), "the review is kept");
    a.command(C::AiShowResult);
    assert_eq!(review_state(&a), state, "and comes back as it was");
}

/// The AI turned off in Settings while the review waited: Run again says it cannot, and the
/// review stays with its result.
#[test]
fn run_again_with_the_ai_turned_off_keeps_the_review() {
    let mut a = editor_review("settings-review-off");
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    let state = review_state(&a);
    a.command(C::AiSettings);
    a.docs.prefs.ai_connection = Connection::Off;
    a.close_settings();
    a.ai_review_action(AiHit::RunAgain);
    assert!(
        matches!(a.ai.panel, Some(Panel::Review(_))),
        "the review is still open"
    );
    assert_eq!(review_state(&a), state);
    assert_eq!(
        a.docs.toast(Instant::now()),
        Some(super::ai_events::RUN_AGAIN_OFF)
    );
}

/// Edit each: a file's review over the task window, from a real request. The window's "Open AI
/// settings" route (AI › Settings…) dropped it; now the review and the window come back, and
/// Apply still writes the file.
#[test]
fn an_edit_each_review_survives_settings() {
    super::ai_tests::engine();
    let dir = scratch("settings-review-edit-each");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    a.docs.prefs.ai_review_preview = false;
    a.task_open(TaskKind::Rewrite, Vec::new());
    let pasta = dir.join("pasta.md");
    let was = "# Pasta\n\nBoil it.\n";
    std::fs::write(&pasta, was).expect("pasta");
    a.task_add_paths(vec![pasta.clone()]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("Tidy it");
    a.task_run();
    super::ai_tests::wait(&mut a, |a| a.ai.panel.is_some());
    a.compose();
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("no review");
    };
    assert!(rv.file.is_some(), "a file's review");
    let state = review_state(&a);
    a.ai_open_settings();
    assert!(a.ui.settings.is_some(), "Settings opens");
    assert!(
        !a.ai_panel_open() && !a.task_is_open(),
        "the review and the window are behind it"
    );
    a.close_settings();
    assert!(a.ai_panel_open(), "the review is back");
    assert_eq!(review_state(&a), state, "as it was");
    assert!(a.task.is_some(), "the window is still there under it");
    a.task_review_apply();
    let now = std::fs::read_to_string(&pasta).expect("pasta");
    assert_ne!(now, was, "and Apply still writes it");
}

/// File its parts: the filing review waits behind Settings with a part unticked, a heading
/// being renamed and its list scrolled, and comes back so.
#[test]
fn a_file_its_parts_review_survives_settings() {
    let mut a = app();
    a.size = (1280, 800);
    assert!(a.parts_demo("parts-review"));
    a.compose();
    let c = a.parts_review.as_deref_mut().expect("review");
    let part = c
        .rows
        .iter()
        .find(|r| matches!(r.id, RowId::Part(_)))
        .map(|r| r.id)
        .expect("a part");
    c.toggle(part);
    c.list.scroll_by((0.0, 60.0));
    assert!(c.list.offset().1 > 0.0, "the list is scrolled");
    let heading = c
        .rows
        .iter()
        .find_map(|r| match r.id {
            RowId::Heading(i) => Some(i),
            _ => None,
        })
        .expect("a heading");
    c.start_rename(heading);
    if let Some(e) = c.rename.as_mut() {
        e.field.set_text("Soups, renamed");
    }
    a.compose();
    let of = |a: &App| {
        let c = a.parts_review.as_deref().expect("review");
        (
            c.rows.iter().map(|r| (r.id, r.check)).collect::<Vec<_>>(),
            c.list.offset(),
            c.rename.as_ref().map(|e| e.field.text().to_string()),
            c.selected,
        )
    };
    let state = of(&a);
    a.command(C::Settings);
    assert!(!a.parts_review_open(), "behind Settings");
    a.close_settings();
    assert!(a.parts_review_open(), "in front again");
    assert_eq!(of(&a), state, "with its ticks, scroll and rename");
}

/// The library folder cannot change under a plan made for it: while a filing review (or the
/// task window, a plan screen, a card) holds one, Settings' library row is off with the reason,
/// and its Choose… button with it.
#[test]
fn the_library_folder_is_held_while_a_plan_for_it_is_open() {
    use crate::app::modal::{LIBRARY_DIR, LIBRARY_HELD};
    let mut a = app();
    let row = |pages: &[mdshared_ui::settings::pages::Page]| {
        pages
            .iter()
            .flat_map(|p| p.items.iter())
            .find(|it| it.row().id() == Some(LIBRARY_DIR))
            .map(|it| it.is_disabled())
            .expect("the library row")
    };
    assert!(!row(&a.settings_pages()), "free with nothing open");
    assert!(a.parts_demo("parts-review"));
    assert!(row(&a.settings_pages()), "{LIBRARY_HELD}");
    a.parts_review = None;
    assert!(a.plan_demo("folder-sections"));
    assert!(row(&a.settings_pages()), "the import card holds it too");
}

/// "Add a folder to the library": the card's own "Settings" link opened Settings behind the
/// card, which then took the clicks meant for Settings. Settings is in front now, and the card
/// comes back as it was.
#[test]
fn settings_from_a_card_is_in_front_of_it() {
    let mut a = app();
    a.size = (1280, 800);
    assert!(a.plan_demo("folder-sections"));
    let before = frame(&mut a);
    a.ai_open_settings();
    assert!(a.ui.settings.is_some());
    assert!(!a.plan_is_open(), "the card is behind Settings");
    let with = frame(&mut a);
    let kept = a.importer.take();
    let without = frame(&mut a);
    a.importer = kept;
    assert!(with == without, "the card is not drawn over Settings");
    a.close_settings();
    assert!(a.plan_is_open(), "the card is back");
    assert!(frame(&mut a) == before, "as it was");
}

/// An answer that comes in while Settings is open opens its review behind it: the library row
/// is off before Settings takes the next move of the pointer, key or click.
#[test]
fn a_review_that_comes_while_settings_is_open_holds_the_library_folder() {
    use crate::app::modal::LIBRARY_DIR;
    let mut a = app();
    a.size = (1280, 800);
    a.open_settings_at(crate::app::modal::NOTES_LIBRARY);
    a.compose();
    let held = |a: &App| {
        a.ui.settings
            .as_ref()
            .expect("Settings")
            .pages()
            .iter()
            .flat_map(|p| p.items.iter())
            .any(|it| it.row().id() == Some(LIBRARY_DIR) && it.is_disabled())
    };
    assert!(!held(&a), "free with nothing open");
    assert!(a.parts_demo("parts-review"));
    assert!(!a.parts_review_open(), "the review is behind Settings");
    a.pointer_moved(10.0, 10.0);
    assert!(held(&a), "held once the pointer moves");
    a.parts_review = None;
    a.pointer_moved(12.0, 12.0);
    assert!(!held(&a), "and free again once the review is gone");
}
