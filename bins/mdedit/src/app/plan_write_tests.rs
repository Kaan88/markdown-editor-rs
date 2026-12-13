//! "Write the notes": the order of 4.3 through the window, the gate every library write goes
//! through, the report's "Undo this run", and the Notes pane's "Plan ready" row.

use super::files_tests::{app, open_now, scratch, type_text};
use super::*;
use crate::commands::CommandId as C;
use crate::keys::{Key, KeyName};
use crate::ui::Hit;

fn press(a: &mut App, key: KeyName) {
    a.key_pressed(Key::Name(key), None);
}

fn app_in(dir: &Path) -> App {
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn toast(a: &App) -> String {
    a.docs
        .toast(Instant::now())
        .map(str::to_string)
        .unwrap_or_default()
}

/// A document with two notes under `# Tokyo`, a library folder, and the plan open on it.
fn planned(tag: &str) -> (App, PathBuf, PathBuf, PathBuf) {
    let dir = scratch(tag);
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active(), "the plan opens");
    a.compose();
    (a, dir.join("library"), source, dir)
}

#[test]
fn release_gate_the_group_file_is_kept_when_its_split_record_cannot_start() {
    let (mut a, library, _, _) = planned("split-no-record");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join(mdedit_core::runs::RUNS_DIR), "occupied").unwrap();
    press(&mut a, KeyName::Enter);
    assert!(library.join("Trip.md").is_file());
    assert!(toast(&a).contains("group file was kept at") && toast(&a).contains("Trip.md"));
    assert!(a.plan.is_some());
}

#[test]
fn release_known_splitting_after_group_deletion_relists_the_original_notes() {
    let (mut a, library, source, _) = planned("split-after-group-deletion");
    press(&mut a, KeyName::Enter);
    let group = library.join("Trip.md");
    let note = library.join("Trip/Tokyo/asakusa.md");
    let original = std::fs::read(&note).unwrap();
    assert!(a.library_delete_file(&group), "{}", toast(&a));
    assert!(note.is_file());
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let screen = a.plan.as_ref().unwrap();
    assert!(screen.targets.iter().all(|target| target.already));
    assert!(
        screen.ticked(0) && screen.ticked(1),
        "unlisted notes are selected for relinking"
    );
    press(&mut a, KeyName::Enter);
    assert!(a.plan.is_none());
    let parsed = mdshared_app::library::parse(&read(&group), &library);
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(std::fs::read(&note).unwrap(), original);
    assert!(mdedit_core::runs::list(&library).iter().any(
        |run| run.record.notes.len() == 2 && run.record.notes.iter().all(|note| !note.created)
    ));
}

#[test]
fn relink_refuses_a_large_replacement_between_preview_and_write() {
    let (mut a, library, source, _) = planned("split-relink-large");
    press(&mut a, KeyName::Enter);
    let group = library.join("Trip.md");
    let note = library.join("Trip/Tokyo/asakusa.md");
    assert!(a.library_delete_file(&group), "{}", toast(&a));
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    assert!(a.plan.as_ref().unwrap().targets[0].already);
    let replacement = std::fs::File::create(&note).unwrap();
    replacement.set_len(32 * 1024 * 1024).unwrap();
    drop(replacement);
    a.plan_write();
    assert!(a.plan.is_some(), "refused before creating the group");
    assert!(!group.exists());
    assert_eq!(note.metadata().unwrap().len(), 32 * 1024 * 1024);
}

#[test]
fn relink_final_verification_rejects_a_replacement_after_matching_bytes() {
    let (mut a, library, source, _) = planned("split-relink-final");
    press(&mut a, KeyName::Enter);
    let group = library.join("Trip.md");
    let note = library.join("Trip/Tokyo/asakusa.md");
    assert!(a.library_delete_file(&group), "{}", toast(&a));
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let replace = note.clone();
    super::split_write::BEFORE_VERIFY.set(Some(Box::new(move || {
        #[cfg(windows)]
        crate::library_pane::test_read::refuse_next(replace);
        #[cfg(unix)]
        {
            std::fs::remove_file(&replace).unwrap();
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(replace)
                    .status()
                    .unwrap()
                    .success()
            );
        }
    })));
    #[cfg(windows)]
    a.plan_write();
    #[cfg(unix)]
    crate::library_pane::test_read::while_fifo(&note, || a.plan_write());
    let listing = read(&group);
    assert!(!listing.contains("asakusa.md"));
    assert!(listing.contains("nara.md"));
}

#[test]
fn release_known_split_rechecks_the_group_limit_for_an_existing_destination() {
    let (mut a, library, source, _) = planned("split-over-limit");
    press(&mut a, KeyName::Enter);
    let group = library.join("Trip.md");
    let before = read(&group);
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let screen = a.plan.as_mut().unwrap();
    assert!(!screen.dest.is_new);
    screen.tick_all();
    for i in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(library.join(format!("extra-{i:04}.md")), "# Extra\n").unwrap();
    }
    a.plan_write();
    assert!(a.plan.is_some(), "the write was refused");
    assert!(toast(&a).contains("512-group limit by 1"), "{}", toast(&a));
    assert_eq!(read(&group), before);
}

