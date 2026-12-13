//! "Move the notes…" through the window: the group row's menu opens the card with the plan's
//! rows, a blocked row stays unticked, an unsaved library file refuses the move with nothing
//! moved, a move writes and is listed in "AI runs…", and undo from there puts it back.

use super::files_tests::{open_now, scratch, type_text};
use super::library_write_tests::{app_in, press, slash};
use super::*;
use crate::commands::CommandId as C;
use crate::keys::KeyName;
use crate::ui::LibAct;
use mdedit_core::moves::Verdict;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn toast(a: &App) -> String {
    a.docs
        .toast(Instant::now())
        .map(str::to_string)
        .unwrap_or_default()
}

/// A group Work whose folder is `dir/Work`, listing two notes under `## Projects` that are not in
/// `Work/Projects`: `plan.md` (free to move) and `budget.md` (a `budget.md` is there already).
struct Lib {
    dir: PathBuf,
    library: PathBuf,
    file: PathBuf,
    plan: PathBuf,
    budget: PathBuf,
    text: String,
}

fn lib(tag: &str) -> (App, Lib) {
    let dir = scratch(tag);
    let library = dir.join("library");
    let home = dir.join("Work");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(home.join("Inbox")).unwrap();
    std::fs::create_dir_all(home.join("Old")).unwrap();
    std::fs::create_dir_all(home.join("Projects")).unwrap();
    let plan = home.join("Inbox").join("plan.md");
    let budget = home.join("Old").join("budget.md");
    std::fs::write(&plan, "# Plan\n").unwrap();
    std::fs::write(&budget, "# Budget\n").unwrap();
    std::fs::write(
        home.join("Projects").join("budget.md"),
        "# Another budget\n",
    )
    .unwrap();
    let text = format!(
        "# Work\nhome: {}\n\n## Projects\n\n- [Plan]({})\n- [Budget]({})\n",
        slash(&home),
        slash(&plan),
        slash(&budget)
    );
    let file = library.join("Work.md");
    std::fs::write(&file, &text).unwrap();
    let mut a = app_in(&dir);
    a.command(C::ToggleLibraryPane);
    (
        a,
        Lib {
            dir,
            library,
            file,
            plan,
            budget,
            text,
        },
    )
}

/// The group's row menu, "Move the notes…".
fn open_card(a: &mut App) {
    assert!(
        matches!(
            a.ui.library.rows.first().map(|r| &r.kind),
            Some(crate::library_pane::Kind::Group)
        ),
        "the first row is the group"
    );
    a.act(Act::Library(LibAct::MoveNotes, 0));
    a.compose();
}

