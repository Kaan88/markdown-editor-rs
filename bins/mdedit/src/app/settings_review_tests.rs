//! Settings opened during an AI review: the review waits behind it, neither drawn nor taking a
//! key or a click, and comes back as it was, its ticks, scroll and renames with it. A change in
//! Settings that would make the review wrong is refused (the library folder) or said when it
//! matters (Run again with the AI off).

use super::files_tests::{app, open_now, scratch};
use super::task_tests::apply_file_review;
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
    // The engine of the AI tests, so that nothing here reads this machine's environment.
    super::ai_tests::engine();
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
/// The task window on Edit each over one file, its request answered by the AI tests' engine:
/// the file's review is open over the window. The app, the scratch folder and the file.
fn edit_each(tag: &str) -> (App, PathBuf, PathBuf) {
    super::ai_tests::engine();
    let dir = scratch(tag);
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
    (a, dir, pasta)
}

#[test]
fn an_edit_each_review_survives_settings() {
    let (mut a, _dir, pasta) = edit_each("settings-review-edit-each");
    let was = "# Pasta\n\nBoil it.\n";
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
    assert_eq!(std::fs::read_to_string(&pasta).expect("before Apply"), was);
    apply_file_review(&mut a);
    let now = std::fs::read_to_string(&pasta).expect("pasta");
    assert_eq!(
        now,
        "# Done\n",
        "Apply should write the review after Settings (blocked {:?}, toast {:?})",
        a.ai.review().and_then(|rv| rv.blocked.as_deref()),
        a.docs.toast(Instant::now())
    );
}

/// File its parts: the filing review waits behind Settings with a part unticked, a heading
/// being renamed and its list scrolled, and comes back so. A guard: this review was already
/// hidden behind Settings (`parts_review_open`) before D-311, so this test passed then too.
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

/// Whether Settings, opened now on the Notes library page, holds the folder: the row is off,
/// and a press on its Choose… chooses nothing.
fn library_held(a: &mut App) -> bool {
    use crate::app::modal::{LIBRARY_CHOOSE, LIBRARY_DIR, NOTES_LIBRARY};
    a.open_settings_at(NOTES_LIBRARY);
    a.compose();
    let f = a.ui.settings.as_mut().expect("Settings");
    let off = f
        .pages()
        .iter()
        .flat_map(|p| p.items.iter())
        .any(|it| it.row().id() == Some(LIBRARY_DIR) && it.is_disabled());
    let b = f.button_rect(LIBRARY_CHOOSE);
    assert!(b.w > 0.0, "Choose… is drawn");
    let pressed = f.press(b.cx(), b.cy(), Default::default(), 1);
    let released = f.release(b.cx(), b.cy());
    let chose = [pressed, released]
        .iter()
        .any(|o| matches!(o, Out::Action(id) if *id == LIBRARY_CHOOSE));
    assert_eq!(chose, !off, "Choose… is off exactly when the row is");
    a.close_settings();
    off
}

/// The library folder cannot change under a plan made for it: while the task window (open or
/// parked), the filing review, a plan screen (open, kept by Escape or behind the split panel),
/// the move, import or note card, or a file's review (shown or kept after its window closed)
/// holds one, Settings' library row and its Choose… are off, with the reason.
#[test]
fn the_library_folder_is_held_while_a_plan_for_it_is_open() {
    let mut a = app();
    a.size = (1280, 800);
    assert!(!library_held(&mut a), "free with nothing open");
    assert!(a.parts_demo("parts-review"));
    assert!(library_held(&mut a), "the filing review");
    a.parts_review = None;
    for (name, open) in [
        (
            "folder-sections",
            App::plan_demo as fn(&mut App, &str) -> bool,
        ),
        ("split", App::plan_demo),
        ("move", App::move_demo),
        ("ready", App::note_demo),
    ] {
        let mut a = app();
        a.size = (1280, 800);
        assert!(open(&mut a, name), "{name}");
        assert!(library_held(&mut a), "{name}");
    }
    // The task window, open and then parked by "Show what is sent".
    let dir = scratch("settings-held-task");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.task_open(TaskKind::File, Vec::new());
    let pasta = dir.join("pasta.md");
    std::fs::write(&pasta, "# Pasta\n").expect("pasta");
    a.task_add_paths(vec![pasta]);
    assert!(library_held(&mut a), "the task window");
    a.task_show_sent();
    assert!(a.task.is_none() && a.task_parked.is_some(), "parked");
    assert!(library_held(&mut a), "the parked task window");
}

/// A plan Escape kept, and one behind the split panel, hold the folder: Show writes the kept
/// one into the folder it was made for.
#[test]
fn a_kept_plan_and_one_behind_the_split_panel_hold_the_folder() {
    let mut a = app();
    a.size = (1280, 800);
    assert!(a.plan_demo("split-gaps"));
    a.compose();
    key(&mut a, KeyName::Space);
    key(&mut a, KeyName::Escape);
    assert!(a.plan.is_none() && a.plan_parked.is_some(), "kept");
    assert!(library_held(&mut a), "the kept plan");
    a.plan_drop();
    assert!(!library_held(&mut a));
    a.plan_behind = crate::plan_demo::screen("split");
    assert!(library_held(&mut a), "the plan behind the split panel");
}

/// A file's review kept by Escape, its window then closed: Apply writes its record into the
/// library, so the folder is held until it is applied or discarded.
#[test]
fn a_kept_file_review_holds_the_folder() {
    let (mut a, _dir, _pasta) = edit_each("settings-held-kept");
    key(&mut a, KeyName::Escape);
    assert!(a.ai.panel.is_none() && a.ai.kept.is_some(), "kept");
    a.task_close();
    assert!(
        a.task.is_none() && a.task_parked.is_none(),
        "the window is closed"
    );
    assert!(library_held(&mut a), "the kept review");
}