#[test]
fn write_the_notes_writes_the_notes_their_links_and_a_record_and_not_the_source() {
    let (mut a, library, source, dir) = planned("plan-write");
    press(&mut a, KeyName::Enter);
    assert!(a.plan.is_none(), "the card closes when it writes");
    assert!(a.plan_parked.is_none());
    // The notes, with their headings promoted, in the group's folder and its section's.
    assert_eq!(
        read(&library.join("Trip").join("Tokyo").join("asakusa.md")),
        "# Asakusa\n\nthe river\n"
    );
    assert_eq!(
        read(&library.join("Trip").join("Tokyo").join("nara.md")),
        "# Nara\n\nthe deer\n"
    );
    // The group's library file and its links.
    let group = read(&library.join("Trip.md"));
    assert!(group.starts_with("# Trip\n"), "{group}");
    assert!(group.contains("home:"), "{group}");
    assert!(
        group.contains("- [Asakusa](<Trip/Tokyo/asakusa.md>)")
            || group.contains("- [Asakusa](Trip/Tokyo/asakusa.md)"),
        "{group}"
    );
    // The record: state done, the source's digest, every note's digest.
    let runs = mdedit_core::runs::list(&library);
    assert_eq!(runs.len(), 1, "one record");
    let record = &runs[0].record;
    assert_eq!(record.state, mdedit_core::runs::State::Done);
    assert_eq!(record.notes.len(), 2);
    assert_eq!(record.notes[0].line, "- [Asakusa](Trip/Tokyo/asakusa.md)");
    assert_eq!(
        record.notes[0].sha256,
        mdshared_app::update::sha256_hex(b"# Asakusa\n\nthe river\n")
    );
    assert_eq!(
        record.source.sha256,
        mdshared_app::update::sha256_hex(&std::fs::read(&source).expect("the source"))
    );
    // The report takes the panel, with the way to undo it.
    let outcome =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .expect("the report is there");
    assert!(outcome.run.is_some(), "Undo this run is offered");
    assert!(a.ui.results.open, "the panel is open");
    // The source is exactly what it was.
    assert_eq!(
        read(&source),
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_from_the_report_takes_the_run_back_and_marks_the_record() {
    let (mut a, library, source, dir) = planned("plan-undo");
    press(&mut a, KeyName::Enter);
    let record_path =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .and_then(|o| o.run.clone())
            .expect("the record");
    // The question says what goes, and nothing has gone yet.
    a.run_undo_ask(record_path.clone());
    assert_eq!(
        a.ui.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::RunUndo)
    );
    let question = a.ui.runs.undo.clone().expect("the question").1;
    assert!(question.contains("2 notes"), "{question}");
    assert!(question.contains("Trip"), "{question}");
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    // The answer.
    a.run_undo_for_test(record_path.clone());
    assert!(
        !library.join("Trip/Tokyo/asakusa.md").exists(),
        "{} {:?}",
        toast(&a),
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .map(|o| (&o.title, &o.rows))
    );
    assert!(!library.join("Trip/Tokyo/nara.md").exists());
    assert!(!library.join("Trip.md").exists());
    let record = mdedit_core::runs::load(&record_path, &library).expect("the record stays");
    assert_eq!(record.state, mdedit_core::runs::State::Undone);
    assert_eq!(
        read(&source),
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, RB3: step 6 writes the group's file through `files::replace`, which refuses a
/// read-only file on every system. A read-only group is refused before anything is written, as
/// D2 refuses everything it can know beforehand, rather than leaving the notes unlinked.
#[test]
fn a_read_only_group_file_is_refused_before_the_notes_are_written() {
    let dir = scratch("plan-read-only");
    let library = dir.join("library");
    let group = library.join("Trip.md");
    std::fs::create_dir_all(&library).expect("the library");
    std::fs::write(&group, "# Trip\nhome: Trip\n").expect("the group");
    let set_read_only = |on: bool| {
        let mut perms = std::fs::metadata(&group).expect("the group").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(on);
        std::fs::set_permissions(&group, perms).expect("its permissions");
    };
    set_read_only(true);
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    a.compose();
    // The card says so, and "Write the notes" cannot be pressed.
    let said = blocked(&a);
    assert!(said.contains("Trip.md is read-only"), "{said}");
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    // The write itself refuses it too, should it be reached.
    a.plan_write();
    let said = toast(&a);
    assert!(
        said.starts_with("The run could not start") && said.contains("is read-only"),
        "{said}"
    );
    assert!(a.plan.is_some(), "the plan stays on screen");
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    assert_eq!(read(&group), "# Trip\nhome: Trip\n");
    set_read_only(false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_group_file_that_cannot_be_written_leaves_the_notes_unlinked_and_the_record_says_so() {
    let dir = scratch("plan-links");
    // The group is there already, and folders stand where step 6's write would put its
    // temporary file (`files::replace`: `Trip.md.part`, then names with the process id): every
    // thing D2 checks passes, and that write is the one thing that fails -- a race, in the field.
    // Were the names to change, the write would go through and the state below would say so.
    // (Audit 4, RB3: before, one `Trip.md.tmp` folder did it, and the group was a new one; a new
    // group's file is made through the same temporary names, so it could not be made here, and
    // the group made before its notes is the test `the_groups_file_is_made_before_its_notes...`.)
    let group = dir.join("library").join("Trip.md");
    std::fs::create_dir_all(dir.join("library")).expect("the library");
    std::fs::write(&group, "# Trip\nhome: Trip\n").expect("the group");
    std::fs::create_dir_all(dir.join("library").join("Trip.md.part")).expect("the folder");
    for attempt in 1..16 {
        let name = format!("Trip.md.{}.{attempt}.part", std::process::id());
        std::fs::create_dir_all(dir.join("library").join(name)).expect("the folder");
    }
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    assert_eq!(
        a.plan.as_ref().expect("open").problem(),
        None,
        "nothing is known against it before the write"
    );
    press(&mut a, KeyName::Enter);
    // The note is there, with nothing listing it.
    assert_eq!(
        read(&dir.join("library/Trip/Tokyo/asakusa.md")),
        "# Asakusa\n\nthe river\n"
    );
    let runs = mdedit_core::runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].record.state, mdedit_core::runs::State::LinksPending);
    assert!(runs[0].record.notes[0].path.is_file());
    assert_eq!(runs[0].record.notes.len(), 2);
    // The group's file is as it was, with no link written into it, and the record does not say
    // this run made it.
    assert_eq!(read(&group), "# Trip\nhome: Trip\n");
    assert!(!runs[0].record.group.created);
    // The toast says so, in the words of 4.3 as audit 4 reworded them.
    let said = toast(&a);
    assert!(
        said.starts_with("The notes are written, but Trip.md could not be updated"),
        "{said}"
    );
    // Its way on is named: AI runs, where Finish and Undo are (audit 4, F3).
    assert!(
        said.ends_with(crate::commands::strings::LINKS_PENDING_NEXT),
        "{said}"
    );
    // AI runs offers Finish for it, and Finish, once the write can be made, links both notes
    // (audit 3 C4, audit 4 F3).
    assert!(crate::overlays::offers_finish(&runs[0].record));
    for entry in std::fs::read_dir(dir.join("library")).expect("the library") {
        let path = entry.expect("an entry").path();
        if path.is_dir() && path.to_string_lossy().ends_with(".part") {
            std::fs::remove_dir(&path).expect("the folder goes");
        }
    }
    a.run_finish(runs[0].path.clone());
    let linked = read(&group);
    assert!(
        linked.contains("[Asakusa](Trip/Tokyo/asakusa.md)")
            && linked.contains("[Nara](Trip/Tokyo/nara.md)"),
        "{linked}"
    );
    let record = mdedit_core::runs::load(&runs[0].path, &dir.join("library")).expect("the record");
    assert_eq!(record.state, mdedit_core::runs::State::Done);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, T4: links pending, with a group file this run made. The window
/// makes the group's file before the notes; step 6's write is then refused (`REFUSE_LINKS`, as a
/// race would); and the record says the run made the file, so AI runs offers Finish for it, and
/// Undo takes the notes away and the group's file with them.
#[test]
fn links_pending_with_a_group_file_this_run_made_is_the_runs_to_take_away() {
    let (mut a, library, _source, dir) = planned("plan-links-made");
    let group = library.join("Trip.md");
    assert!(!group.exists(), "the group is a new one");
    super::plan_write::REFUSE_LINKS.with(|r| r.set(true));
    press(&mut a, KeyName::Enter);
    super::plan_write::REFUSE_LINKS.with(|r| r.set(false));
    let made = read(&group);
    assert!(
        made.contains("home: Trip"),
        "the group's file is made: {made}"
    );
    assert!(!made.contains("]("), "no link is in it: {made}");
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    let runs = mdedit_core::runs::list(&library);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].record.state, mdedit_core::runs::State::LinksPending);
    assert!(
        runs[0].record.group.created,
        "the record says this run made it"
    );
    let said = toast(&a);
    assert!(
        said.starts_with("The notes are written, but Trip.md could not be updated"),
        "{said}"
    );
    assert!(crate::overlays::offers_finish(&runs[0].record));
    a.run_undo_for_test(runs[0].path.clone());
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    assert!(!library.join("Trip/Tokyo/nara.md").exists());
    assert!(
        !group.exists(),
        "the group's file this run made goes with it"
    );
    let record = mdedit_core::runs::load(&runs[0].path, &library).expect("the record stays");
    assert_eq!(record.state, mdedit_core::runs::State::Undone);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, S3, through the window: undo gives the owner's group file back
/// byte for byte, its byte order mark, CRLF line ends and the blank line at its end, because the
/// window's gate opts in (`remove_links_added`).
#[test]
fn undo_gives_the_owners_group_file_back_byte_for_byte() {
    let dir = scratch("plan-undo-bytes");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let group = library.join("Trip.md");
    let before = "\u{FEFF}# Trip\r\nhome: Trip\r\n\r\nThe owner's line.\r\n\r\n";
    std::fs::write(&group, before).expect("the group");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    press(&mut a, KeyName::Enter);
    let linked = read(&group);
    assert!(
        linked.contains("[Asakusa](Trip/Tokyo/asakusa.md)"),
        "{linked}"
    );
    let runs = mdedit_core::runs::list(&library);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].record.state, mdedit_core::runs::State::Done);
    a.run_undo_for_test(runs[0].path.clone());
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    assert_eq!(
        String::from_utf8_lossy(&std::fs::read(&group).expect("the group")),
        before
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plan_that_is_a_demonstration_says_it_writes_nothing_and_a_parked_plan_is_offered_in_the_pane()
{
    let mut a = app();
    a.command(C::ToggleLibraryPane);
    assert!(a.ui.panes.files && a.ui.library.on, "the Notes pane is up");
    assert!(a.plan_demo("split-gaps"));
    {
        let p = a.plan.as_ref().expect("open");
        assert_eq!(
            p.problem().as_deref(),
            Some("A demonstration of the plan screen: it writes nothing.")
        );
    }
    a.compose();
    // Enter on a disabled button writes nothing.
    press(&mut a, KeyName::Enter);
    assert!(a.plan.is_some(), "the card stays");
    {
        let p = a.plan.as_ref().expect("open");
        assert_eq!(p.write_pressed, 0, "nothing was pressed");
    }
    // A change, then Escape: the pane offers the plan back at its foot.
    press(&mut a, KeyName::Space);
    press(&mut a, KeyName::Escape);
    assert!(a.plan.is_none() && a.plan_parked.is_some());
    let notes = a
        .plan_parked
        .as_ref()
        .map(|p| p.plan.notes().len())
        .expect("a parked plan");
    let before = a.screen.pixels.clone();
    a.compose();
    assert!(
        before != a.screen.pixels,
        "the pane is painted with the row at its foot"
    );
    let files = Region::Files.index();
    let hit = |a: &App, hit: Hit| {
        a.hits[files]
            .iter()
            .find(|(h, _)| *h == hit)
            .map(|(_, r)| *r)
    };
    let show = hit(&a, Hit::LibraryPlanShow).expect("Show is drawn");
    let drop = hit(&a, Hit::LibraryPlanDrop).expect("Drop is drawn");
    assert!(show.x < drop.x, "Show comes before Drop");
    // Show brings the same plan back.
    a.pointer_moved(show.cx(), show.cy());
    a.left_press();
    a.left_release();
    assert!(a.plan.is_some(), "Show opens the plan again");
    assert!(a.plan.as_ref().expect("open").plan.notes().len() == notes);
    press(&mut a, KeyName::Escape);
    assert!(a.plan_parked.is_some(), "and it is kept again");
    // Drop forgets it, and the row goes.
    a.compose();
    let drop = hit(&a, Hit::LibraryPlanDrop).expect("Drop is drawn");
    a.pointer_moved(drop.cx(), drop.cy());
    a.left_press();
    a.left_release();
    assert!(a.plan_parked.is_none());
    a.compose();
    assert!(hit(&a, Hit::LibraryPlanShow).is_none(), "the row is gone");
}

#[test]
fn the_plan_ready_row_is_in_the_notes_panes_repaint_signature() {
    let mut a = app();
    a.command(C::ToggleLibraryPane);
    assert!(a.plan_demo("split-gaps"));
    press(&mut a, KeyName::Space);
    press(&mut a, KeyName::Escape);
    assert!(a.plan_parked.is_some());
    a.compose();
    let with = a.screen.pixels.clone();
    // Only the parked plan goes: nothing else changes, so a region not repainted keeps its
    // pixels, and the row must be gone from the frame.
    a.plan_parked = None;
    a.compose();
    assert!(
        with != a.screen.pixels,
        "the pane is painted again when the row goes"
    );
}

#[test]
fn split_into_notes_is_disabled_with_its_reason_until_the_file_on_disk_is_what_the_tab_holds() {
    let dir = scratch("split-reason");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, "# One\n\ntext\n\n## Two\n\nmore\n").expect("the file");
    open_now(&mut a, &source);
    assert!(crate::palette::enabled(
        C::SplitIntoNotes,
        &a.docs,
        &a.ui,
        true
    ));
    type_text(&mut a, "x");
    assert!(a.docs.active_doc().is_some_and(|d| d.modified()));
    assert!(!crate::palette::enabled(
        C::SplitIntoNotes,
        &a.docs,
        &a.ui,
        true
    ));
    let reason = crate::palette::split_reason(&a.docs).expect("the reason");
    assert_eq!(
        reason,
        "Save Trip.md first: the notes are made from the file on disk."
    );
    // The command says the same thing and opens nothing.
    a.command(C::SplitIntoNotes);
    assert!(a.plan.is_none());
    assert_eq!(
        toast(&a),
        "Save Trip.md first: the notes are made from the file on disk."
    );
    // Saved, it works.
    a.command(C::Save);
    a.plan_open_active();
    assert!(a.plan.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_undo_whose_library_file_has_unsaved_changes_keeps_the_notes_and_can_be_pressed_again() {
    let (mut a, library, _source, dir) = planned("plan-undo-again");
    press(&mut a, KeyName::Enter);
    let record_path =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .and_then(|o| o.run.clone())
            .expect("the record");
    // The owner opens the group's library file and types in it: unsaved changes, which is the
    // ordinary reason the gate refuses to write that file.
    let file = library.join("Trip.md");
    open_now(&mut a, &file);
    a.mods = crate::keys::Mods {
        ctrl: true,
        ..Default::default()
    };
    press(&mut a, KeyName::End);
    a.mods = crate::keys::Mods::default();
    type_text(&mut a, "mine\n");
    let on_disk = read(&file);
    a.run_undo_for_test(record_path.clone());
    // Nothing went: the lines are still there, so the notes stay with them.
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    assert!(library.join("Trip/Tokyo/nara.md").is_file());
    assert_eq!(read(&file), on_disk, "the library file was not written");
    assert!(read(&file).contains("[Asakusa]"));
    // A group named for permanent removal is refused before the pinned writer runs.
    let record = mdedit_core::runs::load(&record_path, &library).expect("the record");
    assert_eq!(record.state, mdedit_core::runs::State::Done);
    assert!(!record.state.finishable() && record.state.live());
    // The report says what happened, and why, and that it can be tried again.
    let outcome = a.ui.results.replace.outcome.as_ref().expect("the report");
    assert!(
        outcome.title.contains("Save or close Trip.md first"),
        "{}",
        outcome.title
    );
    // Saving the owner's additions changes the group's receipt. Even a fresh approval
    // keeps both lines and their notes until the owner takes out those lines by hand.
    a.command(C::Save);
    assert!(!a.docs.active_doc().is_some_and(|d| d.modified()));
    let edited = read(&file);
    assert!(edited.contains("mine"));
    a.run_undo_for_test(record_path.clone());
    assert_eq!(read(&file), edited);
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    assert!(library.join("Trip/Tokyo/nara.md").is_file());
    let outcome = a.ui.results.replace.outcome.as_ref().expect("the report");
    assert!(
        outcome.title.starts_with("Undo incomplete"),
        "{}",
        outcome.title
    );

    let without_run_links: String = edited
        .split_inclusive('\n')
        .filter(|line| !line.contains("[Asakusa]") && !line.contains("[Nara]"))
        .collect();
    std::fs::write(&file, &without_run_links).unwrap();
    a.run_undo_for_test(record_path.clone());
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    assert!(!library.join("Trip/Tokyo/nara.md").exists());
    assert_eq!(read(&file), without_run_links);
    let record = mdedit_core::runs::load(&record_path, &library).expect("the record");
    assert_eq!(record.state, mdedit_core::runs::State::Undone);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_that_cannot_start_keeps_the_plan_and_its_edits_on_screen() {
    let (mut a, library, source, dir) = planned("plan-start");
    std::fs::create_dir_all(&library).expect("the library");
    // A file where the records' folder would go: step 1 cannot make the record, so the run
    // cannot start and nothing is written.
    std::fs::write(library.join(".runs"), "not a folder").expect("in the way");
    {
        let s = a.plan.as_mut().expect("the plan is open");
        s.rename(0, "Mine");
        assert!(
            s.target_text(0).ends_with("mine.md"),
            "{}",
            s.target_text(0)
        );
    }
    let notes = a.plan.as_ref().expect("open").plan.notes().len();
    press(&mut a, KeyName::Enter);
    // The card stays, with the plan and the rename still in it, and says why.
    let s = a.plan.as_ref().expect("the card stays");
    assert_eq!(s.plan.notes().len(), notes);
    assert!(
        s.target_text(0).ends_with("mine.md"),
        "the rename is still there: {}",
        s.target_text(0)
    );
    let said = toast(&a);
    assert!(
        said.starts_with("The run could not start: "),
        "the reason is on the bar: {said}"
    );
    assert!(!library.join("Trip").exists(), "no note was written");
    assert_eq!(
        read(&source),
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- D2: everything that can be refused is refused before the first file ------------------------

/// A heading above the notes: the run writes a section heading into the library file.
const SECTIONED: &str = "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n";
/// No heading above the notes: the notes have no section.
const FLAT: &str = "## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n";

/// `Trip.md` holding `text`, split and written through the plan screen: the window, the library
/// folder, the record and the scratch folder.
fn written(tag: &str, text: &str) -> (App, PathBuf, PathBuf, PathBuf) {
    let dir = scratch(tag);
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, text).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active(), "the plan opens");
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(a.plan.is_none(), "the card closes when it writes");
    let record =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .and_then(|o| o.run.clone())
            .expect("the record");
    (a, dir.join("library"), record, dir)
}

/// The blocked reason the open plan gives, or a panic naming what was written instead.
fn blocked(a: &App) -> String {
    a.plan
        .as_ref()
        .expect("the plan is open")
        .problem()
        .expect("the plan says why it cannot be written")
}

/// D2: the group's file is made before the notes, so a note that could not be written still
/// leaves a group one can live with (and undo takes away).
#[test]
fn the_groups_file_is_made_before_its_notes_even_when_every_note_fails() {
    let dir = scratch("plan-group-first");
    let library = dir.join("library");
    // A file where the notes' section folder would go: both notes cannot be written at step 4.
    std::fs::create_dir_all(library.join("Trip")).expect("the group's folder");
    std::fs::write(library.join("Trip").join("Tokyo"), "not a folder\n").expect("a file");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, SECTIONED).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    press(&mut a, KeyName::Enter);
    // The notes could not be written, and the file in their way is untouched.
    assert_eq!(
        read(&library.join("Trip").join("Tokyo")),
        "not a folder\n",
        "the file in the way is not touched"
    );
    // The group's file was made first, and the record says this run made it.
    let group = library.join("Trip.md");
    assert!(group.is_file(), "the group's file is made before the notes");
    assert!(read(&group).starts_with("# Trip\n"), "{}", read(&group));
    let runs = mdedit_core::runs::list(&library);
    assert_eq!(runs.len(), 1);
    assert!(runs[0].record.group.created);
    assert_eq!(runs[0].record.state, mdedit_core::runs::State::Done);
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A7: a group whose folder is the library folder, refused where it is picked.
#[test]
fn a_group_folder_that_is_the_library_folder_is_refused_where_it_is_picked() {
    let dir = scratch("plan-home-pick");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let file = library.join("Work.md");
    std::fs::write(&file, "# Work\n").expect("a library file");
    let mut a = app_in(&dir);
    // "Set the group's folder…" with the library folder itself picked: refused, nothing written.
    a.library_group_home_picked(&file, library.clone());
    assert_eq!(read(&file), "# Work\n", "the group file is untouched");
    assert!(
        toast(&a).contains("cannot be a group's folder"),
        "{}",
        toast(&a)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A7: a `home:` line that names the library folder, refused where it is read.
#[test]
fn a_home_line_that_names_the_library_folder_makes_no_note_there() {
    let dir = scratch("plan-home-read");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let file = library.join("Work.md");
    std::fs::write(&file, "# Work\nhome: .\n").expect("a home line");
    let mut a = app_in(&dir);
    a.library_rows();
    a.library_new_note(&file, &[], "Idea");
    assert!(
        !library.join("idea.md").exists(),
        "no library file was made"
    );
    assert!(
        toast(&a).contains("cannot be a group's folder"),
        "{}",
        toast(&a)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A7: and the plan refuses to send its notes there.
#[test]
fn a_plan_refuses_a_group_whose_folder_is_the_library_folder() {
    let dir = scratch("plan-home-plan");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let file = library.join("Work.md");
    std::fs::write(&file, "# Work\nhome: .\n").expect("a home line");
    let mut a = app_in(&dir);
    let source = dir.join("Work.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    // Enter, the owner's one press that writes: nothing is written, and the card stays.
    press(&mut a, KeyName::Enter);
    assert!(
        !library.join("asakusa.md").exists(),
        "no note was written in the library folder"
    );
    assert!(a.plan.is_some(), "the card stays");
    let said = blocked(&a);
    assert!(said.contains("library folder itself"), "{said}");
    assert_eq!(read(&file), "# Work\nhome: .\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, F14: a `home:` line that reaches the library folder by `..` is the library folder,
/// whether the folder it goes through is there or not: "New note here…" and the plan refuse it.
#[test]
fn a_home_line_that_reaches_the_library_folder_by_dot_dot_is_refused() {
    for (tag, trip) in [("plan-home-up-gone", false), ("plan-home-up", true)] {
        let dir = scratch(tag);
        let library = dir.join("library");
        std::fs::create_dir_all(&library).expect("the library");
        if trip {
            std::fs::create_dir_all(library.join("Trip")).expect("Trip");
        }
        let file = library.join("Work.md");
        let text = "# Work\nhome: Trip/..\n";
        std::fs::write(&file, text).expect("a home line");
        let mut a = app_in(&dir);
        a.library_rows();
        a.library_new_note(&file, &[], "Idea");
        assert!(!library.join("idea.md").exists(), "{tag}: no library file");
        assert!(
            toast(&a).contains("cannot be a group's folder"),
            "{tag}: {}",
            toast(&a)
        );
        let source = dir.join("Work.md");
        std::fs::write(&source, FLAT).expect("the source");
        open_now(&mut a, &source);
        assert!(a.plan_open_active(), "{tag}");
        press(&mut a, KeyName::Enter);
        assert!(!library.join("asakusa.md").exists(), "{tag}: no note there");
        assert!(a.plan.is_some(), "{tag}: the card stays");
        let said = blocked(&a);
        assert!(said.contains("library folder itself"), "{tag}: {said}");
        assert_eq!(read(&file), text, "{tag}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// C2: a new group whose file name is taken, found before the notes are written.
#[test]
fn a_new_group_whose_file_is_taken_is_refused_before_the_notes_are_written() {
    let dir = scratch("plan-taken");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    std::fs::write(library.join("Trip.md"), "# Japan 2025\n").expect("a library file");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    assert!(a.plan.as_ref().expect("open").dest.is_new);
    // The card's button is disabled: Enter does nothing, and nothing is written.
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Trip").exists(), "no folder, no note");
    assert!(a.plan.is_some(), "the card stays");
    assert_eq!(read(&library.join("Trip.md")), "# Japan 2025\n");
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    let said = blocked(&a);
    assert!(
        said.contains("Trip.md") && said.contains("already"),
        "{said}"
    );
    // A press of the button that is disabled anyway (the keyboard path) says the same, and is
    // refused by the write itself as well.
    a.plan_write();
    let said = toast(&a);
    assert!(
        said.starts_with("The run could not start: ") && said.contains("already"),
        "{said}"
    );
    assert!(!library.join("Trip").exists(), "still nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C2: the unsaved-change check is made when the destination changes, not only when the screen
/// opens.
#[test]
fn a_group_file_with_unsaved_changes_is_found_when_the_destination_changes() {
    let dir = scratch("plan-dest");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    std::fs::write(library.join("Trip.md"), "# Trip\n").expect("a library file");
    let mut a = app_in(&dir);
    // The group's library file is open with changes not saved.
    open_now(&mut a, &library.join("Trip.md"));
    type_text(&mut a, "mine\n");
    assert!(a.docs.active_doc().is_some_and(|d| d.modified()));
    // A plan on a new group of its own, then the destination is moved to Trip, as the menu does.
    let source = dir.join("Day.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    assert_eq!(a.plan.as_ref().expect("open").problem(), None);
    let dest = a
        .plan
        .as_ref()
        .expect("open")
        .groups
        .iter()
        .find(|g| g.name == "Trip")
        .cloned()
        .expect("the group");
    a.plan.as_mut().expect("open").set_dest(dest);
    // The next key goes through the screen, as any event does: the reason is worked out again.
    press(&mut a, KeyName::Down);
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Day").exists(), "no note was written");
    assert!(a.plan.is_some(), "the card stays");
    assert_eq!(read(&library.join("Trip.md")), "# Trip\n", "untouched");
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    let said = blocked(&a);
    assert!(said.contains("changes that are not saved"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C1: a note with no section goes into a group that already has sections, in the group's own
/// notes and before its first section, instead of being refused.
#[test]
fn a_note_with_no_section_is_written_into_the_groups_own_notes_before_its_first_section() {
    let (mut a, library, _record, dir) = written("plan-again", SECTIONED);
    let group = library.join("Trip.md");
    let before = read(&group);
    assert!(before.contains("## Tokyo"), "{before}");
    // Another document for the same group, with no heading above its notes: every note of it has
    // no section, and goes in the group's own notes, above its first section.
    let more = dir.join("more");
    std::fs::create_dir_all(&more).expect("a folder");
    let second = more.join("Trip.md");
    std::fs::write(&second, FLAT).expect("a file");
    open_now(&mut a, &second);
    assert!(a.plan_open_active(), "the plan opens");
    assert!(!a.plan.as_ref().expect("open").dest.is_new);
    assert_eq!(
        a.plan.as_ref().expect("open").problem(),
        None,
        "nothing is known against it"
    );
    press(&mut a, KeyName::Enter);
    assert!(a.plan.is_none(), "the card closes when it writes");
    // The notes are written, in the group's own folder.
    assert!(library.join("Trip/asakusa.md").is_file());
    assert!(library.join("Trip/nara.md").is_file());
    // Their links are above the group's first section, not under its last one.
    let after = read(&group);
    let first_link = after
        .find("(Trip/asakusa.md)")
        .unwrap_or_else(|| panic!("no link for the note of the rest: {after}"));
    let first_section = after
        .find("## Tokyo")
        .unwrap_or_else(|| panic!("the group lost its section: {after}"));
    assert!(first_link < first_section, "{after}");
    // They read back with no section, and the notes the file already had did not move.
    let parsed = mdshared_app::library::parse(&after, &library);
    let own: Vec<&str> = parsed
        .entries
        .iter()
        .filter(|e| e.sections.is_empty())
        .map(|e| e.title.as_str())
        .collect();
    assert_eq!(own, vec!["Asakusa", "Nara"], "{after}");
    assert_eq!(
        parsed
            .entries
            .iter()
            .filter(|e| e.sections == ["Tokyo".to_string()])
            .count(),
        2,
        "the first run's notes are still under Tokyo: {after}"
    );
    // The run is done, and its record says so.
    let record_path =
        a.ui.results
            .replace
            .outcome
            .as_ref()
            .and_then(|o| o.run.clone())
            .expect("the second record");
    let record = mdedit_core::runs::load(&record_path, &library).expect("the record reads back");
    assert_eq!(record.state, mdedit_core::runs::State::Done);
    assert_eq!(record.notes.len(), 2);
    assert_eq!(mdedit_core::runs::list(&library).len(), 2, "two records");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C2: the library's two caps, found before the first note instead of after the last.
#[test]
fn the_librarys_two_caps_are_found_before_anything_is_written() {
    // The files the library holds.
    let dir = scratch("plan-cap-files");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    for i in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(library.join(format!("G{i}.md")), format!("# G{i}\n")).expect("a file");
    }
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Trip.md").exists(), "no group file was made");
    assert!(a.plan.is_some(), "the card stays");
    let said = blocked(&a);
    assert!(
        said.contains(&format!("{} files", mdshared_app::library::MAX_FILES)),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // The notes one group holds.
    let dir = scratch("plan-cap-notes");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let mut text = String::from("# Trip\nhome: Trip\n");
    for i in 0..mdshared_app::library::MAX_ENTRIES {
        text.push_str(&format!("- [N{i}](Trip/N{i}.md)\n"));
    }
    std::fs::write(library.join("Trip.md"), &text).expect("a library file");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Trip").exists(), "no note was written");
    assert!(a.plan.is_some(), "the card stays");
    assert_eq!(read(&library.join("Trip.md")), text);
    let said = blocked(&a);
    assert!(
        said.contains(&format!(
            "more than {} notes",
            mdshared_app::library::MAX_ENTRIES
        )),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// C3: a heading that ends in `#` does not read back; the dry run says so before the notes exist.
#[test]
fn a_section_called_c_sharp_is_refused_before_the_notes_are_written() {
    let dir = scratch("plan-csharp");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# C#\n\nthe language\n\n## Generics\n\nthe lists\n\n## Records\n\nthe shapes\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    press(&mut a, KeyName::Enter);
    let library = dir.join("library");
    assert!(!library.join("Trip").exists(), "no note was written");
    assert!(a.plan.is_some(), "the card stays");
    assert!(!library.join("Trip.md").exists(), "no group file was made");
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    let said = blocked(&a);
    assert!(said.contains("ends in '#'"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C5: two titles that differ only in case are one file on the disk, so the second gets another
/// name before anything is written.
#[test]
fn two_titles_that_differ_only_in_case_are_given_two_files() {
    let dir = scratch("plan-case");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, "## Notes\n\nfirst\n\n## notes\n\nsecond\n").expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    {
        let p = a.plan.as_ref().expect("open");
        assert_eq!(p.targets.len(), 2);
        assert!(
            !mdshared_app::paths::same_path(&p.targets[0].path, &p.targets[1].path),
            "the two notes are two files: {:?} {:?}",
            p.targets[0].path,
            p.targets[1].path
        );
        // Both titles are named `notes.md` (D-075), on every disk, so the second is numbered.
        assert_eq!(p.targets[1].renamed.as_deref(), Some("notes 2.md"));
        assert_eq!(
            p.mark(1),
            Some(crate::plan_ui::Mark::Renamed("notes 2.md".to_string()))
        );
    }
    press(&mut a, KeyName::Enter);
    let folder = dir.join("library").join("Trip");
    let files: Vec<String> = std::fs::read_dir(&folder)
        .expect("the folder")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files.iter().any(|f| f == "notes.md"), "{files:?}");
    assert!(files.iter().any(|f| f == "notes 2.md"), "{files:?}");
    assert_eq!(read(&folder.join("notes.md")), "# Notes\n\nfirst\n");
    assert_eq!(read(&folder.join("notes 2.md")), "# notes\n\nsecond\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C7: two groups of one name are two files; the notes and their links go to the one chosen.
#[test]
fn two_groups_of_one_name_send_the_notes_and_the_links_to_the_chosen_file() {
    let dir = scratch("plan-two-groups");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    std::fs::write(library.join("A.md"), "# Trip\nhome: A\n").expect("a library file");
    std::fs::write(library.join("B.md"), "# Trip\nhome: B\n").expect("a library file");
    let mut a = app_in(&dir);
    let source = dir.join("Doc.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let dest = a
        .plan
        .as_ref()
        .expect("open")
        .groups
        .iter()
        .find(|g| g.file.ends_with("B.md"))
        .cloned()
        .expect("the second group");
    a.plan.as_mut().expect("open").set_dest(dest);
    press(&mut a, KeyName::Down);
    assert_eq!(a.plan.as_ref().expect("open").problem(), None);
    press(&mut a, KeyName::Enter);
    assert_eq!(
        read(&library.join("A.md")),
        "# Trip\nhome: A\n",
        "untouched"
    );
    let b = read(&library.join("B.md"));
    assert!(b.contains("[Asakusa]") && b.contains("[Nara]"), "{b}");
    assert!(library.join("B/asakusa.md").is_file(), "the note is in B");
    assert!(!library.join("A/asakusa.md").exists(), "nothing went to A");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A8: a plan kept by Escape, shown again after the document was saved with a change, refuses to
/// write the text it was made from.
#[test]
fn a_kept_plan_refuses_to_write_after_the_document_changed() {
    let dir = scratch("plan-parked");
    let library = dir.join("library");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, "## One\n\nalpha\n\n## Two\n\nbeta\n").expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    a.compose();
    // A change, so that Escape keeps the plan: the second note is unticked.
    press(&mut a, KeyName::Down);
    press(&mut a, KeyName::Space);
    press(&mut a, KeyName::Escape);
    assert!(a.plan.is_none() && a.plan_parked.is_some());
    // The owner goes on writing in the document, and saves it.
    type_text(&mut a, "x");
    a.command(C::Save);
    let now = std::fs::read(&source).expect("the source");
    assert!(
        now.starts_with(b"x## One"),
        "{:?}",
        String::from_utf8_lossy(&now)
    );
    // Show: Enter writes nothing, and the card says the document changed.
    assert!(a.plan_show());
    press(&mut a, KeyName::Enter);
    assert!(!library.join("Trip").exists(), "no note was written");
    assert!(a.plan.is_some(), "the card stays; toast: {:?}", toast(&a));
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    let library = dir.join("library");
    assert!(!library.join("Trip").exists(), "no note was written");
    assert!(mdedit_core::runs::list(&library).is_empty(), "no record");
    let said = blocked(&a);
    assert!(
        said.contains("has changed since this plan was made"),
        "{said}"
    );
    // The write itself refuses too, with the same words on the bar.
    a.plan_write();
    let said = toast(&a);
    assert!(
        said.starts_with("The run could not start: ") && said.contains("has changed since"),
        "{said}"
    );
    assert!(!library.join("Trip").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A8: a document whose bytes are not text is refused, as plan 3.11 requires.
#[test]
fn a_document_whose_bytes_are_not_text_is_refused_by_split_into_notes() {
    let dir = scratch("plan-lossy");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    // Not text: UTF-16's byte-order mark and a NUL, which the reader fills in with U+FFFD.
    std::fs::write(&source, [0xFF, 0xFE, b'a', 0, b'b']).expect("the source");
    open_now(&mut a, &source);
    assert!(
        a.docs
            .active_doc()
            .and_then(|d| d.ready())
            .is_some_and(|r| r.info.lossy),
        "the document is lossy"
    );
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    assert_eq!(toast(&a), crate::commands::strings::split_lossy("Trip.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A11: a build with no session has no library at all -- nothing of the owner's is read or
/// written -- and Split into notes refuses for want of a folder.
#[test]
fn a_build_with_no_session_has_no_library() {
    let dir = scratch("plan-no-session");
    let mut a = app();
    a.args.no_session = true;
    assert_eq!(a.library_dir(), None, "a build with no session has none");
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(!a.plan_open_active(), "no library folder, no plan");
    assert!(a.plan.is_none());
    assert_eq!(toast(&a), crate::commands::strings::LIBRARY_NO_FOLDER);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A6: the plan uses the library folder the window knows, read as the plan opens, even when
/// nothing has read the library yet.
#[test]
fn split_into_notes_reads_the_library_first() {
    let dir = scratch("plan-read-first");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).expect("the source");
    open_now(&mut a, &source);
    assert!(
        a.docs.library_stamp.dir.as_os_str().is_empty(),
        "the library was never read"
    );
    assert!(a.plan_open_active(), "the plan opens");
    assert_eq!(a.plan.as_ref().expect("open").root(), dir.join("library"));
    assert_eq!(a.docs.library.dir, dir.join("library"), "read as it opened");
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(
        dir.join("library")
            .join("Trip")
            .join("asakusa.md")
            .is_file()
    );
    assert!(!dir.join("Trip").exists(), "nothing in the starting folder");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A6: "AI runs…" lists the records of the one library folder, read now, before anything else
/// loaded the library.
#[test]
fn ai_runs_lists_the_library_folders_records_before_the_library_was_read() {
    let (_a, library, _record, dir) = written("plan-open-runs", SECTIONED);
    assert_eq!(mdedit_core::runs::list(&library).len(), 1);
    // A fresh window that never showed the Notes pane: its library folder is empty until now.
    let mut b = app();
    b.session_path = Some(dir.join("settings.ini"));
    assert!(b.docs.library_stamp.dir.as_os_str().is_empty());
    b.open_runs();
    assert_eq!(b.ui.runs.list.len(), 1, "the record is listed");
    assert_eq!(b.ui.dialog.as_ref().map(|d| d.kind), Some(DialogKind::Runs));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A record of a kind this build does not write - a word from a later version - is listed with
/// the newer-version records, with nothing to press, and nothing in it is shown or undone.
#[test]
fn a_record_of_a_kind_this_build_does_not_write_is_listed_as_a_newer_versions() {
    let (mut a, library, record_path, dir) = written("plan-future-record", SECTIONED);
    let record = mdedit_core::runs::load(&record_path, &library).expect("the record");
    // A kind word no build knows, written into a record's own JSON. `Kind::Rewrite` no longer
    // stands for this: phase W writes it, so it is read, shown and undone here (D-145).
    let text = record
        .to_json(&library)
        .replace("\"kind\": \"split\"", "\"kind\": \"from-a-later-version\"");
    assert!(text.contains("from-a-later-version"), "{text}");
    let path = library
        .join(".runs")
        .join("2099-01-01T00-00-00Z-future.json");
    std::fs::write(&path, &text).expect("the future record");
    // The split's own record is still there and is listed; the unknown kind is not.
    assert_eq!(mdedit_core::runs::list(&library).len(), 1);
    a.open_runs();
    assert_eq!(a.ui.runs.list.len(), 1, "only the split can be undone here");
    assert!(
        a.ui.runs.unread.iter().any(|u| u.newer && u.path == path),
        "the unknown record is listed as a later version's"
    );
    // And nothing in it is acted on: this build cannot read it, so there is no question and the
    // file is left as it is.
    assert!(
        mdedit_core::runs::load(&path, &library).is_none(),
        "a kind this build does not write is not a record it can use"
    );
    a.run_undo_ask(path.clone());
    assert!(a.ui.runs.undo.is_none(), "there is no undo question");
    assert!(path.is_file(), "the record is left as it is");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, A F8: a rewrite's record may name a file anywhere, not only in the library (D-162),
/// so the question before its undo names each file it would put back, where it is.
#[test]
fn the_undo_question_of_a_rewrite_names_each_file_it_puts_back() {
    let dir = scratch("plan-undo-rewrite-names");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).expect("the library");
    let mut a = app_in(&dir);
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("a folder outside the library");
    let one = elsewhere.join("letter.md");
    let two = library.join("draft.md");
    let (path, mut record) =
        mdedit_core::runs::start_rewrite(&library, "Shorter.", None, &one).expect("the record");
    for file in [&one, &two] {
        std::fs::write(file, "the old words\n").expect("a file");
        let rewrite = mdedit_core::runs::RewriteFile {
            path: file.to_path_buf(),
            before: "the old words\n".to_string(),
            after: "new words\n".to_string(),
            bom: false,
        };
        mdedit_core::runs::rewrite_into(&path, &mut record, &library, &rewrite).expect("rewritten");
    }
    a.run_undo_ask(path);
    let (_, question, can) = a.ui.runs.undo.clone().expect("the question");
    assert!(can, "{question}");
    for file in [&one, &two] {
        assert!(
            question.contains(&*file.display().to_string()),
            "{} is named: {question}",
            file.display()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, B11, the core's half: a write that starts while the plan's own split is out stops
/// that split, as closing the card does. In "Split them" the next file's card opens at once, and
/// the answer for this one must not reach it.
#[test]
fn writing_the_plan_stops_its_split_that_is_still_out() {
    super::ai_tests::engine();
    let dir = scratch("plan-write-split-out");
    let mut a = app_in(&dir);
    a.docs.prefs.ai_connection = mdedit_core::ai::Connection::ClaudeApi;
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n\n## Nara\n\nthe deer\n",
    )
    .expect("the source");
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    a.compose();
    a.plan_ai(crate::plan_ui::AiAct::Ask);
    let i = a.ai.instruction().expect("the split panel");
    i.field.set_text("SPLITSLOW take your time");
    press(&mut a, KeyName::Enter);
    assert!(a.ai.split.is_some(), "the request is out");
    assert!(a.plan.is_some(), "the plan is back while it waits");
    assert!(a.docs.ai_status.is_some(), "the status line says it is out");
    a.plan_write();
    assert!(a.plan.is_none(), "the plan was written");
    assert!(a.ai.split.is_none(), "and its split stopped with it");
    // The status line no longer says the split is out (found at the merge with the AI agent's
    // half, whose own test asks the same in "Split them").
    assert!(a.docs.ai_status.is_none(), "{:?}", a.docs.ai_status);
    assert!(
        dir.join("library")
            .join("Trip")
            .join("Tokyo")
            .join("asakusa.md")
            .is_file()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures plan 4.4: after a split the first note is in a tab, and its preview is not turned
/// on; with "Nothing" no tab opens.
#[test]
fn a_split_opens_its_first_note_and_leaves_the_preview_as_it_was() {
    let (mut a, library, source, dir) = planned("plan-after");
    let _ = super::preview::preview_asked();
    press(&mut a, KeyName::Enter);
    let first = library.join("Trip").join("Tokyo").join("asakusa.md");
    let front = a.docs.active_doc().and_then(|d| d.path.clone());
    assert_eq!(
        front.as_deref(),
        Some(first.as_path()),
        "the first note is in front"
    );
    assert!(
        super::preview::preview_asked().is_empty(),
        "the preview is not turned on"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let (mut a, _library, source2, dir) = planned("plan-after-nothing");
    a.docs.prefs.ai_after_run = mdedit_core::prefs::AfterRun::Nothing;
    press(&mut a, KeyName::Enter);
    let front = a.docs.active_doc().and_then(|d| d.path.clone());
    assert_eq!(front.as_deref(), Some(source2.as_path()), "nothing opened");
    let _ = (source, std::fs::remove_dir_all(&dir));
}

#[test]
fn pin_final_finish_shows_recovery_and_clear_does_not_finish_the_run() {
    use mdedit_core::runs;

    let (mut a, library, _, dir) = planned("run-finish-recovery");
    press(&mut a, KeyName::Enter);
    let mut run = runs::list(&library).pop().unwrap();
    run.record.state = runs::State::LinksPending;
    run.record.close(&run.path, &library).unwrap();
    let bytes = std::fs::read(&run.path).unwrap();
    let marker = run.path.with_extension("undo-intent");
    std::fs::write(&marker, "Interrupted undo").unwrap();

    a.open_runs();
    a.compose();
    let (_, rect) = *a
        .overlay_hits
        .iter()
        .find(|(hit, _)| *hit == Hit::DlgRunFinish)
        .unwrap();
    a.pointer_moved(rect.cx(), rect.cy());
    a.left_press();
    a.left_release();

    assert!(a.ui.runs.recovery.is_some());
    assert!(marker.is_file());
    let lock = library
        .join(".run-locks")
        .join(run.path.file_name().unwrap())
        .with_extension("lock");
    let competing = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    competing.try_lock().unwrap();
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(marker.exists());
    assert!(toast(&a).contains(crate::commands::strings::RUN_WRITE_BUSY));
    competing.unlock().unwrap();
    a.run_undo_ask(run.path.clone());
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(!marker.exists());
    assert_eq!(std::fs::read(&run.path).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replaced_undo_recovery_marker_requires_a_new_review() {
    use mdedit_core::runs;
    let (mut a, library, _, dir) = planned("run-finish-replaced-recovery");
    press(&mut a, KeyName::Enter);
    let mut run = runs::list(&library).pop().unwrap();
    run.record.state = runs::State::LinksPending;
    run.record.close(&run.path, &library).unwrap();
    let marker = run.path.with_extension("undo-intent");
    std::fs::write(&marker, "Interrupted undo").unwrap();
    a.open_runs();
    a.compose();
    let (_, rect) = *a
        .overlay_hits
        .iter()
        .find(|(hit, _)| *hit == Hit::DlgRunFinish)
        .unwrap();
    a.pointer_moved(rect.cx(), rect.cy());
    a.left_press();
    a.left_release();
    assert!(a.ui.runs.recovery.is_some());
    std::fs::write(&marker, "A different interrupted undo").unwrap();
    a.compose();
    press(&mut a, KeyName::Enter);
    assert_eq!(read(&marker), "A different interrupted undo");
    assert!(toast(&a).contains("review it again"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_extra_bom_cannot_alias_the_verified_unlink_digest() {
    use mdedit_core::runs::{Added, Gate, LinkRemoval};
    let dir = scratch("verified-unlink-bom");
    let library = dir.join("library");
    std::fs::create_dir(&library).unwrap();
    let group = library.join("group.md");
    let before = "# Group\n";
    let line = "- [Note](note.md)";
    let after = format!("{before}\n{line}\n");
    let bytes = format!("\u{FEFF}\u{FEFF}{after}");
    std::fs::write(&group, &bytes).unwrap();
    let added = Added {
        file: group.clone(),
        before: before.into(),
        written: mdshared_app::update::sha256_hex(after.as_bytes()),
    };
    let removal = LinkRemoval {
        path: library.join("note.md"),
        sections: Vec::new(),
        line: line.into(),
    };
    let mut a = app_in(&dir);
    let mut gate = super::plan_write::PlanGate::new(&mut a, library);
    let result = gate.remove_links_verified(&group, &[removal], &[], &added);
    assert!(result.is_err());
    assert_eq!(read(&group), bytes);
}

/// Release review 1.8.0 (a Low): a name that holds something that cannot be read as the note's
/// text (here a folder) is taken, not free: the note of the rest gets the next name.
#[test]
fn a_name_that_cannot_be_read_is_taken_not_free() {
    let dir = scratch("plan-free-or-same");
    std::fs::create_dir_all(dir.join("rest.md")).unwrap();
    let (path, already) =
        super::plan_write::free_or_same(&dir, "rest", "# Rest\n", &[]).expect("a name");
    assert_eq!(path, dir.join("rest 2.md"));
    assert!(!already);
    // The same text there already is "already there"; nothing there is free.
    std::fs::write(dir.join("rest 2.md"), "# Rest\n").unwrap();
    let (path, already) =
        super::plan_write::free_or_same(&dir, "rest", "# Rest\n", &[]).expect("a name");
    assert_eq!((path, already), (dir.join("rest 2.md"), true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gap_plan_preflight_refuses_a_stream_at_write() {
    let (mut a, library, source, _dir) = planned("gap-plan-fifo");
    crate::library_pane::test_read::with_fifo(&source, || {
        press(&mut a, KeyName::Enter);
        assert!(a.plan.is_some());
        assert!(!library.join("Trip.md").exists());
    });
}

#[test]
fn split_holds_the_run_lock_at_checkpoint_publication() {
    let (mut a, _, _, _) = planned("split-checkpoint-lock");
    super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(|run| {
        let lock = run
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(".run-locks")
            .join(run.file_name().unwrap())
            .with_extension("lock");
        let second = std::fs::File::options()
            .read(true)
            .write(true)
            .open(lock)
            .unwrap();
        assert!(matches!(
            second.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
    })));
    a.plan_write();
    assert!(a.plan.is_none(), "{}", toast(&a));
}

#[test]
fn an_interrupted_split_checkpoints_its_first_note_before_publishing_the_second() {
    let (mut a, library, _, _) = planned("split-interrupted-note");
    let first = library.join("Trip/Tokyo/asakusa.md");
    let second = library.join("Trip/Tokyo/nara.md");
    let runs = library.clone();
    let first_written = first.clone();
    super::split_write::AFTER_PUBLISH.set(Some(Box::new(move |path| {
        let saved = mdedit_core::runs::load(path, &runs).unwrap();
        assert_eq!(saved.state, mdedit_core::runs::State::Writing);
        assert!(saved.notes[0].created && !saved.notes[1].created);
        assert!(first_written.is_file());
        panic!("simulated exit after publishing a note");
    })));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.plan_write()));
    assert!(stopped.is_err());
    let run = mdedit_core::runs::list(&library)
        .into_iter()
        .next()
        .unwrap();
    assert!(run.record.notes[0].created && first.is_file() && !second.exists());
    // A replacement has the same bytes. Undo must keep that entry and its bytes.
    let bytes = std::fs::read(&first).unwrap();
    std::fs::rename(&first, first.with_extension("previous")).unwrap();
    std::fs::write(&first, &bytes).unwrap();
    let mut bin = super::split_write::OwnedNotes {
        record: &run.record,
        bin: mdedit_core::runs::Delete,
    };
    assert!(mdedit_core::runs::Bin::may_remove(&mut bin, &first).is_err());
    assert_eq!(std::fs::read(first).unwrap(), bytes);
}

#[test]
fn split_publication_returns_before_the_window_uses_its_result() {
    let (mut a, library, _, _) = planned("split-worker");
    a.split_background_in_test = true;
    a.plan_write();
    assert!(a.split_job.is_some());
    assert!(
        a.plan.is_some(),
        "the plan is held until the worker replies"
    );
    assert_eq!(
        a.plan.as_ref().unwrap().blocked.as_deref(),
        Some("Writing the notes…")
    );
    a.timed_exit();
    assert!(!a.exit);
    let until = Instant::now() + std::time::Duration::from_secs(8);
    while a.split_job.is_some() {
        assert!(Instant::now() < until, "the split worker did not finish");
        a.split_take_written();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(a.exit);
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
}

#[test]
fn split_checkpoints_a_large_plan_in_batches() {
    use std::cell::Cell;
    use std::rc::Rc;
    fn count_checkpoints(n: Rc<Cell<usize>>) {
        super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(move |_| {
            n.set(n.get() + 1);
            count_checkpoints(n);
        })));
    }
    let dir = scratch("split-checkpoint-count");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    let mut text = String::from("# Tokyo\n\n");
    for i in 0..130 {
        text.push_str(&format!("## Stop {i}\n\nNotes from stop {i}.\n\n"));
    }
    std::fs::write(&source, text).unwrap();
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let n = Rc::new(Cell::new(0));
    count_checkpoints(n.clone());
    a.plan_write();
    super::split_write::BEFORE_CHECKPOINT.take();
    let run = mdedit_core::runs::list(&dir.join("library")).pop().unwrap();
    assert_eq!(
        run.record.notes.iter().filter(|note| note.created).count(),
        130
    );
    assert!(n.get() <= 6, "{} checkpoints for 130 notes", n.get());
}

#[test]
fn a_checkpoint_keeps_a_substituted_entry_and_its_target() {
    let (mut a, library, _, dir) = planned("split-record-replaced");
    let target = dir.join("target.json");
    let saved = target.clone();
    super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(move |run| {
        std::fs::write(&saved, std::fs::read(run).unwrap()).unwrap();
        std::fs::rename(run, run.with_extension("original")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&saved, run).unwrap();
        #[cfg(windows)]
        std::fs::hard_link(&saved, run).unwrap();
    })));
    a.plan_write();
    let bytes = std::fs::read(&target).unwrap();
    let original = std::fs::read_dir(library.join(mdedit_core::runs::RUNS_DIR))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "original"))
        .unwrap();
    assert_eq!(bytes, std::fs::read(original).unwrap());
    assert!(!library.join("Trip/Tokyo/asakusa.md").exists());
}

#[test]
fn a_split_can_be_undone_after_relocating_the_library() {
    let (mut a, library, _, dir) = planned("split-relocated");
    a.plan_write();
    assert!(
        library.join("Trip/Tokyo/asakusa.md").is_file(),
        "{}",
        toast(&a)
    );
    drop(a);
    let new_home = dir.join("relocated");
    // Move the entries by rename, preserving file identities. Windows can refuse to
    // rename the top-level folder while a filesystem watcher still holds it open.
    std::fs::create_dir(&new_home).unwrap();
    for name in [mdedit_core::runs::RUNS_DIR, ".run-locks", "Trip", "Trip.md"] {
        crate::docs::move_no_replace(&library.join(name), &new_home.join(name))
            .unwrap_or_else(|e| panic!("moving {name}: {e}"));
    }
    let run = mdedit_core::runs::list(&new_home).pop().unwrap();
    assert!(
        run.record
            .notes
            .iter()
            .all(|note| note.path.starts_with(&new_home))
    );
    let mut a = app_in(&dir);
    a.set_library_dir(&new_home.to_string_lossy());
    assert!(a.run_undo_for_test(run.path), "{}", toast(&a));
    assert!(!new_home.join("Trip/Tokyo/asakusa.md").exists());
}

#[test]
fn split_recycle_verifies_the_file_actually_moved_into_staging() {
    let (mut a, library, _, dir) = planned("split-disposal-substitution");
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    let note = library.join("Trip/Tokyo/asakusa.md");
    let bytes = std::fs::read(&note).unwrap();
    let mut system = crate::recycle::FolderBin::new(&dir.join("bin"));
    let mut bin = super::split_write::OwnedNotes {
        record: &run.record,
        bin: crate::recycle::Through(&mut system),
    };
    super::split_write::BEFORE_DISPOSE.set(Some(Box::new(|path| {
        let coincidental = std::fs::read(path).unwrap();
        std::fs::rename(path, path.with_extension("original")).unwrap();
        std::fs::write(path, coincidental).unwrap();
    })));
    assert!(mdedit_core::runs::Bin::recycle(&mut bin, &note).is_err());
    assert_eq!(std::fs::read(&note).unwrap(), bytes);
    assert!(system.calls.borrow().is_empty());
}

#[test]
fn split_undo_preserves_a_collision_in_its_staging_folder() {
    let (mut a, library, _, dir) = planned("split-disposal-collision");
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    let note = library.join("Trip/Tokyo/asakusa.md");
    let saved = std::rc::Rc::new(std::cell::RefCell::new(None));
    let other = saved.clone();
    super::split_write::BEFORE_DISPOSE_MOVE.set(Some(Box::new(move |path| {
        std::fs::write(path, b"sync created this").unwrap();
        other.replace(Some(path.to_owned()));
    })));
    let mut system = crate::recycle::FolderBin::new(&dir.join("bin"));
    let mut bin = super::split_write::OwnedNotes {
        record: &run.record,
        bin: crate::recycle::Through(&mut system),
    };
    let error = mdedit_core::runs::Bin::recycle(&mut bin, &note).unwrap_err();
    let saved = saved.take().unwrap();
    assert!(
        error.contains(&saved.parent().unwrap().display().to_string()),
        "{error}"
    );
    assert_eq!(std::fs::read(saved).unwrap(), b"sync created this");
    assert!(note.is_file());
    assert!(system.calls.borrow().is_empty());
}

#[test]
fn split_undo_keeps_created_notes_from_a_record_without_receipts() {
    let (mut a, library, _, dir) = planned("split-no-undo-receipt");
    a.plan_write();
    let mut run = mdedit_core::runs::list(&library).pop().unwrap();
    run.record.originals.clear();
    let note = library.join("Trip/Tokyo/asakusa.md");
    let mut system = crate::recycle::FolderBin::new(&dir.join("bin"));
    let mut bin = super::split_write::OwnedNotes {
        record: &run.record,
        bin: crate::recycle::Through(&mut system),
    };
    let error = mdedit_core::runs::Bin::recycle(&mut bin, &note).unwrap_err();
    assert!(error.contains("no creation receipt"), "{error}");
    assert!(note.is_file());
    assert!(system.calls.borrow().is_empty());
}

#[test]
fn split_opens_the_first_verified_note() {
    let (mut a, library, _, _) = planned("split-first-verified");
    let first = library.join("Trip/Tokyo/asakusa.md");
    super::split_write::BEFORE_VERIFY.set(Some(Box::new(move || {
        std::fs::remove_file(first).unwrap();
    })));
    a.plan_write();
    assert!(
        a.docs
            .active_doc()
            .and_then(|doc| doc.path.as_ref())
            .is_some_and(|path| path.ends_with("Trip/Tokyo/nara.md"))
    );
    assert!(a.ui.library.rows.iter().any(|row| matches!(
        &row.kind,
        crate::library_pane::Kind::Note { .. }
    ) && row.label == "Nara"));
}

#[test]
fn split_keeps_plan_order_when_a_later_note_is_already_there() {
    let dir = scratch("split-batch-link-order");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(
        &source,
        "# Days\n\n## First\n\none\n\n## Second\n\ntwo\n\n## Third\n\nthree\n",
    )
    .unwrap();
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    let card = a.plan.as_ref().unwrap();
    let third = card.targets[2].path.clone();
    std::fs::create_dir_all(third.parent().unwrap()).unwrap();
    std::fs::write(third, card.plan.note_text(2)).unwrap();
    a.plan_write();
    let listing = std::fs::read_to_string(dir.join("library/Trip.md")).unwrap();
    assert!(
        listing.find("[Second]").unwrap() < listing.find("[Third]").unwrap(),
        "{listing}"
    );
}

#[test]
fn split_prepares_the_source_and_disk_check_on_its_worker() {
    let dir = scratch("split-preview-worker");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).unwrap();
    open_now(&mut a, &source);
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    assert!(a.plan.is_none());
    assert!(a.split_preview.is_some());
    let until = Instant::now() + std::time::Duration::from_secs(5);
    while a.split_preview.is_some() {
        a.take_split_preview();
        assert!(Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(a.plan.is_some());
}

#[test]
fn split_refuses_a_section_redirected_between_batches() {
    let (mut a, library, _, dir) = planned("split-batch-containment");
    let outside = dir.join("outside");
    std::fs::create_dir(&outside).unwrap();
    let section = library.join("Trip/Tokyo");
    let target = outside.clone();
    super::split_write::AFTER_PUBLISH.set(Some(Box::new(move |_| {
        crate::docs::move_no_replace(&section, &section.with_extension("previous")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, section).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("cmd.exe")
                .current_dir(target.parent().unwrap())
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .args(["/D", "/C", "mklink", "/J", r"library\Trip\Tokyo", "outside"])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    })));
    a.plan_write();
    assert!(!outside.join("nara.md").exists());
    assert!(library.join("Trip/Tokyo.previous/asakusa.md").is_file());
}

#[cfg(unix)]
#[test]
fn split_neither_follows_an_activity_log_symlink_nor_waits_for_a_fifo() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("run.json");
    let log = record.with_extension("done");
    let other = dir.path().join("other");
    std::fs::write(&other, b"keep").unwrap();
    std::os::unix::fs::symlink(&other, &log).unwrap();
    assert!(super::split_write::note_done(&record, "done").is_err());
    assert_eq!(std::fs::read(other).unwrap(), b"keep");
    std::fs::remove_file(&log).unwrap();
    crate::library_pane::test_read::with_fifo(&log, || {
        assert!(super::split_write::note_done(&record, "done").is_err());
    });
}

#[cfg(unix)]
#[test]
fn split_preserves_the_unix_mode_of_its_checkpoint() {
    use std::os::unix::fs::PermissionsExt;
    let (mut a, library, _, _) = planned("split-record-mode");
    super::split_write::AFTER_PUBLISH.set(Some(Box::new(|path| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o640)).unwrap();
    })));
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    assert_eq!(
        run.path.metadata().unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn split_reports_a_skipped_activity_log_and_still_finishes() {
    let (mut a, library, _, _) = planned("split-log-directory");
    super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(|record| {
        std::fs::create_dir(record.with_extension("done")).unwrap();
    })));
    a.plan_write();
    assert!(a.plan.is_none());
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    let report = a.ui.results.replace.outcome.as_ref().unwrap();
    assert!(report.rows.iter().any(|row| matches!(row,
        crate::replace_ui::OutRow::Skipped { name, why } if name == "Split activity log" && why.contains(".done"))));
}

#[test]
fn split_keeps_a_source_that_is_its_own_verified_output() {
    use mdedit_core::runs::{Group, NewNote, Request};
    let dir = scratch("split-source-as-output");
    let library = dir.join("library");
    let home = library.join("Trip");
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("trip.md");
    let text = "# Trip\n\nJournal.\n";
    std::fs::write(&path, text).unwrap();
    let group = library.join("Trip.md");
    std::fs::write(&group, "# Trip\n\nhome: Trip\n").unwrap();
    let req = Request {
        library,
        source: path.clone(),
        instruction: String::new(),
        sent: None,
        group: Group {
            file: group.clone(),
            home,
            name: "Trip".into(),
            created: false,
        },
        folders: Vec::new(),
        notes: vec![NewNote {
            path: path.clone(),
            title: "Trip".into(),
            text: text.into(),
            from_source: text.into(),
            link_path: PathBuf::new(),
            sections: Vec::new(),
            ranges: vec![(1, 3)],
            heading_shift: 0,
            title_added: false,
            already: true,
        }],
        pictures: Vec::new(),
    };
    let mut bin = crate::recycle::FolderBin::new(&dir.join("bin"));
    let result = super::plan_write::split_on_disk(
        req,
        crate::plan_ui::Source {
            name: "trip.md".into(),
            lines: 3,
            bytes: text.len(),
            len: text.len() as u64,
            sha256: mdshared_app::update::sha256_hex(text.as_bytes()),
            path: Some(path.clone()),
            encoding: None,
        },
        None,
        Some(&mut bin),
        None,
    )
    .unwrap();
    assert_eq!(
        result.report.notes_present.as_slice(),
        std::slice::from_ref(&path)
    );
    let reason = result.recycled.unwrap().unwrap_err();
    assert!(
        reason.contains("trip.md") && reason.contains("source file"),
        "{reason}"
    );
    assert_eq!(read(&path), text);
    assert!(bin.calls.borrow().is_empty());
}

#[test]
fn split_refuses_same_stamp_replacement_in_the_open_documents_encoding() {
    let dir = scratch("split-stale-utf16");
    let mut a = app_in(&dir);
    let source = dir.join("Trip.md");
    let encode = |text: &str| -> Vec<u8> {
        [0xff, 0xfe]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect()
    };
    let original = encode(FLAT);
    let replacement = encode(&FLAT.replace("the river", "the beach"));
    assert_eq!(original.len(), replacement.len());
    std::fs::write(&source, &original).unwrap();
    open_now(&mut a, &source);
    assert!(
        a.plan_open_active(),
        "matching UTF-16 should open: {}",
        toast(&a)
    );
    a.plan_close();
    let stamp = source.metadata().unwrap().modified().unwrap();
    std::fs::write(&source, &replacement).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    assert_eq!(std::fs::read(source).unwrap(), replacement);
}

#[test]
fn split_failed_batch_cleans_only_its_drafts_and_opens_no_unverified_note() {
    let (mut a, library, source, _) = planned("split-failed-batch-staging");
    let home = library.join("Trip/Tokyo");
    let inspect = home.clone();
    super::split_write::AFTER_PUBLISH.set(Some(Box::new(move |_| {
        super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(move |record| {
            assert!(std::fs::read_dir(inspect).unwrap().flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".mdedit-split-")
            }));
            crate::docs::move_no_replace(record, &record.with_extension("previous")).unwrap();
            std::fs::write(record, b"foreign record").unwrap();
        })));
    })));
    a.plan_write();
    assert!(home.join("asakusa.md").is_file());
    assert!(!home.join("nara.md").exists());
    assert!(std::fs::read_dir(home).unwrap().flatten().all(|e| {
        !e.file_name()
            .to_string_lossy()
            .starts_with(".mdedit-split-")
    }));
    assert_eq!(a.docs.active_doc().unwrap().path.as_ref(), Some(&source));
}

#[test]
fn split_never_automatically_opens_an_output_rejected_at_recycle() {
    let (mut a, library, source, dir) = planned("split-recycle-no-open");
    let first = library.join("Trip/Tokyo/asakusa.md");
    let second = library.join("Trip/Tokyo/nara.md");
    let bin = crate::recycle::FolderBin::new(&dir.join("bin"));
    let calls = bin.calls.clone();
    a.recycle = Box::new(bin);
    let screen = a.plan.as_mut().unwrap();
    screen.recycle.as_mut().unwrap().refused = None;
    screen.recycle.as_mut().unwrap().wanted = true;
    screen.plan.set_rest_ticked(true);
    screen.set_dest(screen.dest.clone());
    assert!(screen.recycle_on());
    let replaced = first.clone();
    super::split_write::BEFORE_RECYCLE.set(Some(Box::new(move || {
        std::fs::remove_file(&replaced).unwrap();
        std::fs::write(replaced, "replacement").unwrap();
    })));
    a.plan_write();
    assert!(calls.borrow().is_empty() && source.is_file());
    assert_eq!(read(&first), "replacement");
    assert_eq!(a.docs.active_doc().unwrap().path.as_ref(), Some(&second));
}

#[test]
fn split_syncs_new_parents_and_published_entries_before_finishing() {
    let (mut a, library, _, _) = planned("split-sync-output-parents");
    let paths = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let synced = paths.clone();
    super::split_write::SYNC_DIRECTORY.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |path| {
            let path = mdshared_app::paths::canonical_or_absolute(path);
            synced
                .borrow_mut()
                .push((path.clone(), path.join("nara.md").is_file()));
        }))
    });
    a.plan_write();
    super::split_write::SYNC_DIRECTORY.with(|hook| hook.borrow_mut().take());
    let home = mdshared_app::paths::canonical_or_absolute(&library.join("Trip"));
    let synced = paths.borrow();
    assert!(synced.contains(&(home.clone(), false)), "{synced:?}");
    assert!(synced.contains(&(home.join("Tokyo"), true)), "{synced:?}");
    assert!(read(&library.join("Trip.md")).contains("[Nara]"));
}

#[test]
fn split_refuses_a_group_home_changed_after_preview() {
    let dir = scratch("split-changed-home");
    let mut a = app_in(&dir);
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let group = library.join("Trip.md");
    std::fs::write(&group, "# Trip\n\nhome: Original\n").unwrap();
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).unwrap();
    open_now(&mut a, &source);
    assert!(a.plan_open_active());
    std::fs::write(&group, "# Trip\n\nhome: Changed\n").unwrap();
    a.plan_write();
    assert!(
        toast(&a).contains("changed its home folder"),
        "{}",
        toast(&a)
    );
    assert!(!library.join("Original").exists());
    assert!(!library.join("Changed").exists());
}

fn finish_split_preview(a: &mut App) {
    let until = Instant::now() + std::time::Duration::from_secs(5);
    while a.split_preview.is_some() {
        a.take_split_preview();
        assert!(Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn split_destination_uses_worker_candidates_and_keeps_a_refusal_after_selection() {
    let dir = scratch("split-worker-destination");
    let mut a = app_in(&dir);
    let library = dir.join("library");
    let home = library.join("Other");
    std::fs::create_dir_all(&home).unwrap();
    let group = library.join("Other.md");
    std::fs::write(group, "# Other\n\nhome: Other\n").unwrap();
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).unwrap();
    open_now(&mut a, &source);
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    finish_split_preview(&mut a);
    let screen = a.plan.as_mut().unwrap();
    let dest = screen
        .groups
        .iter()
        .find(|g| g.name == "Other")
        .unwrap()
        .clone();
    // The file is present before the destination changes. The provisional row
    // must use the cache, and the check must still run after a selection redraw.
    std::fs::write(home.join("asakusa.md"), screen.plan.note_text(0)).unwrap();
    screen.set_dest(dest);
    assert!(!screen.targets[0].already);
    std::fs::write(&source, "different source").unwrap();
    a.check_split_preview(super::plan::Relink::KeepTicks);
    a.plan.as_mut().unwrap().select(1);
    finish_split_preview(&mut a);
    let screen = a.plan.as_ref().unwrap();
    assert!(screen.targets[0].already);
    assert_eq!(screen.sel, 1);
    assert!(
        screen
            .blocked
            .as_deref()
            .unwrap()
            .contains("has changed since this plan was made")
    );
}

#[test]
fn cut_into_notes_prepares_the_task_source_on_the_worker() {
    let dir = scratch("split-task-worker");
    let mut a = app_in(&dir);
    std::fs::create_dir_all(dir.join("library")).unwrap();
    let source = dir.join("Trip.md");
    std::fs::write(&source, FLAT).unwrap();
    a.task_open(crate::task_ui::TaskKind::Split, vec![source]);
    a.split_background_in_test = true;
    a.task_split_start();
    assert!(a.task.is_some() && a.plan.is_none() && a.split_preview.is_some());
    finish_split_preview(&mut a);
    assert!(a.task.is_none() && a.plan.is_some());
}

#[test]
fn split_refuses_a_preview_superseded_by_a_library_read() {
    let (mut a, library, _, _) = planned("split-preview-superseded");
    a.plan_close();
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    let super::plan::SplitPreview::Open(ready) = a.split_preview.take().unwrap().wait().unwrap()
    else {
        panic!("the Split preview did not return");
    };
    assert!(ready.is_ok());
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("Trip.md"), "# Trip\n\nhome: Changed\n").unwrap();
    a.library_rows();
    assert!(!a.open_split_preview(ready));
    assert!(a.plan.is_none());
    assert!(toast(&a).contains("library changed"), "{}", toast(&a));
}

#[test]
fn split_resolves_group_link_paths_in_disk_preflight() {
    let (a, library, _, _) = planned("split-preflight-link-paths");
    let screen = a.plan.as_ref().unwrap();
    let (mut req, rest) = super::plan_write::split_check_input(screen).unwrap();
    assert!(
        req.notes
            .iter()
            .all(|note| note.link_path.as_os_str().is_empty())
    );
    super::plan_write::plan_check_on_disk(&screen.source, &mut req, rest).unwrap();
    assert!(
        req.notes
            .iter()
            .all(|note| { note.link_path == crate::library_pane::link_path(&library, &note.path) })
    );
}

#[test]
fn split_refuses_to_open_a_same_byte_replacement_after_verifying_it() {
    let (mut a, library, source, _) = planned("split-open-replaced-identity");
    let note = library.join("Trip/Tokyo/asakusa.md");
    let replaced = [note.clone(), note.with_file_name("nara.md")];
    super::split_write::BEFORE_RECYCLE.set(Some(Box::new(move || {
        for path in replaced {
            let bytes = std::fs::read(&path).unwrap();
            std::fs::rename(&path, path.with_extension("previous")).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    })));
    assert!(!a.ui.library.on);
    a.plan_write();
    assert!(note.is_file());
    assert!(
        !a.ui.library.on,
        "the pane must stay closed after rejecting the first note"
    );
    assert!(
        a.ui.library.cur.is_none(),
        "no unverified output should be selected"
    );
    assert_eq!(a.docs.active_doc().unwrap().path.as_ref(), Some(&source));
    assert!(toast(&a).contains("file identity changed"), "{}", toast(&a));
}

#[test]
fn split_refuses_to_open_changed_bytes_from_the_original_note_handle() {
    let (mut a, library, source, _) = planned("split-open-changed-bytes");
    let note = library.join("Trip/Tokyo/asakusa.md");
    super::split_write::BEFORE_RECYCLE.set(Some(Box::new(move || {
        let text = std::fs::read_to_string(&note).unwrap();
        let replacement = text.replace("river", "shore");
        assert_ne!(text, replacement);
        std::fs::write(note, replacement).unwrap();
    })));
    a.plan_write();
    assert_eq!(a.docs.active_doc().unwrap().path.as_ref(), Some(&source));
    assert!(toast(&a).contains("contents changed"), "{}", toast(&a));
}

#[test]
fn split_preview_installs_the_workers_bin_availability() {
    use crate::recycle::RecycleBin;
    let (mut a, _, source, dir) = planned("split-preview-bin-worker");
    a.plan_close();
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    assert!(a.recycle.refusal(&source).is_none());
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    finish_split_preview(&mut a);
    let bin = a.plan.as_ref().unwrap().recycle.as_ref().unwrap();
    assert!(!bin.wanted);
    assert_eq!(bin.refused, crate::recycle::NoBin.refusal(&source));
    assert!(bin.refused.is_some());
}

#[test]
fn split_checks_the_home_of_the_group_used_to_write_links() {
    let (mut a, library, _, _) = planned("split-home-changed-at-link");
    let group = library.join("Trip.md");
    let changed = "# Trip\n\nhome: Somewhere else\n";
    let file = group.clone();
    super::split_write::BEFORE_VERIFY.set(Some(Box::new(move || {
        std::fs::write(file, changed).unwrap();
    })));
    a.plan_write();
    assert_eq!(std::fs::read_to_string(&group).unwrap(), changed);
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    assert!(
        toast(&a).contains("changed its home folder"),
        "{}",
        toast(&a)
    );
    let runs = mdedit_core::runs::list(&library);
    assert_eq!(runs[0].record.state, mdedit_core::runs::State::LinksPending);

    let path = &runs[0].path;
    a.split_background_in_test = true;
    a.run_finish(path.clone());
    assert!(a.split_job.is_some(), "Finish must hash on the worker");
    finish_recovery(&mut a);
    assert_eq!(std::fs::read_to_string(&group).unwrap(), changed);
    assert!(
        toast(&a).contains("changed its home folder"),
        "{}",
        toast(&a)
    );
    assert_eq!(
        mdedit_core::runs::load(path, &library).unwrap().state,
        mdedit_core::runs::State::LinksPending
    );
}

#[test]
fn split_syncs_the_parent_of_a_new_library_root() {
    let (mut a, library, _, dir) = planned("split-sync-library-parent");
    assert!(!library.exists());
    let observed = std::rc::Rc::new(std::cell::Cell::new(false));
    let sync = observed.clone();
    let parent = dir.canonicalize().unwrap();
    super::split_write::SYNC_DIRECTORY.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |path| {
            if path.canonicalize().unwrap() == parent {
                sync.set(true);
            }
        }));
    });
    a.plan_write();
    super::split_write::SYNC_DIRECTORY.with(|hook| hook.borrow_mut().take());
    assert!(observed.get());
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
}

#[test]
fn a_split_card_owns_its_cache_until_closed_or_dropped() {
    let (mut a, _, _, _) = planned("split-cache-life");
    a.plan_close();
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    finish_split_preview(&mut a);
    let cache = a.split_found.clone().unwrap();
    assert!(cache.upgrade().is_some());
    a.plan_close();
    assert!(cache.upgrade().is_none() && a.split_found.is_none() && a.split_edit.is_none());
    assert!(a.plan_open_active());
    finish_split_preview(&mut a);
    let cache = a.split_found.clone().unwrap();
    a.plan.as_mut().unwrap().edited = true;
    a.plan_close();
    assert!(cache.upgrade().is_some());
    assert!(a.plan_show());
    finish_split_preview(&mut a);
    a.plan_close();
    a.plan_drop();
    assert!(cache.upgrade().is_none() && a.split_found.is_none() && a.split_edit.is_none());
}

fn finish_recovery(a: &mut App) {
    let until = Instant::now() + std::time::Duration::from_secs(8);
    while a.split_job.is_some() || a.undo_check.is_some() {
        assert!(Instant::now() < until, "the recovery worker did not reply");
        a.take_undo_check();
        a.split_take_written();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn split_undo_prepares_bin_consent_on_the_worker_and_keeps_the_run_revision() {
    let (mut a, library, _, dir) = planned("split-undo-worker");
    a.plan_write();
    let saved = mdedit_core::runs::list(&library).pop().unwrap();
    let note = saved.record.notes[0].path.clone();
    // The window's fake bin is available. Its background fixture uses NoBin.
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.split_background_in_test = true;
    a.run_undo_ask(saved.path.clone());
    assert!(
        a.undo_check.is_some() && !a.disk_busy(),
        "Undo preparation must run on a dismissible worker"
    );
    assert!(
        a.ui.runs.asked.is_none(),
        "consent must wait for preparation"
    );
    finish_recovery(&mut a);
    let approval = a.ui.runs.asked.as_ref().expect("the worker's question");
    assert!(approval.permanent.contains(&note));

    let bytes = std::fs::read(&saved.path).unwrap();
    std::fs::rename(&saved.path, saved.path.with_extension("previous")).unwrap();
    std::fs::write(&saved.path, bytes).unwrap();
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(
        a.split_job.is_some(),
        "confirmed Undo must run on the writer"
    );
    finish_recovery(&mut a);
    assert!(note.is_file());
    assert!(toast(&a).contains("record changed"), "{}", toast(&a));
}

#[test]
fn split_retry_flushes_the_library_parent_after_a_failed_sync() {
    let (mut a, library, _, dir) = planned("split-retry-sync-parent");
    super::split_write::SYNC_DIRECTORY_ERROR.with(|hook| {
        *hook.borrow_mut() = Some(dir.canonicalize().unwrap());
    });
    a.plan_write();
    let root_was_rolled_back = !library.exists();
    a.plan_write();
    let retried_too_soon = library.join("Trip.md").exists();
    super::split_write::SYNC_DIRECTORY_ERROR.with(|hook| hook.borrow_mut().take());
    assert!(
        root_was_rolled_back,
        "the unflushed empty directory must be rolled back"
    );
    assert!(
        !retried_too_soon,
        "retry accepted a directory whose parent still failed to sync"
    );
    assert!(
        toast(&a).contains("test directory sync failure"),
        "{}",
        toast(&a)
    );
    a.plan_write();
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
}

#[test]
fn split_in_an_established_library_does_not_flush_its_traversal_only_parent() {
    let (mut a, library, _, dir) = planned("split-established-parent");
    std::fs::create_dir(&library).unwrap();
    // Fault injection for a parent that allows traversal but refuses a flush.
    super::split_write::SYNC_DIRECTORY_ERROR.set(Some(dir.canonicalize().unwrap()));
    a.plan_write();
    super::split_write::SYNC_DIRECTORY_ERROR.take();
    assert!(
        library.join("Trip/Tokyo/asakusa.md").is_file(),
        "{}",
        toast(&a)
    );
}

#[test]
fn split_confirmed_undo_asks_again_before_permanent_removal() {
    let (mut a, library, _, dir) = planned("split-undo-permanent-again");
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    let note = &run.record.notes[0].path;
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.run_undo_ask(run.path.clone());
    assert!(a.ui.runs.asked.as_ref().unwrap().permanent.is_empty());
    // In the worker there is no Bin.
    a.split_background_in_test = true;
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(a.disk_busy());
    finish_recovery(&mut a);
    assert!(note.is_file());
    assert!(a.ui.runs.asked.as_ref().unwrap().permanent.contains(note));
    assert!(toast(&a).contains("Recycle Bin changed"));
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(a.disk_busy());
    finish_recovery(&mut a);
    assert!(!note.exists());
}

#[test]
fn split_confirmed_undo_keeps_an_unsaved_group_and_its_listed_notes() {
    let (mut a, library, _, _) = planned("split-undo-unsaved-group");
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    let group = &run.record.group.file;
    let original = read(group);
    open_now(&mut a, group);
    type_text(&mut a, "unsaved");
    a.split_background_in_test = true;
    a.run_undo_ask(run.path);
    finish_recovery(&mut a);
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(a.disk_busy());
    finish_recovery(&mut a);
    assert_eq!(read(group), original);
    assert!(run.record.notes.iter().all(|note| note.path.is_file()));
}

#[test]
fn split_undo_preparation_can_be_dismissed_by_escape_and_window_close() {
    let (mut a, library, _, _) = planned("split-undo-dismiss");
    a.plan_write();
    let run = mdedit_core::runs::list(&library).pop().unwrap();
    let note = &run.record.notes[0].path;
    a.split_background_in_test = true;
    a.open_runs();
    a.run_undo_ask(run.path.clone());
    assert!(a.undo_check.is_some() && !a.disk_busy());
    press(&mut a, KeyName::Escape);
    assert!(a.undo_check.is_none() && a.ui.dialog.is_none());
    a.woken(Wake::UndoChecked);
    assert!(a.ui.runs.asked.is_none() && a.ui.dialog.is_none());
    assert!(note.is_file());

    a.run_undo_ask(run.path);
    assert!(a.undo_check.is_some());
    a.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(
        a.exit && a.disk_exit.is_none(),
        "Close should not wait for preparation"
    );
    a.woken(Wake::UndoChecked);
    assert!(a.undo_check.is_none() && a.ui.runs.asked.is_none() && note.is_file());
}

#[test]
fn split_panel_round_trip_keeps_rechecked_collision_names() {
    let (mut a, library, _, _) = planned("split-panel-collision");
    a.plan_close();
    a.docs.prefs.ai_connection = mdedit_core::ai::Connection::ClaudeApi;
    a.split_background_in_test = true;
    assert!(a.plan_open_active());
    finish_split_preview(&mut a);
    let colliding = library.join("Trip/Tokyo/asakusa.md");
    assert_eq!(a.plan.as_ref().unwrap().targets[0].path, colliding);
    a.plan_ai(crate::plan_ui::AiAct::Ask);
    assert!(a.plan.is_none() && a.plan_behind.is_some());
    std::fs::create_dir_all(colliding.parent().unwrap()).unwrap();
    std::fs::write(&colliding, "unrelated note").unwrap();
    a.ai.panel = None;
    a.split_panel_closed();
    finish_split_preview(&mut a);
    let renamed = colliding.with_file_name("asakusa 2.md");
    assert_eq!(a.plan.as_ref().unwrap().targets[0].path, renamed);
    a.plan_write();
    finish_recovery(&mut a);
    assert_eq!(read(&colliding), "unrelated note");
    assert!(renamed.is_file());
}

#[test]
fn split_activates_the_verified_bytes_even_if_the_path_changes_before_delivery() {
    let (mut a, library, _, _) = planned("split-open-after-worker-load");
    a.split_background_in_test = true;
    a.plan_write();
    let work = a.split_job.take().unwrap().wait().unwrap();
    let super::plan_write::SplitWork::Written(written) = work else {
        panic!("expected the completed Split");
    };
    let (result, revision) = *written;
    let first = library.join("Trip/Tokyo/asakusa.md");
    let approved = read(&first);
    std::fs::rename(&first, first.with_extension("previous")).unwrap();
    std::fs::write(&first, "unrelated replacement").unwrap();

    a.split_written(result, revision, true);
    let active = a.docs.active_doc().unwrap();
    assert_eq!(active.path.as_ref(), Some(&first));
    let buffer = &active
        .ready()
        .expect("the checked load is ready at activation")
        .buffer;
    let mut text = String::new();
    buffer.text(0..buffer.len_bytes(), &mut text);
    assert_eq!(text, approved);
    assert_eq!(read(&first), "unrelated replacement");
}

#[test]
fn split_undo_names_the_only_removal_and_keeps_a_dirty_group() {
    let (mut a, library, _, _) = planned("split-undo-created-group");
    super::plan_write::REFUSE_LINKS.set(true);
    a.plan_write();
    super::plan_write::REFUSE_LINKS.set(false);
    let saved = mdedit_core::runs::list(&library).pop().unwrap();
    let group = saved.record.group.file.clone();
    for note in &saved.record.notes {
        if note.path.is_file() {
            std::fs::remove_file(&note.path).unwrap();
        }
    }
    assert_eq!(
        mdedit_core::runs::prepare(&saved.record, &library)
            .group_file
            .as_ref(),
        Some(&group)
    );
    a.run_undo_ask(saved.path.clone());
    let words = &a.ui.runs.undo.as_ref().unwrap().1;
    assert!(
        words.contains("Permanently removes the group file") && words.contains("Trip.md"),
        "{words}"
    );
    assert!(!words.contains("Nothing of this run"), "{words}");

    let tab = open_now(&mut a, &group);
    a.docs
        .edit_in(tab, crate::docs::EditOp::Insert("unsaved"), None);
    assert!(a.docs.tabs[tab].has_changes());
    a.split_background_in_test = true;
    assert!(!a.run_undo(saved.path));
    assert!(a.split_job.is_some());
    finish_recovery(&mut a);
    assert!(group.is_file());
    let report = a.ui.results.replace.outcome.as_ref().unwrap();
    assert!(report.title.contains("not saved"), "{}", report.title);
}

#[test]
fn a_failed_parent_flush_is_retried_when_another_file_prevents_rollback() {
    let (mut a, library, _, dir) = planned("split-retry-retained-root");
    let parent = dir.canonicalize().unwrap();
    let root = library.clone();
    let expected = parent.clone();
    super::split_write::SYNC_DIRECTORY.set(Some(Box::new(move |path| {
        if path == expected && !root.join("keep.txt").exists() {
            std::fs::write(root.join("keep.txt"), "kept").unwrap();
        }
    })));
    super::split_write::SYNC_DIRECTORY_ERROR.set(Some(parent));
    a.plan_write();
    super::split_write::SYNC_DIRECTORY.take();
    assert!(library.join("keep.txt").is_file());
    assert!(toast(&a).contains("The folder was kept"));
    a.plan_write();
    assert!(!library.join("Trip.md").exists());
    assert!(toast(&a).contains("directory sync failure"));
    super::split_write::SYNC_DIRECTORY_ERROR.take();
    a.plan_write();
    assert!(library.join("Trip/Tokyo/asakusa.md").is_file());
    assert_eq!(read(&library.join("keep.txt")), "kept");
}

#[test]
fn a_new_undo_check_can_finish_while_a_dismissed_worker_is_stuck() {
    let (mut a, library, _, _) = planned("split-undo-stuck-worker");
    a.plan_write();
    let saved = mdedit_core::runs::list(&library).pop().unwrap();
    let (started, ready) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let blocker = a
        .undo_check_worker
        .start(
            "blocked-test",
            || {},
            move |_| {
                started.send(()).unwrap();
                let _ = held.recv_timeout(std::time::Duration::from_secs(12));
            },
        )
        .unwrap();
    ready
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap();
    a.split_background_in_test = true;
    a.run_undo_ask(saved.path.clone());
    press(&mut a, KeyName::Escape);
    a.run_undo_ask(saved.path);
    finish_recovery(&mut a);
    assert!(a.ui.runs.asked.is_some());
    release.send(()).unwrap();
    drop(blocker);
}

#[test]
fn undo_check_is_discarded_when_runs_selection_changes_or_results_close() {
    let (mut a, library, _, _) = planned("undo-check-context");
    a.plan_write();
    let saved = mdedit_core::runs::list(&library).pop().unwrap();
    a.open_runs();
    a.ui.runs.list.push(saved.clone());
    a.split_background_in_test = true;
    a.run_undo_ask(saved.path.clone());
    a.select_run(1);
    a.woken(Wake::UndoChecked);
    assert!(a.undo_check.is_none() && a.ui.runs.asked.is_none());
    a.close_dialog();
    a.ui.results.open = true;
    a.run_undo_ask(saved.path);
    a.command(C::CloseResults);
    a.woken(Wake::UndoChecked);
    assert!(a.undo_check.is_none() && a.ui.runs.asked.is_none());
}

#[test]
fn finish_returns_the_checked_marker_and_clear_rechecks_it_on_the_writer() {
    let (mut a, library, _, _) = planned("split-finish-marker-worker");
    super::plan_write::REFUSE_LINKS.set(true);
    a.plan_write();
    super::plan_write::REFUSE_LINKS.set(false);
    let saved = mdedit_core::runs::list(&library).pop().unwrap();
    let marker = saved.path.with_extension("undo-intent");
    std::fs::write(&marker, "interrupted").unwrap();
    a.split_background_in_test = true;
    a.run_finish(saved.path);
    // Finish has checked the marker but the window has not taken the result.
    let work = a.split_job.take().unwrap().wait().unwrap();
    let super::plan_write::SplitWork::Finished(finished) = work else {
        panic!("expected Finish");
    };
    std::fs::write(&marker, "newer recovery").unwrap();
    a.run_finished(*finished, true);
    assert!(a.ui.runs.recovery.is_some());
    a.compose();
    press(&mut a, KeyName::Enter);
    assert!(a.split_job.is_some());
    finish_recovery(&mut a);
    assert_eq!(read(&marker), "newer recovery");
    assert!(toast(&a).contains("record changed"));
}

fn runs_fixture(tag: &str) -> (App, PathBuf, PathBuf) {
    let (mut a, library, _, _) = planned(tag);
    press(&mut a, KeyName::Enter);
    a.open_runs();
    let run = a.ui.runs.list.first().unwrap().path.clone();
    (a, library, run)
}

#[test]
fn r11_runs_reopening_removes_the_previous_library_rows_immediately() {
    let (mut a, library, run) = runs_fixture("runs-reopen-no-old-rows");
    let other = library.with_file_name("other");
    std::fs::create_dir(&other).unwrap();
    a.set_library_dir(&other.to_string_lossy());
    a.split_background_in_test = true;
    a.open_runs();
    assert!(a.ui.runs.list.is_empty(), "old rows are actionable");
    a.run_show(&run);
    assert_eq!(
        a.workflow_reads.len(),
        1,
        "Show must not replace the list read"
    );
}

#[test]
fn r11_show_rejects_delivery_from_an_older_list_generation() {
    let (mut a, _, run) = runs_fixture("runs-show-generation");
    a.split_background_in_test = true;
    a.run_show(&run);
    let (_, show) = a.workflow_reads.pop().expect("the Show worker");
    let deliver = show.wait().unwrap();
    a.split_background_in_test = false;
    a.open_runs();
    let tabs = a.docs.tabs.len();
    deliver(&mut a);
    assert_eq!(a.docs.tabs.len(), tabs);
    assert!(
        a.ui.dialog
            .as_ref()
            .is_some_and(|dialog| dialog.kind == DialogKind::Runs)
    );
}

#[test]
fn r11_show_refuses_a_changed_record_even_with_the_same_row_and_root() {
    let (mut a, library, run) = runs_fixture("runs-show-record");
    let other = library.join("different.md");
    std::fs::write(&other, "# Different\n").unwrap();
    let mut record = a.ui.runs.list[0].record.clone();
    record.notes[0].path = other.clone();
    std::fs::write(&run, record.to_json(&library)).unwrap();
    a.run_show(&run);
    assert!(toast(&a).contains("record changed"), "{}", toast(&a));
    assert!(
        a.docs
            .tabs
            .iter()
            .all(|tab| tab.path.as_ref() != Some(&other))
    );
}

#[test]
fn r11_another_worker_retries_the_failed_parent_flush() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("Library");
    let parent = outer.path().canonicalize().unwrap();
    let first = root.clone();
    let fail_at = parent.clone();
    assert!(
        std::thread::spawn(move || {
            let arrival = first.clone();
            let expected = fail_at.clone();
            super::split_write::SYNC_DIRECTORY.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move |dir| {
                    if dir == expected {
                        std::fs::write(arrival.join("other.md"), "another writer").unwrap();
                    }
                }));
            });
            super::split_write::SYNC_DIRECTORY_ERROR.with(|slot| slot.replace(Some(fail_at)));
            super::plan_write::make_split_library(&first).is_err()
        })
        .join()
        .unwrap()
    );
    assert_eq!(read(&root.join("other.md")), "another writer");
    let again = root.clone();
    assert!(
        std::thread::spawn(move || {
            super::split_write::SYNC_DIRECTORY_ERROR.with(|slot| slot.replace(Some(parent)));
            super::plan_write::make_split_library(&again)
        })
        .join()
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("test directory sync failure")
    );
    super::plan_write::make_split_library(&root).unwrap();
    assert_eq!(read(&root.join("other.md")), "another writer");
}

#[test]
fn r13_split_rechecks_after_the_settings_round_trip() {
    let (mut a, _, _, _) = planned("split-settings-resume");
    a.split_background_in_test = true;
    a.check_split_preview(super::plan::Relink::KeepTicks);
    assert!(a.split_preview.is_some());
    a.open_settings();
    finish_split_preview(&mut a);
    a.close_settings();
    assert!(
        a.split_preview.is_some(),
        "the invalidated check must restart"
    );
    finish_split_preview(&mut a);
    assert!(
        !a.plan
            .as_ref()
            .unwrap()
            .blocked
            .as_deref()
            .unwrap_or("")
            .contains("Checking")
    );
}

#[test]
fn r13_split_retires_its_written_plan_after_newer_navigation() {
    let (mut a, library, source, dir) = planned("split-stale-write");
    a.split_background_in_test = true;
    a.check_split_preview(super::plan::Relink::KeepTicks);
    finish_split_preview(&mut a);
    a.plan_write();
    assert!(a.split_job.is_some());
    let newer = dir.join("newer.md");
    std::fs::write(&newer, "another tab").unwrap();
    open_now(&mut a, &newer);
    let until = Instant::now() + Duration::from_secs(5);
    while a.split_job.is_some() {
        assert!(Instant::now() < until);
        a.split_take_written();
        std::thread::yield_now();
    }
    assert!(library.join("Trip.md").is_file());
    assert!(source.is_file());
    assert!(a.plan.is_none(), "the previous plan cannot stay at Writing");
    assert!(a.ui.results.replace.outcome.is_none());
}

#[test]
fn r13_show_refuses_a_selection_that_went_away_and_back() {
    let (mut a, _, run) = runs_fixture("runs-selection-aba");
    a.ui.runs.list.push(a.ui.runs.list[0].clone());
    a.split_background_in_test = true;
    a.run_show(&run);
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    a.select_run(1);
    a.select_run(0);
    let tabs = a.docs.tabs.len();
    deliver(&mut a);
    assert_eq!(a.docs.tabs.len(), tabs);
    assert!(
        a.ui.dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::Runs)
    );
}

#[test]
fn r13_split_prompt_read_cannot_undo_a_saved_prompt_update() {
    use mdedit_core::ai::{PromptKind, parse_prompts};
    let (mut a, _, _, _) = planned("split-old-prompt-read");
    let path = a.ai_prompts_path().unwrap();
    super::ai_events::save_workflow_prompt(&path, "Old split instruction", PromptKind::Split)
        .unwrap();
    a.split_background_in_test = true;
    a.split_open_panel();
    let (_, scan) = a.workflow_reads.pop().unwrap();
    let deliver = scan.wait().unwrap();
    let mut newer = parse_prompts("## New split instruction\nNew instruction\n");
    newer[0].kind = PromptKind::Split;
    a.prompt_save_completed(Some(newer));
    deliver(&mut a);
    assert_eq!(a.docs.ai_split_prompts[0].instruction, "New instruction");
}

#[test]
fn r13_split_refusal_refreshes_the_cache_for_its_retained_group() {
    let (mut a, library, _, _) = planned("split-stale-refusal-created-group");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join(mdedit_core::runs::RUNS_DIR), "occupied").unwrap();
    a.split_background_in_test = true;
    a.check_split_preview(super::plan::Relink::KeepTicks);
    finish_split_preview(&mut a);
    let revision = a.library_read_revision;
    a.plan_write();
    assert!(a.split_job.is_some());
    let until = Instant::now() + Duration::from_secs(5);
    while a.split_job.is_some() {
        assert!(Instant::now() < until);
        a.split_take_written();
        std::thread::yield_now();
    }
    assert!(library.join("Trip.md").is_file());
    assert!(toast(&a).contains("group file was kept"));
    assert_ne!(a.library_read_revision, revision);
}