#[test]
fn the_group_menu_offers_move_the_notes_and_it_opens_the_card_with_the_plans_rows() {
    let (mut a, l) = lib("move-open");
    let row = &a.ui.library.rows[0];
    let menu =
        crate::overlays::library_row_menu(&row.kind, row.home.as_deref(), 0, true, 0.0, 0.0, false);
    assert!(
        menu.items
            .iter()
            .any(|i| i.id == Act::Library(LibAct::MoveNotes, 0)),
        "the group's menu has Move the notes…"
    );
    open_card(&mut a);
    let card = a.mover.as_ref().expect("the card is open");
    assert!(a.plan_is_open(), "the card takes the window's events");
    let rows = &card.plan.rows;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].title, "Plan");
    assert!(mdshared_app::paths::same_path(&rows[0].from, &l.plan));
    assert!(rows[0].to.ends_with(Path::new("Work/Projects/plan.md")));
    assert_eq!(rows[0].verdict, Verdict::Ready);
    assert!(rows[0].ticked, "a ready row comes ticked");
    assert_eq!(rows[1].title, "Budget");
    assert_eq!(rows[1].verdict, Verdict::Taken);
    assert!(!rows[1].ticked);
    assert_eq!(
        crate::move_ui::title(&card.plan),
        "Move the notes to match the headings"
    );
    // Escape closes it, and nothing moved.
    press(&mut a, KeyName::Escape);
    assert!(a.mover.is_none());
    assert!(l.plan.is_file());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_group_with_nothing_to_move_says_so_and_opens_nothing() {
    let (mut a, l) = lib("move-nothing");
    // Every note where its heading puts it.
    let home = l.dir.join("Work");
    let at = home.join("Projects").join("plan.md");
    std::fs::rename(&l.plan, &at).unwrap();
    std::fs::write(
        &l.file,
        format!(
            "# Work\nhome: {}\n\n## Projects\n\n- [Plan]({})\n",
            slash(&home),
            slash(&at)
        ),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    open_card(&mut a);
    assert!(a.mover.is_none(), "no card");
    assert!(
        toast(&a).contains("already where it belongs"),
        "{}",
        toast(&a)
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_blocked_row_cannot_be_ticked_in_the_window() {
    let (mut a, l) = lib("move-blocked");
    open_card(&mut a);
    // Down to the taken row, then Space; then a click on its tick box.
    press(&mut a, KeyName::Down);
    assert_eq!(a.mover.as_ref().map(|m| m.sel), Some(1));
    press(&mut a, KeyName::Space);
    assert!(!a.mover.as_ref().unwrap().plan.rows[1].ticked);
    let (x, y) = {
        let card = a.mover.as_ref().unwrap();
        let g = card.geo();
        let r = card.rows().rect(g.list, 1);
        (r.x + 20.0, r.cy())
    };
    a.pointer_moved(x, y);
    a.ui.mouse = (x, y);
    a.plan_press();
    a.plan_release();
    assert!(!a.mover.as_ref().unwrap().plan.rows[1].ticked);
    let request = a.mover.as_ref().unwrap().plan.request();
    assert_eq!(request.rows.len(), 1, "only the ready row would move");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn move_with_the_library_file_open_and_unsaved_is_refused_and_nothing_moves() {
    let (mut a, l) = lib("move-unsaved");
    open_now(&mut a, &l.file);
    type_text(&mut a, "x");
    assert!(a.docs.active_doc().is_some_and(|d| d.modified()));
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let card = a.mover.as_ref().expect("the card stays open");
    let why = card.refusal.clone().unwrap_or_default();
    assert!(
        why.starts_with("The move could not start:") && why.contains("Work.md"),
        "{why}"
    );
    assert!(card.plan.rows[0].ticked, "the ticks are kept");
    // Nothing on disk changed.
    assert!(l.plan.is_file());
    assert!(!l.dir.join("Work/Projects/plan.md").exists());
    assert_eq!(read(&l.file), l.text);
    assert!(
        mdedit_core::runs::list_all(&l.library).0.is_empty(),
        "no record"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn move_moves_the_ticked_note_rewrites_its_line_and_lists_the_run() {
    let (mut a, l) = lib("move-write");
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    assert!(a.mover.is_none(), "the card closes when it moves");
    let to = l.dir.join("Work").join("Projects").join("plan.md");
    assert_eq!(read(&to), "# Plan\n");
    assert!(!l.plan.exists(), "moved, not copied");
    assert!(l.budget.is_file(), "the blocked note stays");
    let text = read(&l.file);
    assert!(
        text.contains(&format!("- [Plan]({})", slash(&to))),
        "{text}"
    );
    assert!(
        text.contains(&format!("- [Budget]({})", slash(&l.budget))),
        "{text}"
    );
    // The folder it left is the owner's, outside the library: the core removes only folders
    // inside the library, so it stays.
    assert!(l.dir.join("Work").join("Inbox").is_dir());
    // The library the pane shows is the new one.
    assert!(
        a.docs
            .library
            .entries()
            .any(|(_, e)| mdshared_app::paths::same_path(&e.path, &to))
    );
    // The report, with the way to undo it.
    let outcome = a.ui.results.replace.outcome.as_ref().expect("the report");
    assert!(
        outcome.title.starts_with("Moved 1 file"),
        "{}",
        outcome.title
    );
    assert!(outcome.run.is_some());
    assert!(
        outcome.rows.iter().any(|r| matches!(
            r,
            crate::replace_ui::OutRow::Skipped { why, .. } if why == "there is already a file called this"
        )),
        "the kept row says why"
    );
    // "AI runs…" lists it, as a move.
    a.open_runs();
    assert_eq!(a.ui.runs.list.len(), 1);
    assert_eq!(a.ui.runs.list[0].record.kind, mdedit_core::runs::Kind::Move);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn undo_from_ai_runs_puts_the_move_back() {
    let (mut a, l) = lib("move-undo");
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let to = l.dir.join("Work").join("Projects").join("plan.md");
    assert!(to.is_file());
    a.open_runs();
    let path = a.ui.runs.list[0].path.clone();
    a.run_undo_ask(path.clone());
    assert_eq!(
        a.ui.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::RunUndo)
    );
    let (_, sentence, can) = a.ui.runs.undo.clone().expect("the question");
    assert!(can, "{sentence}");
    assert!(sentence.contains("1 file"), "{sentence}");
    assert!(to.is_file(), "nothing goes back before the answer");
    a.run_undo_for_test(path.clone());
    assert!(l.plan.is_file(), "the note is back");
    assert_eq!(read(&l.plan), "# Plan\n");
    assert!(!to.exists());
    assert_eq!(read(&l.file), l.text, "the line says what it said");
    let record = mdedit_core::runs::load(&path, &l.library).expect("the record stays");
    assert_eq!(record.state, mdedit_core::runs::State::Undone);
    let outcome = a.ui.results.replace.outcome.as_ref().expect("the report");
    assert!(
        outcome.title.starts_with("Undid the move"),
        "{}",
        outcome.title
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn pin_move_undo_keeps_the_reviewed_journal_on_the_worker() {
    use mdedit_core::runs;

    let (mut a, l) = lib("checked-move-undo-worker");
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let to = l.dir.join("Work/Projects/plan.md");
    let run = runs::list(&l.library).pop().unwrap();
    assert_eq!(run.record.version, runs::RECORD_VERSION_MOVE_OWNERS);
    a.run_undo_ask(run.path.clone());
    assert!(a.ui.runs.undo.as_ref().unwrap().2);

    a.split_background_in_test = true;
    let turn = a.library_opens.writer_turn();
    let stopped = turn.lock().unwrap();
    assert!(!a.run_undo(run.path.clone()));
    let job = a
        .split_job
        .as_ref()
        .expect("confirmed Move Undo was dispatched");
    assert!(job.take().is_none());
    assert!(to.exists() && !l.plan.exists());
    drop(stopped);
    let deadline = Instant::now() + Duration::from_secs(10);
    while a.split_job.is_some() {
        assert!(Instant::now() < deadline);
        a.split_take_written();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(l.plan.exists() && !to.exists(), "{}", toast(&a));
    assert_eq!(
        runs::load(&run.path, &l.library).unwrap().state,
        runs::State::Undone
    );
    let _ = std::fs::remove_dir_all(l.dir);
}

#[test]
fn pin_released_move_shows_pairs_and_edits_before_tokened_undo() {
    use mdedit_core::runs;

    let (mut a, l) = lib("unsigned-v1-move");
    let original = l.library.join("incoming/plan.md");
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    std::fs::write(&original, "# Plan\n").unwrap();
    std::fs::write(
        &l.file,
        format!(
            "# Work\nhome: {}\n\n## Projects\n\n- [Plan](incoming/plan.md)\n",
            slash(&l.dir.join("Work"))
        ),
    )
    .unwrap();
    a.library_changed();
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let target = l.dir.join("Work/Projects/plan.md");
    let run = runs::list(&l.library).pop().unwrap();
    let mut old = run.record;
    old.version = runs::RECORD_VERSION;
    old.originals.clear();
    std::fs::write(&run.path, old.to_json(&l.library)).unwrap();
    assert!(!original.exists() && target.exists());

    a.run_undo_ask(run.path.clone());
    let (_, body, can) =
        a.ui.runs
            .undo
            .as_ref()
            .expect("the older move is reviewable");
    assert!(*can, "{body}");
    for part in ["plan.md", "Before:", "After:", "incoming/plan.md"] {
        assert!(body.contains(part), "missing {part}: {body}");
    }
    assert!(target.exists() && !original.exists(), "review is read-only");
    assert!(a.run_undo(run.path.clone()), "{}", toast(&a));
    assert_eq!(read(&original), "# Plan\n");
    assert!(!target.exists());
    let saved = runs::load(&run.path, &l.library).unwrap();
    assert_eq!(saved.version, runs::RECORD_VERSION_MOVE_OWNERS);
    assert_eq!(saved.state, runs::State::Undone);
    let _ = std::fs::remove_dir_all(l.dir);
}

#[test]
fn pin_legacy_review_names_the_note_kept_to_preserve_a_link() {
    use mdedit_core::runs;
    let (mut a, l) = lib("signed-v1-kept-link");
    let home = l.dir.join("Work");
    let library = &l.library;
    let original = library.join("Work/plan.md");
    let other = library.join("Work/budget.md");
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    std::fs::write(&original, "[Costs](budget.md)\n").unwrap();
    std::fs::write(&other, "# Budget\n").unwrap();
    std::fs::write(
        &l.file,
        format!(
            "# Work\nhome: {}\n\n- [Plan](Work/plan.md)\n- [Costs](Work/budget.md)\n",
            slash(&home)
        ),
    )
    .unwrap();
    a.library_changed();
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let run = runs::list(library).pop().unwrap();
    let mut old = run.record;
    old.version = runs::RECORD_VERSION;
    old.originals.clear();
    old.close(&run.path, library).unwrap();
    let note = home.join("plan.md");
    let budget = home.join("budget.md");
    assert!(note.is_file() && budget.is_file());
    std::fs::write(&budget, "# Budget\n\nUpdated after moving.\n").unwrap();
    a.run_undo_ask(run.path);
    let (_, body, can) = a.ui.runs.undo.as_ref().unwrap();
    assert!(!*can, "{body}");
    assert!(
        body.contains("Kept:") && body.contains("restored link"),
        "{body}"
    );
    assert!(note.is_file() && budget.is_file());
    let _ = std::fs::remove_dir_all(l.dir);
}

#[test]
fn pin_released_library_move_reviews_the_independently_chosen_return_folder() {
    use mdedit_core::{moves, runs};
    let dir = scratch("unsigned-v1-whole-library");
    let old = dir.join("previous-library");
    let new = dir.join("library");
    std::fs::create_dir_all(old.join("Work")).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    let body = "# Work\n\n- [Plan](Work/plan.md)\n";
    std::fs::write(old.join("Work.md"), body).unwrap();
    std::fs::write(old.join("Work/plan.md"), "# Plan\n").unwrap();
    let mut a = app_in(&dir);
    a.move_open(crate::move_ui::MoveCard::new(moves::plan_library(
        &old, &new,
    )));
    // Exercise the same writer, including its signed Move journal.
    a.move_wait_in_test = true;
    a.move_write();
    let mut run = runs::list(&new)
        .pop()
        .unwrap_or_else(|| panic!("missing move: {}", toast(&a)));
    run.record.version = runs::RECORD_VERSION;
    run.record.originals.clear();
    std::fs::write(&run.path, run.record.to_json(&new)).unwrap();
    std::fs::create_dir_all(&old).unwrap();
    a.run_undo_ask(run.path.clone());
    assert!(a.ui.runs.move_review.as_ref().unwrap().choose_root);
    let serial = a.ui.dialog.as_ref().unwrap().serial;
    a.move_return_folder_picked(run.path.clone(), serial, old.clone());
    let (_, review, can) = a.ui.runs.undo.as_ref().unwrap();
    assert!(*can && review.contains("previous-library"), "{review}");
    assert!(new.join("Work/plan.md").is_file());
    assert!(a.run_undo(run.path), "{}", toast(&a));
    assert_eq!(read(&old.join("Work/plan.md")), "# Plan\n");
    assert_eq!(read(&old.join("Work.md")), body);
    assert!(!new.join("Work/plan.md").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tab_open_on_a_moved_note_follows_it() {
    let (mut a, l) = lib("move-tab");
    open_now(&mut a, &l.plan);
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let to = l.dir.join("Work").join("Projects").join("plan.md");
    let path = a.docs.active_doc().and_then(|d| d.path.clone()).unwrap();
    assert!(mdshared_app::paths::same_path(&path, &to), "{path:?}");
    // The recent files follow it too, in their order (audit 4, F11d).
    let recents = a.docs.recents.paths().to_vec();
    assert!(
        recents
            .iter()
            .any(|p| mdshared_app::paths::same_path(p, &to)),
        "{recents:?}"
    );
    assert!(
        !recents
            .iter()
            .any(|p| mdshared_app::paths::same_path(p, &l.plan)),
        "{recents:?}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, F11d: a moved file that is not open still leaves the recent files, its place and
/// its bookmarks on its new path, the others where they were.
#[test]
fn a_move_takes_the_recent_files_place_and_bookmarks_with_it() {
    let mut a = super::files_tests::app();
    let dir = super::files_tests::scratch("move-follow");
    let (one, two, three) = (dir.join("one.md"), dir.join("two.md"), dir.join("three.md"));
    let to = dir.join("moved").join("two.md");
    for p in [&one, &two, &three] {
        a.docs.recents.add(p.clone());
    }
    a.docs.marks.put(&two, &[3, 7]);
    let place = crate::places::Place {
        line: 12,
        ..Default::default()
    };
    a.docs.places.put(&two, place);
    a.docs
        .follow_resolved_move(&two, &mdshared_app::paths::canonical_or_absolute(&to));
    let recents = a.docs.recents.paths().to_vec();
    let want = [&three, &to, &one];
    assert_eq!(recents.len(), 3, "{recents:?}");
    for (got, want) in recents.iter().zip(want) {
        assert!(mdshared_app::paths::same_path(got, want), "{recents:?}");
    }
    assert_eq!(a.docs.marks.lines(&to), Some(&[3, 7][..]));
    assert_eq!(a.docs.marks.lines(&two), None);
    assert_eq!(a.docs.places.get(&to).map(|p| p.line), Some(12));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_move_demo_draws_and_moves_nothing() {
    let mut a = super::files_tests::app();
    assert!(a.move_demo("move"));
    press(&mut a, KeyName::Enter);
    let card = a.mover.as_ref().expect("the card stays");
    assert!(card.demo);
    assert!(
        card.refusal
            .as_deref()
            .unwrap_or("")
            .contains("moves nothing")
    );
    press(&mut a, KeyName::Escape);
    assert!(a.mover.is_none());
    for name in crate::move_ui::NAMES {
        let mut a = super::files_tests::app();
        assert!(a.move_demo(name), "{name}");
        a.compose();
    }
}

#[test]
fn a_moved_note_takes_its_picture_rewrites_its_other_link_and_undo_puts_both_back() {
    let (mut a, l) = lib("move-pics");
    let inbox = l.dir.join("Work").join("Inbox");
    let note = "# Plan\n\n![](img/p.png)\n![](img/s.png)\n";
    std::fs::write(&l.plan, note).unwrap();
    std::fs::create_dir_all(inbox.join("img")).unwrap();
    std::fs::write(inbox.join("img").join("p.png"), "only the plan's").unwrap();
    std::fs::write(inbox.join("img").join("s.png"), "shared").unwrap();
    // Another note in the folder uses `s.png` too.
    std::fs::write(inbox.join("other.md"), "![](img/s.png)\n").unwrap();
    open_card(&mut a);
    let card = a.mover.as_ref().expect("the card is open");
    assert_eq!(
        crate::move_ui::aside(&card.plan.rows[0]).as_deref(),
        Some("and 1 picture \u{00B7} 1 link rewritten")
    );
    press(&mut a, KeyName::Enter);
    let projects = l.dir.join("Work").join("Projects");
    assert_eq!(read(&projects.join("img").join("p.png")), "only the plan's");
    assert!(!inbox.join("img").join("p.png").exists());
    assert!(
        inbox.join("img").join("s.png").is_file(),
        "the shared one stays"
    );
    assert_eq!(
        read(&projects.join("plan.md")),
        "# Plan\n\n![](img/p.png)\n![](../Inbox/img/s.png)\n"
    );
    let outcome = a.ui.results.replace.outcome.as_ref().expect("the report");
    for head in [
        "Went with their notes (1)",
        "Links rewritten to the files that stay (1)",
    ] {
        assert!(
            outcome
                .rows
                .iter()
                .any(|r| matches!(r, crate::replace_ui::OutRow::Heading(h) if h == head)),
            "{head}"
        );
    }
    a.open_runs();
    let path = a.ui.runs.list[0].path.clone();
    a.run_undo_ask(path.clone());
    a.run_undo_for_test(path);
    assert_eq!(read(&l.plan), note, "the links say what they said");
    assert_eq!(read(&inbox.join("img").join("p.png")), "only the plan's");
    assert!(!projects.join("img").exists());
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Release review 1.8.0, 12: the answer to a move's undo question is good only for what the
/// question said. A file changed on disk since, so that undo would now leave it, asks again
/// and undoes nothing on the old answer.
#[test]
fn a_move_undo_answered_after_its_files_changed_asks_again() {
    let (mut a, l) = lib("move-undo-stale");
    open_card(&mut a);
    press(&mut a, KeyName::Enter);
    let to = l.dir.join("Work").join("Projects").join("plan.md");
    assert!(to.is_file());
    a.open_runs();
    let path = a.ui.runs.list[0].path.clone();
    a.run_undo_ask(path.clone());
    let (_, asked, can) = a.ui.runs.undo.clone().expect("the question");
    assert!(can, "{asked}");
    // The owner goes on writing in the moved note while the question is open.
    std::fs::write(&to, "# Plan\n\nMore, written since.\n").unwrap();
    assert!(
        !a.run_undo(path.clone()),
        "nothing is undone on the old answer"
    );
    assert_eq!(read(&to), "# Plan\n\nMore, written since.\n");
    assert!(!l.plan.exists(), "the note was not put back");
    let (_, now, _) = a.ui.runs.undo.clone().expect("asked again");
    assert_ne!(now, asked, "the question says what undo does now");
    assert_eq!(
        a.ui.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::RunUndo)
    );
    let record = mdedit_core::runs::load(&path, &l.library).expect("the record");
    assert_ne!(record.state, mdedit_core::runs::State::Undone);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn gap_mover_release_after_focus_loss_does_nothing() {
    let (mut a, l) = lib("gap-move-focus");
    open_card(&mut a);
    a.compose();
    let button = a
        .mover
        .as_ref()
        .unwrap()
        .spots
        .iter()
        .find(|(h, _)| *h == crate::move_ui::MHit::Move)
        .unwrap()
        .1;
    a.ui.mouse = (button.cx(), button.cy());
    a.plan_press();
    assert_eq!(
        a.mover.as_ref().unwrap().pressed,
        Some(crate::move_ui::MHit::Move)
    );
    a.on_window_event(WindowEvent::Focused(false));
    a.plan_release();
    assert!(a.mover.is_some() && l.plan.is_file());
}

#[test]
fn release_gate_a_utf16_note_counts_as_a_picture_user() {
    let (mut a, l) = lib("move-picture-utf16");
    let picture = l.plan.with_file_name("only.png");
    let reader = l.plan.with_file_name("reader.md");
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    let text: Vec<_> = "\u{feff}# Reader\n![picture](only.png)\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&reader, text).unwrap();
    open_card(&mut a);
    let carry = a.mover.as_ref().unwrap().plan.rows[0]
        .carry
        .as_ref()
        .unwrap();
    assert!(
        carry.files.is_empty(),
        "another note still uses the picture"
    );
}

#[test]
fn release_gate_a_late_picture_user_refuses_the_approved_move() {
    let (mut a, l) = lib("move-picture-late");
    let picture = l.plan.with_file_name("only.png");
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    open_card(&mut a);
    assert_eq!(
        a.mover.as_ref().unwrap().plan.rows[0]
            .carry
            .as_ref()
            .unwrap()
            .files
            .len(),
        1
    );
    std::fs::write(l.plan.with_file_name("late.md"), "![picture](only.png)\n").unwrap();
    a.move_write();
    assert!(l.plan.is_file() && picture.is_file());
    assert!(
        toast(&a).contains("Open the move plan again"),
        "{}",
        toast(&a)
    );
}

#[cfg(unix)]
#[test]
fn release_gate_selecting_a_group_prefers_its_exact_case() {
    let (mut a, l) = lib("move-exact-case");
    let lower = l.file.with_file_name("work.md");
    let file = std::fs::File::create_new(&lower);
    let Ok(mut file) = file else { return };
    use std::io::Write;
    writeln!(
        file,
        "{}",
        l.text.replacen("# Work", "# The lower-case group", 1)
    )
    .unwrap();
    a.move_open_group(&lower);
    assert_eq!(
        a.mover.as_ref().unwrap().plan.group.as_ref().unwrap().file,
        lower
    );
}

#[test]
fn release_known_move_rechecks_the_full_library_at_confirmation() {
    let (mut a, l) = lib("move-over-group-limit");
    open_card(&mut a);
    for i in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(l.library.join(format!("extra-{i:04}.md")), "# Extra\n").unwrap();
    }
    a.move_write();
    assert!(l.plan.is_file());
    assert_eq!(read(&l.file), l.text);
    assert!(a.mover.is_some());
    assert!(toast(&a).contains("checked in full"), "{}", toast(&a));
}

#[test]
fn gap_move_checks_every_group_before_planning_carried_files() {
    let (mut a, l) = lib("gap-carry-incomplete");
    std::fs::write(
        l.library.join("other.md"),
        vec![b'x'; mdshared_app::library::MAX_FILE_BYTES + 1],
    )
    .unwrap();
    a.move_open_group(&l.file);
    assert!(a.mover.is_none());
    assert!(toast(&a).contains("checked in full"), "{}", toast(&a));
}

#[test]
fn gap_move_preview_reads_the_checked_snapshot_for_picture_ownership() {
    let (_a, l) = lib("gap-carry-snapshot");
    let pic = l.plan.with_file_name("only.png");
    std::fs::write(&pic, b"picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![pic](only.png)\n").unwrap();
    let elsewhere = l.dir.join("another");
    std::fs::create_dir(&elsewhere).unwrap();
    let other = elsewhere.join("reader.md");
    std::fs::write(&other, "![[only.png]]\n").unwrap();
    let extra = l.library.join("extra.md");
    std::fs::write(
        &extra,
        format!("# Extra\n- [Reader](<{}>)\n", slash(&other)),
    )
    .unwrap();
    let snapshot = crate::library_pane::checked_groups(&l.library).unwrap();
    let group = snapshot.groups.iter().find(|g| g.file == l.file).unwrap();
    let mut plan = mdedit_core::moves::plan_group(&l.library, group);
    std::fs::remove_file(extra).unwrap();
    crate::move_carry::carry(&mut plan, &snapshot);
    assert!(plan.rows[0].carry.as_ref().unwrap().files.is_empty());
}
#[cfg(unix)]
#[test]
fn gap_move_does_not_open_an_unrelated_untitled_fifo_for_its_title() {
    let (mut a, l) = lib("gap-move-title-fifo");
    let pipe = l.dir.join("unrelated.md");
    std::fs::write(
        l.library.join("other.md"),
        format!("# Other\n- <{}>\n", slash(&pipe)),
    )
    .unwrap();
    crate::library_pane::test_read::with_fifo(&pipe, || {
        a.move_open_group(&l.file);
        assert!(a.mover.is_some());
    });
}

#[test]
fn changing_home_or_removing_a_listing_refuses_even_a_picture_free_move() {
    for home_changed in [true, false] {
        let (mut a, l) = lib("move-stale-group");
        open_card(&mut a);
        let changed = if home_changed {
            l.text.replace(
                &format!("home: {}", slash(&l.dir.join("Work"))),
                &format!("home: {}", slash(&l.dir.join("Elsewhere"))),
            )
        } else {
            l.text
                .lines()
                .filter(|line| !line.contains("[Plan]"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        std::fs::write(&l.file, &changed).unwrap();
        a.move_write();
        assert!(a.mover.is_some());
        assert!(l.plan.is_file());
        assert_eq!(read(&l.file), changed);
    }
}

#[test]
fn the_commit_checks_the_ownership_input_after_the_worker_returns() {
    let (mut a, l) = lib("move-user-after-worker");
    let picture = l.plan.with_file_name("only.png");
    let reader = l.plan.with_file_name("reader.md");
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&reader, "# Reader\n").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    open_card(&mut a);
    let req = a.mover.as_ref().unwrap().plan.request();
    assert_eq!(req.rows[0].carry.as_ref().unwrap().files.len(), 1);
    let mut budget = 100_000;
    let result = std::thread::spawn(move || {
        super::moving::revalidate_move(
            &req,
            &std::sync::atomic::AtomicBool::new(false),
            &mut budget,
        )
    })
    .join()
    .unwrap()
    .expect("the worker proved the picture could move");
    std::fs::write(&reader, "# Reader\n![still used](only.png)\n").unwrap();
    a.move_write_checked(Ok(result));
    assert!(a.mover.is_some());
    assert!(l.plan.is_file() && picture.is_file());
}

#[test]
fn case_distinct_pictures_are_both_in_the_approved_request_on_a_case_sensitive_volume() {
    let (mut a, l) = lib("move-picture-case");
    let upper = l.plan.with_file_name("A.png");
    let lower = l.plan.with_file_name("a.png");
    std::fs::write(&upper, b"A").unwrap();
    let Ok(mut file) = std::fs::File::create_new(&lower) else {
        return;
    };
    use std::io::Write;
    file.write_all(b"a").unwrap();
    drop(file);
    std::fs::write(&l.plan, "# Plan\n![upper](A.png)\n![lower](a.png)\n").unwrap();
    open_card(&mut a);
    let req = a.mover.as_ref().unwrap().plan.request();
    let carried = &req.rows[0].carry.as_ref().unwrap().files;
    assert_eq!(carried.len(), 2);
    assert_eq!(carried[0].from, upper);
    assert_eq!(carried[1].from, lower);
    // At this pin the toolkit's macOS preflight folds destinations. Both remain safe until
    // the toolkit accepts the two distinct identities.
    a.move_write();
    if cfg!(target_os = "linux") {
        assert!(a.mover.is_none(), "{}", toast(&a));
        assert!(carried[0].to.is_file() && carried[1].to.is_file());
    } else {
        assert!(a.mover.is_some() && upper.exists() && lower.exists());
    }
}

#[test]
fn apply_waits_for_its_worker_without_blocking_window_input_or_exit() {
    let (mut a, l) = lib("move-async-apply");
    open_now(&mut a, &l.plan);
    open_card(&mut a);
    assert!(a.move_revision.is_some());
    a.move_wait_in_test = false;
    let window = std::thread::current().id();
    let (entered, started) = std::sync::mpsc::channel();
    let (release, ready) = std::sync::mpsc::channel();
    a.move_commit(move |request, stop, budget| {
        assert_ne!(std::thread::current().id(), window);
        entered.send(()).unwrap();
        ready.recv().unwrap();
        super::moving::revalidate_move(request, stop, budget)
    });
    started
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert!(l.plan.exists());
    assert_eq!(
        a.mover.as_ref().unwrap().progress,
        Some("Checking the move…")
    );
    assert!(!a.edit(crate::docs::EditOp::Paste("a late clipboard result")));
    assert!(!a.docs.active_doc().unwrap().modified());
    a.move_close();
    assert!(a.mover.is_some());
    a.timed_exit();
    assert!(!a.exit, "the run still needs a results checkpoint");
    release.send(()).unwrap();
    let until = Instant::now() + std::time::Duration::from_secs(5);
    while a.move_busy {
        assert!(Instant::now() < until);
        a.move_take();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(a.exit);
    assert!(!l.plan.exists());
    assert!(a.move_revision.is_none());
}

#[cfg(unix)]
#[test]
fn changing_an_external_image_alias_after_the_scan_invalidates_apply() {
    let (mut a, l) = lib("move-retargeted-image");
    let picture = l.plan.with_file_name("only.png");
    let remote = l.dir.join("somewhere");
    std::fs::create_dir_all(&remote).unwrap();
    let unrelated = remote.join("other.png");
    let alias = remote.join("alias.png");
    let reader = remote.join("reader.md");
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&unrelated, b"other picture").unwrap();
    std::os::unix::fs::symlink(&unrelated, &alias).unwrap();
    std::fs::write(&reader, "![picture](alias.png)\n").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    std::fs::write(
        l.library.join("other.md"),
        format!("# Other\n- [Reader](<{}>)\n", slash(&reader)),
    )
    .unwrap();
    open_card(&mut a);
    let req = a.mover.as_ref().unwrap().plan.request();
    assert_eq!(req.rows[0].carry.as_ref().unwrap().files.len(), 1);
    let mut budget = 100_000;
    let proof = super::moving::revalidate_move(
        &req,
        &std::sync::atomic::AtomicBool::new(false),
        &mut budget,
    )
    .unwrap();
    std::fs::remove_file(&alias).unwrap();
    std::os::unix::fs::symlink(&picture, &alias).unwrap();
    a.move_write_checked(Ok(proof));
    assert!(a.mover.is_some() && l.plan.exists() && picture.exists());
}

#[test]
fn a_stale_move_refresh_is_discarded_without_losing_the_report() {
    let (mut a, l) = lib("move-stale-refresh");
    open_card(&mut a);
    let group = l.file.clone();
    a.move_commit(move |request, stop, budget| {
        let result = super::moving::revalidate_move(request, stop, budget);
        crate::library_pane::AFTER_COMMIT_READ.set(Some(Box::new(move || {
            let mut text = std::fs::read_to_string(&group).unwrap();
            text.push_str("\n- [Another note](late.md)\n");
            std::fs::write(&group, text).unwrap();
        })));
        result
    });
    assert!(a.mover.is_none(), "the move succeeded");
    assert!(a.ui.results.open, "the report was kept");
    assert!(
        a.library_job.is_some(),
        "the stale result was replaced with a deferred refresh"
    );
}

#[test]
fn an_open_tab_uses_the_worker_destination_without_resolving_it_again() {
    let (mut a, l) = lib("move-resolved-on-worker");
    let tab = open_now(&mut a, &l.plan);
    open_card(&mut a);
    let parent = l.dir.join("Work/Projects");
    let moved = l.dir.join("Moved-projects");
    let destination = parent.join("plan.md");
    a.move_commit(move |request, stop, budget| {
        let result = super::moving::revalidate_move(request, stop, budget);
        crate::library_pane::AFTER_COMMIT_READ.set(Some(Box::new(move || {
            crate::docs::move_no_replace(&parent, &moved).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&moved, &parent).unwrap();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let result = std::process::Command::new("cmd.exe")
                    .current_dir(moved.parent().unwrap())
                    .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                    .args([
                        "/D",
                        "/C",
                        "mklink",
                        "/J",
                        r"Work\Projects",
                        "Moved-projects",
                    ])
                    .output()
                    .unwrap();
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
            }
        })));
        result
    });
    assert!(a.mover.is_none(), "{}", toast(&a));
    assert_ne!(
        mdshared_app::paths::canonical_or_absolute(&destination),
        destination
    );
    assert_eq!(a.docs.tabs[tab].path.as_ref(), Some(&destination));
}

#[test]
fn picture_ownership_detects_a_same_size_edit_with_restored_mtime() {
    let (mut a, l) = lib("move-ownership-digest");
    let picture = l.plan.with_file_name("only.png");
    let reader = l.plan.with_file_name("reader.md");
    std::fs::write(&picture, b"picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    std::fs::write(&reader, "# Reader\n![picture](none.png)\n").unwrap();
    open_card(&mut a);
    let req = a.mover.as_ref().unwrap().plan.request();
    assert_eq!(req.rows[0].carry.as_ref().unwrap().files.len(), 1);
    let mut budget = 100_000;
    let result = super::moving::revalidate_move(
        &req,
        &std::sync::atomic::AtomicBool::new(false),
        &mut budget,
    )
    .unwrap();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open(&reader)
        .unwrap();
    let stamp = file.metadata().unwrap().modified().unwrap();
    use std::io::Write;
    file.write_all(b"# Reader\n![picture](only.png)\n").unwrap();
    file.set_modified(stamp).unwrap();
    drop(file);
    a.move_write_checked(Ok(result));
    assert!(a.mover.is_some());
    assert!(l.plan.is_file() && picture.is_file());
}

#[test]
fn a_snapshot_checked_before_a_newer_library_read_cannot_replace_its_rows() {
    let (mut a, l) = lib("move-superseded-refresh");
    let stale = crate::library_pane::read_library_for_commit(&l.library).unwrap();
    let revision = a.library_read_revision;
    std::fs::write(&l.file, "# Updated\n").unwrap();
    a.library_rows();
    assert_eq!(a.docs.library.groups[0].name, "Updated");
    a.library_after_disk_change(Some(stale), revision);
    assert_eq!(a.docs.library.groups[0].name, "Updated");
    assert!(a.library_job.is_some());
}

/// Exercise the real Apply worker and its 100,000-entry allowance. Repeated
/// links use the same target so later snapshot checks cannot stand in for
/// charging every lookup during the ownership scan.
fn assert_move_budget_refusal(tag: &str, group_entries: usize, links: usize) {
    let (mut a, l) = lib(tag);
    let picture = l.plan.with_file_name("only.png");
    std::fs::write(&picture, "picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    let other = l.dir.join("reference.md");
    std::fs::write(&other, "[Reference](missing.png)\n".repeat(links)).unwrap();
    std::fs::write(
        l.library.join("ZZ Sources.md"),
        format!("# ZZ Sources\n- [Reference](<{}>)\n", slash(&other)),
    )
    .unwrap();
    for i in 0..group_entries {
        std::fs::write(l.library.join(format!("unlisted-{i}.txt")), b"").unwrap();
    }
    a.library_rows();
    open_card(&mut a);
    assert_eq!(
        a.mover.as_ref().unwrap().plan.rows[0]
            .carry
            .as_ref()
            .unwrap()
            .files
            .len(),
        1
    );
    a.move_write();
    let why = a.mover.as_ref().and_then(|card| card.refusal.as_deref());
    assert!(why.is_some_and(|why| why.contains("work limit")), "{why:?}");
    assert!(l.plan.is_file() && picture.is_file());
    let _ = std::fs::remove_dir_all(l.dir);
}

#[test]
fn move_apply_charges_the_per_link_lookups_in_the_ownership_scan() {
    assert_move_budget_refusal("move-live-link-limit", 0, 100_000);
}

#[test]
fn move_apply_charges_the_initial_library_enumeration() {
    assert_move_budget_refusal("move-live-enumeration-limit", 1_000, 97_500);
}

#[test]
fn move_apply_keeps_the_remaining_allowance_at_its_first_disk_mutation() {
    let (mut a, l) = lib("move-live-mutation-limit");
    let picture = l.plan.with_file_name("only.png");
    std::fs::write(&picture, "picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![Picture](only.png)\n").unwrap();
    let extra = l.dir.join("reference.md");
    let link = "[Reference](missing.png)\n";
    std::fs::write(&extra, link).unwrap();
    std::fs::write(
        l.library.join("ZZ Sources.md"),
        format!("# ZZ Sources\n- [Reference](<{}>)\n", slash(&extra)),
    )
    .unwrap();
    a.library_rows();
    open_card(&mut a);
    let req = a.mover.as_ref().unwrap().plan.request();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut budget = moving::MOVE_CHECK_BUDGET;
    let revisions = moving::revalidate_move(&req, &stop, &mut budget).unwrap();
    moving::check_move_snapshots(&revisions, a.move_revision.as_deref(), true, &mut budget)
        .unwrap();
    let after_snapshots = budget;
    assert!(revisions.bindings_with_budget(&mut budget));
    let mutation_cost = after_snapshots - budget;
    assert!(mutation_cost > 1);
    // Each repeated link adds one lookup to validation and leaves the later
    // set of watched bindings identical. Leave the first guarded operation one short.
    std::fs::write(&extra, link.repeat(budget + 2)).unwrap();
    a.move_close();
    open_card(&mut a);
    a.move_write();

    assert!(
        a.mover.is_none(),
        "Apply must make it past snapshot validation"
    );
    let outcome =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .expect("a Move report");
    assert!(
        outcome.rows.iter().any(|row| matches!(
            row, crate::replace_ui::OutRow::Failed { why, .. } if why.contains("work limit")
        )),
        "{:?}",
        outcome.rows
    );
    assert!(l.plan.is_file() && picture.is_file());
    assert!(!req.rows[0].to.exists());
    let _ = std::fs::remove_dir_all(l.dir);
}

#[test]
fn r11_move_worker_refreshes_the_expanded_files_pane() {
    let (mut a, l) = lib("move-refresh-files");
    a.ui.tree.set_root(Some(l.dir.clone()));
    let work =
        a.ui.tree
            .rows()
            .iter()
            .position(|row| row.name == "Work")
            .unwrap();
    a.ui.tree.toggle(work);
    let inbox =
        a.ui.tree
            .rows()
            .iter()
            .position(|row| row.name == "Inbox")
            .unwrap();
    a.ui.tree.toggle(inbox);
    let projects =
        a.ui.tree
            .rows()
            .iter()
            .position(|row| row.name == "Projects")
            .unwrap();
    a.ui.tree.toggle(projects);
    assert!(a.ui.tree.rows().iter().any(|r| r.path == l.plan));
    a.split_background_in_test = true;
    open_card(&mut a);
    a.move_write();
    let wait = Instant::now() + Duration::from_secs(5);
    while a.workflow_files.active.is_some() && Instant::now() < wait {
        a.woken(Wake::WorkflowFiles);
        std::thread::yield_now();
    }
    assert!(a.workflow_files.active.is_none());
    assert!(!a.ui.tree.rows().iter().any(|r| r.path == l.plan));
    assert!(
        a.ui.tree
            .rows()
            .iter()
            .any(|r| r.path.ends_with("Projects/plan.md"))
    );
}

#[test]
fn r11_move_preview_refuses_an_ownership_scan_over_its_allowance() {
    let (mut a, l) = lib("move-preview-limit");
    std::fs::write(l.plan.with_file_name("only.png"), "picture").unwrap();
    std::fs::write(&l.plan, "# Plan\n![picture](only.png)\n").unwrap();
    let mut group = String::from("# ZZ Sources\n");
    for i in 0..4 {
        let path = l.dir.join(format!("reference-{i}.md"));
        std::fs::write(&path, "[Reference](missing.png)\n".repeat(65_000)).unwrap();
        group.push_str(&format!("- [Reference](<{}>)\n", slash(&path)));
    }
    std::fs::write(l.library.join("ZZ Sources.md"), group).unwrap();
    a.library_rows();
    open_card(&mut a);
    assert!(toast(&a).contains("work limit"), "{}", toast(&a));
    assert!(a.mover.is_none());
}

#[test]
fn r13_move_follows_open_paths_after_newer_navigation() {
    let (mut a, l) = lib("move-newer-navigation");
    let note = open_now(&mut a, &l.plan);
    open_card(&mut a);
    a.move_wait_in_test = false;
    a.move_write();
    assert!(a.move_busy);
    let newer = l.dir.join("newer.md");
    std::fs::write(&newer, "Another tab").unwrap();
    let current = open_now(&mut a, &newer);
    let until = Instant::now() + Duration::from_secs(6);
    while a.move_busy {
        assert!(Instant::now() < until);
        a.move_take();
        std::thread::yield_now();
    }
    assert_eq!(a.docs.active(), Some(current));
    assert!(
        a.docs.tabs[note]
            .path
            .as_ref()
            .unwrap()
            .ends_with("Projects/plan.md")
    );
    assert!(a.ui.results.replace.outcome.is_none());
}

#[test]
fn r13_move_reports_a_stale_failure_as_a_failure() {
    let (mut a, l) = lib("move-stale-failure");
    open_card(&mut a);
    a.move_wait_in_test = false;
    std::fs::write(&l.file, "# External change\n").unwrap();
    a.move_write();
    open_now(&mut a, &l.plan);
    let until = Instant::now() + Duration::from_secs(6);
    while a.move_busy {
        assert!(Instant::now() < until);
        a.move_take();
        std::thread::yield_now();
    }
    assert!(l.plan.exists());
    assert!(toast(&a).contains("could not start"), "{}", toast(&a));
}