/// A folder picker's answer that comes after Settings' row was pressed (the picker is a window
/// of its own on Linux and macOS) is refused while the folder is held, and says so.
#[test]
fn a_late_folder_answer_is_refused_while_the_folder_is_held() {
    use crate::app::modal::LIBRARY_REFUSED;
    let mut a = app();
    assert!(a.parts_demo("parts-review"));
    let before = a.docs.prefs.library_dir.clone();
    a.library_dir_picked(scratch("settings-held-elsewhere"));
    assert_eq!(a.docs.prefs.library_dir, before, "the folder is as it was");
    assert_eq!(a.docs.toast(Instant::now()), Some(LIBRARY_REFUSED));
    a.parts_review = None;
    let other = scratch("settings-held-free");
    a.library_dir_picked(other.clone());
    assert_eq!(
        a.docs.prefs.library_dir,
        other.to_string_lossy(),
        "free again"
    );
}

/// Typing in the held library row changes nothing: it takes no key and no click.
#[test]
fn a_press_and_typing_on_the_held_row_do_nothing() {
    use crate::app::modal::{LIBRARY_DIR, NOTES_LIBRARY};
    let mut a = app();
    a.size = (1280, 800);
    assert!(a.parts_demo("parts-review"));
    a.open_settings_at(NOTES_LIBRARY);
    a.compose();
    let field =
        a.ui.settings
            .as_ref()
            .expect("Settings")
            .control_rect(LIBRARY_DIR);
    assert!(field.w > 0.0, "the row is drawn");
    let before = a.docs.prefs.library_dir.clone();
    a.pointer_moved(field.cx(), field.cy());
    a.left_press();
    a.left_release();
    for c in ['x', 'y'] {
        a.key_pressed(Key::Name(KeyName::Char(c)), Some(&c.to_string()));
    }
    key(&mut a, KeyName::Enter);
    assert_eq!(a.docs.prefs.library_dir, before, "nothing typed reached it");
    assert!(a.parts_review.is_some(), "and the review is still there");
}

/// Escape closes Settings and nothing else: the review it stood in front of is in front again,
/// as it was.
#[test]
fn escape_closes_only_settings() {
    let mut a = editor_review("settings-review-escape");
    let state = review_state(&a);
    a.command(C::Settings);
    key(&mut a, KeyName::Escape);
    assert!(a.ui.settings.is_none(), "Settings closed");
    assert!(a.ai_panel_open(), "the review did not");
    assert_eq!(review_state(&a), state);
    assert!(a.ai.kept.is_none(), "and it was not put away either");
}

/// A press held on the review's scroll bar when Settings opens (on a Mac, Cmd+, in the app menu
/// comes in the middle of a drag) is let go: after Settings closes, a move with no button down
/// does not drag the list.
#[test]
fn settings_lets_go_of_a_press_held_on_the_review() {
    let mut a = editor_review("settings-review-held");
    let (track, thumb) = {
        let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
            panic!("no review");
        };
        crate::hunks_ui::bar(rv.list.area, &rv.list).expect("the list has a scroll bar")
    };
    a.pointer_moved(thumb.cx(), thumb.cy());
    a.left_press();
    let state = review_state(&a);
    a.woken(Wake::Menu(mdshared_ui::menu_bar::AppCommand::Settings));
    assert!(a.ui.settings.is_some());
    a.close_settings();
    a.pointer_moved(thumb.cx(), track.y + 2.0);
    a.compose();
    assert_eq!(review_state(&a), state, "the move did not drag the list");
}

/// Edit… for the saved prompts opens a tab, which the task window, a plan screen or card, or
/// the filing review would stand in front of: Settings holds it while one is there, and offers
/// it over the editor's own review, which is kept.
#[test]
fn edit_saved_prompts_is_held_while_its_tab_would_be_covered() {
    use crate::app::modal::{AI_PROMPTS, AI_REWRITE};
    let held = |a: &mut App| {
        a.open_settings_at(AI_REWRITE);
        let off =
            a.ui.settings
                .as_ref()
                .expect("Settings")
                .pages()
                .iter()
                .flat_map(|p| p.items.iter())
                .any(|it| it.row().id() == Some(AI_PROMPTS) && it.is_disabled());
        a.close_settings();
        off
    };
    let mut a = editor_review("settings-prompts-held");
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    assert!(!held(&mut a), "over the editor's review");
    for (name, open) in [
        (
            "parts-review",
            App::parts_demo as fn(&mut App, &str) -> bool,
        ),
        ("split", App::plan_demo),
        ("folder-sections", App::plan_demo),
    ] {
        let mut a = app();
        a.docs.prefs.ai_connection = Connection::ClaudeApi;
        assert!(open(&mut a, name), "{name}");
        assert!(held(&mut a), "{name}");
    }
}

/// Edit… on the split panel closes it as Close does: the plan screen it stood in front of comes
/// back rather than staying behind a panel that is gone.
#[test]
fn edit_saved_prompts_over_the_split_panel_brings_the_plan_back() {
    let mut a = app();
    a.session_path = Some(scratch("settings-prompts-split").join("settings.ini"));
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    assert!(a.plan_demo("split"));
    a.split_open_panel();
    assert!(
        a.plan.is_none() && a.plan_behind.is_some(),
        "the panel is in front"
    );
    a.ai_edit_prompts();
    assert!(a.ai.panel.is_none(), "the panel closed");
    assert!(
        a.plan_behind.is_none() && a.plan.is_some(),
        "and the plan is back"
    );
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
