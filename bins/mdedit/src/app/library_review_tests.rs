//! The fixes from the outside review of #53 (the library's sorts, ages, opens and manual drags):
//! each test drives the input that showed the fault, against a library folder on disk.

use super::files_tests::type_text;
use super::library_order_tests::{Two, labels, row_of};
use super::library_write_tests::{press, right_click_at};
use super::*;
use crate::keys::KeyName;
use crate::ui::{Act, Hit, LibAct, PopupKind};
use mdshared_app::library::order::Sort;

// ---- F22: a right-click while a name is typed -------------------------------------------------

#[test]
fn a_right_click_during_a_rename_opens_the_menu_of_the_row_clicked() {
    let (mut a, _l) = Two::new("rv-f22");
    a.act(Act::LibrarySort(Sort::Name));
    assert_eq!(
        labels(&a),
        [
            "Personal", "apple", "Banana", "Cherry", "Money", "Taxes", "Work", "Plan"
        ]
    );
    // "apple" renamed to "zebra": in the sort by name it goes below Cherry.
    a.act(Act::Library(LibAct::Rename, row_of(&a, "apple")));
    assert!(a.ui.library.edit.is_some());
    type_text(&mut a, "zebra");
    a.compose();
    let cherry = row_of(&a, "Cherry");
    let r = a.hit_rect(Hit::LibraryRow(cherry)).expect("Cherry's row");
    right_click_at(&mut a, r.cx(), r.cy());
    assert!(a.ui.library.edit.is_none(), "the name was used");
    assert_eq!(row_of(&a, "zebra"), cherry, "the renamed note took the row");
    let Some(PopupKind::LibraryRow(at)) = a.ui.popup_kind() else {
        panic!("a row's menu is open: {:?}", a.ui.popup_kind());
    };
    assert_eq!(
        a.ui.library.rows[at].label, "Cherry",
        "the menu is Cherry's, the row clicked"
    );
    press(&mut a, KeyName::Escape);
}

// ---- F21: the demonstration library's folder --------------------------------------------------

#[test]
fn the_library_demonstration_keeps_to_a_folder_of_its_own_and_says_when_it_cannot() {
    let base = super::files_tests::scratch("rv-f21");
    // Another shots run's folder, by the name the demonstration once swept.
    let other = base.join("mdedit-library-demo-4242");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("work.md"), "# Work\n").unwrap();
    let mut a = super::files_tests::app();
    assert!(a.library_order_demo_in("sort-name", &base));
    assert!(
        other.join("work.md").is_file(),
        "another run's folder is left"
    );
    let own: Vec<_> = std::fs::read_dir(&base)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| *p != other)
        .collect();
    assert_eq!(own.len(), 1, "one folder of its own: {own:?}");
    assert!(own[0].join("work.md").is_file());
    super::library_order_demo::remove_made();
    assert!(!own[0].exists(), "its own folder goes with the shot");
    assert!(other.is_dir());
    // A temporary folder it cannot write in: said, not shown as an empty pane.
    let file = base.join("not-a-folder");
    std::fs::write(&file, "x").unwrap();
    let mut b = super::files_tests::app();
    assert!(b.library_order_demo_in("sort-name", &file));
    assert!(
        super::library_write_tests::toast(&b).contains("could not be made"),
        "{}",
        super::library_write_tests::toast(&b)
    );
    super::library_order_demo::DEMO_FAILED.store(false, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&base);
}

// ---- F1: a library file written by another program meanwhile ---------------------------------

#[test]
fn a_library_file_changed_between_its_read_and_its_write_is_not_written_over() {
    let (mut a, l) = Two::new("rv-f1");
    // Another program adds a line to the file while the rename is being made.
    let file = l.personal.clone();
    super::library_write::between::set(move || {
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str("\n- [Elsewhere](elsewhere.md)\n");
        std::fs::write(&file, text).unwrap();
    });
    a.act(Act::Library(LibAct::Rename, row_of(&a, "Banana")));
    type_text(&mut a, "Mango");
    press(&mut a, KeyName::Enter);
    let text = super::library_write_tests::read(&l.personal);
    assert!(
        text.contains("[Elsewhere]"),
        "the other write is kept: {text}"
    );
    assert!(text.contains("[Banana]"), "and the rename not made: {text}");
    assert!(
        super::library_write_tests::toast(&a).contains("another program"),
        "{}",
        super::library_write_tests::toast(&a)
    );
}

// ---- F9: a press that has not moved yet is let go of as a moving one is ----------------------

/// Presses the middle of row `label`, without moving: the press waits to become a drag.
fn press_row(a: &mut App, label: &str) {
    a.compose();
    let r = a
        .hit_rect(Hit::LibraryRow(row_of(a, label)))
        .expect("the row");
    a.pointer_moved(r.cx(), r.cy());
    a.left_press();
    assert!(
        matches!(
            a.ui.drag,
            Some(crate::ui::Drag::LibraryNote { moving: false, .. })
        ),
        "a press waiting to move"
    );
}

#[test]
fn a_press_not_yet_moved_is_let_go_of_by_escape_a_pane_switch_the_palette_a_resize_and_a_new_folder()
 {
    use crate::commands::CommandId as C;
    use winit::dpi::PhysicalSize;
    use winit::event::WindowEvent;
    // Each way is tried, and those that kept the press are named together.
    let mut kept = Vec::new();
    for (n, what) in ["escape", "files", "palette", "resize", "folder"]
        .into_iter()
        .enumerate()
    {
        let (mut a, l) = Two::new(&format!("rv-f9-{n}"));
        let before = super::library_write_tests::read(&l.personal);
        a.compose();
        let money = a
            .hit_rect(Hit::LibraryRow(row_of(&a, "Money")))
            .expect("Money");
        press_row(&mut a, "Banana");
        match what {
            "escape" => press(&mut a, KeyName::Escape),
            "files" => a.command(C::ToggleFiles),
            "palette" => {
                // Opened and shut again by its keys while the button is down, a pass of the
                // loop between; not by Escape, which lets go of the press on its own.
                a.command(C::CommandPalette);
                assert!(a.palette_open(), "the palette opened by its keys");
                a.library_tick(std::time::Instant::now());
                a.command(C::CommandPalette);
                assert!(!a.palette_open(), "the palette shut by its keys");
            }
            "resize" => {
                a.on_window_event(WindowEvent::Resized(PhysicalSize::new(1100, 760)));
            }
            _ => {
                let other = l.dir.join("other-library");
                std::fs::create_dir_all(&other).unwrap();
                a.set_library_dir(&other.to_string_lossy());
                a.set_library_dir("");
                a.library_tick(std::time::Instant::now());
            }
        }
        // The pointer carried well past the 4 px to another heading, and let go.
        a.pointer_moved(money.cx(), money.cy());
        a.left_release();
        let opened = a.docs.active_doc().and_then(|d| d.path.clone());
        if a.ui.drag.is_some()
            || super::library_write_tests::read(&l.personal) != before
            || opened.is_some()
        {
            kept.push(what);
        }
    }
    assert!(kept.is_empty(), "the press was kept through: {kept:?}");
}

// ---- F4: what lands while a note is held ------------------------------------------------------

/// Waits for the library's read on its thread to be done, without taking it.
fn read_done(a: &App) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while a.library_job.as_ref().is_some_and(|j| j.running()) {
        assert!(std::time::Instant::now() < end, "the read did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn a_read_that_lands_while_a_note_is_held_waits_for_the_release() {
    let (mut a, l) = Two::new("rv-f4-read");
    // Another program adds a note at the top of Personal, and the folder watch reads it.
    let text = super::library_write_tests::read(&l.personal).replace(
        "# Personal\n\n",
        &format!(
            "# Personal\n\n- [Avocado]({})\n",
            super::library_write_tests::slash(&l.note["plan"])
        ),
    );
    std::fs::write(&l.personal, text).unwrap();
    a.library_tick(std::time::Instant::now() + crate::library_pane::RECHECK);
    assert!(a.library_job.is_some(), "a read is under way");
    // Cherry pressed, then carried, while the read finishes and its wake comes in.
    let shown = labels(&a);
    for moving in [false, true] {
        press_row(&mut a, "Cherry");
        if moving {
            a.compose();
            let money = a.hit_rect(Hit::LibraryRow(row_of(&a, "Money"))).unwrap();
            a.pointer_moved(money.cx(), money.cy());
            assert!(matches!(
                a.ui.drag,
                Some(crate::ui::Drag::LibraryNote { moving: true, .. })
            ));
        }
        read_done(&a);
        a.woken(Wake::Library);
        a.library_tick(std::time::Instant::now());
        assert_eq!(labels(&a), shown, "the rows wait while it is held");
        if moving {
            assert_eq!(
                a.ui.library.drop,
                Some(row_of(&a, "Money")),
                "the heading under the pointer is still the one marked"
            );
        }
        a.end_held();
        a.left_release();
    }
    // Let go: the next pass takes the read.
    a.library_tick(std::time::Instant::now());
    assert_eq!(labels(&a)[3], "Avocado", "{:?}", labels(&a));
}

#[test]
fn the_cursor_on_the_second_listing_of_a_file_stays_on_it_through_a_new_read() {
    let (mut a, l) = Two::new("rv-f4-twice");
    // Banana listed twice under Personal, under two titles.
    let text = super::library_write_tests::read(&l.personal).replace(
        "- [Cherry]",
        &format!(
            "- [Banana again]({})\n- [Cherry]",
            super::library_write_tests::slash(&l.note["banana"])
        ),
    );
    std::fs::write(&l.personal, &text).unwrap();
    a.library_changed();
    super::library_order_tests::settle(&mut a);
    let again = row_of(&a, "Banana again");
    a.library_focus();
    a.ui.library.set_cur(again);
    // A save in another program: the library is read again and the rows made anew.
    std::fs::write(&l.personal, format!("{text}\n")).unwrap();
    super::library_order_tests::tick_and_wait(&mut a);
    assert_eq!(
        a.ui.library.cur.map(|c| a.ui.library.rows[c].label.clone()),
        Some("Banana again".to_string()),
        "the cursor stays on the listing it was on"
    );
    // Delete takes out that line, not the first listing of the file.
    press(&mut a, KeyName::Delete);
    let now = super::library_write_tests::read(&l.personal);
    assert!(now.contains("[Banana]("), "{now}");
    assert!(!now.contains("[Banana again]"), "{now}");
}

// ---- F2: the note a drop is above, changed meanwhile ------------------------------------------

#[test]
fn a_drop_above_a_note_whose_line_another_program_changed_writes_nothing() {
    use super::library_order_tests::{hold_at, top_of};
    use super::library_write_tests::{read, slash};
    // Within one file: Banana and apple swap places while Cherry is held above Banana.
    let (mut a, l) = Two::new("rv-f2-same");
    a.compose();
    let (x, y) = top_of(&a, row_of(&a, "Banana"));
    hold_at(&mut a, "Cherry", x, y);
    assert_eq!(a.ui.library.gap, Some(row_of(&a, "Banana")));
    let swapped = read(&l.personal).replace(
        &format!(
            "- [Banana]({})\n- [apple]({})",
            slash(&l.note["banana"]),
            slash(&l.note["apple"])
        ),
        &format!(
            "- [apple]({})\n- [Banana]({})",
            slash(&l.note["apple"]),
            slash(&l.note["banana"])
        ),
    );
    std::fs::write(&l.personal, &swapped).unwrap();
    a.left_release();
    assert_eq!(
        read(&l.personal),
        swapped,
        "nothing written over the change"
    );
    assert!(
        super::library_write_tests::toast(&a).contains("has changed"),
        "{}",
        super::library_write_tests::toast(&a)
    );
    // Into another file: a note written above Plan while apple is held above it.
    let (mut a, l) = Two::new("rv-f2-cross");
    a.compose();
    let (x, y) = top_of(&a, row_of(&a, "Plan"));
    hold_at(&mut a, "apple", x, y);
    assert_eq!(a.ui.library.gap, Some(row_of(&a, "Plan")));
    let work = format!(
        "# Work\n\n- [Other]({})\n- [Plan]({})\n",
        slash(&l.note["taxes"]),
        slash(&l.note["plan"])
    );
    std::fs::write(&l.work, &work).unwrap();
    let personal = read(&l.personal);
    a.left_release();
    assert_eq!(read(&l.work), work, "nothing written above Other");
    assert_eq!(read(&l.personal), personal, "apple stays where it was");
}

// ---- F3: a group dragged while another window chose a sort ------------------------------------

#[test]
fn a_group_dropped_after_another_window_chose_a_sort_keeps_that_sort() {
    use super::library_order_tests::{hold_at, top_of};
    use mdshared_app::library::order::FILE;
    let (mut a, l) = Two::new("rv-f3");
    a.compose();
    let (x, y) = top_of(&a, 0);
    hold_at(&mut a, "Personal", x, y);
    assert_eq!(a.ui.library.gap, Some(0));
    // Another window, or mdview, chooses the sort by name meanwhile.
    std::fs::write(l.lib.join(FILE), "[library]\nsort=name\n").unwrap();
    a.left_release();
    let kept = super::library_write_tests::read(&l.lib.join(FILE));
    assert!(kept.contains("sort=name"), "its sort is kept: {kept}");
    assert_eq!(a.docs.library_order.sort, Sort::Name);
    assert_eq!(labels(&a)[..2], ["Personal", "apple"], "{:?}", labels(&a));
}

// ---- F27: a sort that could not be kept -------------------------------------------------------

#[test]
fn a_sort_that_cannot_be_written_is_not_ticked_and_is_tried_again() {
    use mdshared_app::library::order::FILE;
    let (mut a, l) = Two::new("rv-f27");
    // Nothing can be written by that name: a folder holds it.
    std::fs::create_dir_all(l.lib.join(FILE)).unwrap();
    for _ in 0..2 {
        a.docs.clear_toast();
        a.act(Act::LibrarySort(Sort::Name));
        assert_eq!(a.docs.library_order.sort, Sort::Manual, "not taken");
        assert!(
            !super::library_write_tests::toast(&a).is_empty(),
            "said, each time it is chosen"
        );
        assert_eq!(labels(&a)[0], "Work", "the rows in the sort the folder has");
    }
}

// ---- F18: a write that would take a group file past the reader's size -------------------------

#[test]
fn a_move_that_would_take_a_group_file_past_what_the_reader_reads_is_refused() {
    use super::library_order_tests::hold_at;
    use super::library_write_tests::read;
    let (mut a, l) = Two::new("rv-f18");
    // Personal is filled with prose to just under the reader's limit.
    let mut text = read(&l.personal);
    let room = mdshared_app::library::MAX_FILE_BYTES - 10 - text.len();
    text.push('\n');
    for _ in 0..room / 64 {
        text.push_str(&"x".repeat(63));
        text.push('\n');
    }
    std::fs::write(&l.personal, &text).unwrap();
    a.library_changed();
    super::library_order_tests::settle(&mut a);
    assert!(
        labels(&a).contains(&"Banana".to_string()),
        "read: {:?}",
        labels(&a)
    );
    let work = read(&l.work);
    a.compose();
    let personal = a.hit_rect(Hit::LibraryRow(row_of(&a, "Personal"))).unwrap();
    hold_at(&mut a, "Plan", personal.cx(), personal.cy());
    assert_eq!(a.ui.library.drop, Some(row_of(&a, "Personal")));
    a.left_release();
    assert_eq!(read(&l.personal), text, "Personal not written");
    assert_eq!(read(&l.work), work, "Plan still in Work");
    assert!(
        labels(&a).contains(&"Banana".to_string()),
        "{:?}",
        labels(&a)
    );
    assert!(
        super::library_write_tests::toast(&a).contains("larger than"),
        "{}",
        super::library_write_tests::toast(&a)
    );
}

// ---- F7: the pane's foot rows take no drop ----------------------------------------------------

#[test]
fn a_note_held_over_the_panes_foot_row_marks_nothing() {
    use super::library_order_tests::hold_at;
    let (mut a, l) = Two::new("rv-f7");
    // More group files than the reader takes: the foot row counts those left out, over the
    // rows' bottom.
    for n in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(l.lib.join(format!("g{n:04}.md")), format!("# G{n:04}\n")).unwrap();
    }
    a.library_changed();
    super::library_order_tests::settle(&mut a);
    assert!(a.docs.library.omitted > 0);
    a.compose();
    let list = a.ui.library.painted.expect("painted");
    let pane = crate::library_pane::list(a.areas.files.unwrap());
    assert!(list.bottom() < pane.bottom(), "a foot row under the list");
    let (x, y) = (list.cx(), (list.bottom() + pane.bottom()) / 2.0);
    hold_at(&mut a, "Banana", x, y);
    assert_eq!(
        (a.ui.library.drop, a.ui.library.gap),
        (None, None),
        "nothing marked under the foot row"
    );
    let before = super::library_write_tests::read(&l.personal);
    a.left_release();
    assert_eq!(super::library_write_tests::read(&l.personal), before);
}

// ---- F10: a read of the times from before an open or a save -----------------------------------

#[test]
fn an_open_made_while_the_times_were_read_is_not_lost_to_them() {
    use std::time::Instant;
    let (mut a, l) = Two::new("rv-f10");
    a.act(Act::LibrarySort(Sort::Opened));
    super::library_order_tests::settle(&mut a);
    // A read of the library and its times on the worker (a group file saved elsewhere), done
    // before Cherry is opened, its result taken after.
    std::fs::write(
        &l.work,
        format!("{}\n", super::library_write_tests::read(&l.work)),
    )
    .unwrap();
    a.library_tick(Instant::now() + crate::library_pane::RECHECK);
    read_done(&a);
    a.library_row(row_of(&a, "Cherry"));
    a.woken(Wake::Library);
    let opened = |a: &App| {
        a.docs
            .library_times
            .get(&l.note["cherry"])
            .and_then(|t| t.opened)
    };
    assert!(opened(&a).is_some(), "the open is still known");
    // And the times read on their own thread, the same way.
    a.library_changed();
    let end = Instant::now() + std::time::Duration::from_secs(10);
    while a.library_times_job.as_ref().is_some_and(|j| j.running()) {
        assert!(Instant::now() < end);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    a.library_row(row_of(&a, "Banana"));
    a.woken(Wake::Library);
    assert!(
        a.docs
            .library_times
            .get(&l.note["banana"])
            .and_then(|t| t.opened)
            .is_some(),
        "the open is still known"
    );
    a.library_tick(Instant::now());
    assert_eq!(labels(&a)[..2], ["Personal", "Banana"], "{:?}", labels(&a));
    a.library_opens_drain();
}

// ---- F11: two opens close together -----------------------------------------------------------

#[test]
fn opens_close_together_are_all_written_in_the_log() {
    use mdshared_app::library::times::OPENED_FILE;
    let (mut a, l) = Two::new("rv-f11");
    for _ in 0..3 {
        for name in ["Plan", "Banana", "apple", "Cherry", "Taxes"] {
            a.library_row(row_of(&a, name));
        }
    }
    a.library_opens_drain();
    assert_eq!(a.library_opens.take_failure(), None, "the writer succeeded");
    let log = super::library_write_tests::read(&l.lib.join(OPENED_FILE));
    for name in ["plan", "banana", "apple", "cherry", "taxes"] {
        assert!(log.contains(&format!("{name}.md")), "{name}: {log}");
    }
}

// ---- F12: a note opened before the library was first read ------------------------------------

#[test]
fn a_listed_note_opened_before_the_library_is_read_is_written_when_it_is() {
    use mdshared_app::library::times::OPENED_FILE;
    let (a, l) = Two::new("rv-f12");
    let log = l.lib.join(OPENED_FILE);
    // Another window on the same settings, its pane hidden: nothing of the library read yet.
    let mut b = super::files_tests::app();
    b.session_path = a.session_path.clone();
    assert!(b.docs.library.groups.is_empty());
    b.open(&l.note["cherry"]);
    let other = l.dir.join("other.md");
    std::fs::write(&other, "x\n").unwrap();
    b.open(&other);
    assert!(b.docs.library.groups.is_empty(), "nothing read for it");
    // The pane shown: the library read, and the open written.
    b.command(crate::commands::CommandId::ToggleLibraryPane);
    b.library_opens_drain();
    let text = super::library_write_tests::read(&log);
    assert!(text.contains("cherry.md"), "{text}");
    assert!(!text.contains("other.md"), "only what it lists: {text}");
    // A window that never reads the library writes it at its close.
    std::fs::remove_file(&log).unwrap();
    let mut c = super::files_tests::app();
    c.session_path = a.session_path.clone();
    c.open(&l.note["taxes"]);
    c.library_opens_drain();
    let text = super::library_write_tests::read(&log);
    assert!(text.contains("taxes.md"), "{text}");
}

#[test]
fn review63_a_refused_open_log_write_is_said_before_the_window_closes() {
    let (a, l) = Two::new("review63-open-log-on-close");
    let log = l.lib.join(mdshared_app::library::times::OPENED_FILE);
    std::fs::write(&log, "not the library's log\n").unwrap();
    let mut b = super::files_tests::app();
    b.session_path = a.session_path.clone();
    b.open(&l.note["taxes"]);
    assert!(b.docs.library.groups.is_empty());
    assert!(!b.library_opens.unlisted.is_empty());
    b.on_window_event(winit::event::WindowEvent::CloseRequested);
    let said = super::library_write_tests::toast(&b);
    assert!(
        said.contains("The last note opens could not be kept"),
        "{said}"
    );
    assert!(!b.exit, "the user can see the error");
    assert_eq!(
        super::library_write_tests::read(&log),
        "not the library's log\n"
    );
    b.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(b.exit, "the problem has already been reported");
}

#[test]
fn closing_the_editor_bounds_its_opens_log_wait_to_two_seconds() {
    let mut a = super::files_tests::app();
    let done = a.library_opens.hold_shutdown();
    // Keep the writer blocked beyond the product deadline, even if the close path regresses
    // to the much longer watchdog used by tests that need to read the completed log.
    let (stop, watchdog) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        let _ = watchdog.recv_timeout(std::time::Duration::from_secs(5));
        drop(done);
    });
    let start = Instant::now();
    a.on_window_event(winit::event::WindowEvent::CloseRequested);
    let elapsed = start.elapsed();
    let _ = stop.send(());
    worker.join().unwrap();
    assert!(a.exit);
    assert!(
        (std::time::Duration::from_secs(2)..std::time::Duration::from_secs(4)).contains(&elapsed),
        "{elapsed:?}"
    );
}

#[test]
fn review63_second_exit_veto_restores_the_discarded_tabs_unsaved_prompt() {
    let (a, l) = Two::new("review63-second-discard-after-veto");
    let log = l.lib.join(mdshared_app::library::times::OPENED_FILE);
    std::fs::write(&log, "not the library's log\n").unwrap();
    let mut b = super::files_tests::app();
    b.session_path = a.session_path.clone();
    b.save = false; // Window cannot keep a session, so it asks before discarding.
    let note = &l.note["taxes"];
    super::files_tests::open_now(&mut b, note);
    b.library_opened(note);
    assert!(b.edit(EditOp::Insert("Unsaved text")));
    let tab = b.docs.active_doc().unwrap().id;

    b.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert_eq!(b.ui.dialog.as_ref().unwrap().kind, DialogKind::Unsaved);
    b.answer(1);
    assert!(!b.exit);
    assert!(
        super::library_write_tests::toast(&b).contains("The last note opens could not be kept")
    );

    b.command(crate::commands::CommandId::CloseTab);
    assert_eq!(
        b.ui.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::Unsaved)
    );
    assert_eq!(b.docs.active_doc().unwrap().id, tab);
    assert!(b.docs.active_doc().unwrap().modified());
}

// ---- F13: the log written by another window, a note changed elsewhere -------------------------

#[test]
fn the_times_are_read_again_when_another_window_writes_the_log_and_when_the_window_comes_back() {
    use std::time::{Instant, SystemTime};
    let (mut a, l) = Two::new("rv-f13");
    a.act(Act::LibrarySort(Sort::Opened));
    super::library_order_tests::settle(&mut a);
    assert_eq!(labels(&a)[0], "Work");
    // mdview, or another window, opens Cherry.
    mdshared_app::library::times::record_open(&l.lib, &l.note["cherry"], SystemTime::now())
        .unwrap();
    a.library_tick(Instant::now() + crate::library_pane::RECHECK);
    super::library_order_tests::settle(&mut a);
    assert_eq!(labels(&a)[..2], ["Personal", "Cherry"], "{:?}", labels(&a));
    // Plan changed in another program while the window was behind.
    l.changed_ago("plan", 3 * 86_400);
    a.on_window_event(winit::event::WindowEvent::Focused(true));
    super::library_order_tests::settle(&mut a);
    let row = &a.ui.library.rows[row_of(&a, "Plan")];
    assert_eq!(
        crate::library_pane::row_side(row, &a.docs.library_times, SystemTime::now()).as_deref(),
        Some("3 d")
    );
}

// ---- F24: two notes of one title that swap places ---------------------------------------------

#[test]
fn two_notes_of_one_title_that_swap_places_are_drawn_again() {
    use super::library_write_tests::{read, slash};
    let (mut a, l) = Two::new("rv-f24");
    // Two notes called Banana in Personal, in two folders.
    let other = l.dir.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let second = other.join("banana.md");
    std::fs::write(&second, "# banana\n").unwrap();
    let one = format!("- [Banana]({})", slash(&l.note["banana"]));
    let two = format!("- [Banana]({})", slash(&second));
    let text = read(&l.personal).replace(&one, &format!("{one}\n{two}"));
    std::fs::write(&l.personal, &text).unwrap();
    a.library_changed();
    super::library_order_tests::settle(&mut a);
    a.compose();
    let files = a.areas.region(Region::Files);
    let before = a.region_sig(Region::Files, files);
    // Another program swaps them; the folder watch reads the file again.
    std::fs::write(
        &l.personal,
        text.replace(&format!("{one}\n{two}"), &format!("{two}\n{one}\n")),
    )
    .unwrap();
    super::library_order_tests::tick_and_wait(&mut a);
    assert_ne!(
        a.region_sig(Region::Files, files),
        before,
        "the pane is painted again: its folders changed rows"
    );
}

// ---- F26: the notes head's buttons on a narrow pane -------------------------------------------

#[test]
fn the_sort_button_lies_over_no_switch_at_any_pane_width() {
    use crate::ui::PaneFace;
    let (mut a, _l) = Two::new("rv-f26");
    let overlap = |p: mdshared_ui::gfx::Rect, q: mdshared_ui::gfx::Rect| {
        p.x < q.right() && q.x < p.right() && p.y < q.bottom() && q.y < p.bottom()
    };
    for w in (crate::ui::PANE_MIN as u32)..=420 {
        a.ui.panes.files_w = w as f32;
        a.compose();
        let pane = a.areas.files.expect("the pane");
        let sort = a.hit_rect(Hit::LibrarySort).expect("the sort button");
        let plus = a.hit_rect(Hit::LibraryAdd).expect("the plus");
        assert!(!overlap(sort, plus), "{w}: sort and plus");
        assert!(
            plus.right() <= pane.right(),
            "{w}: the plus inside the pane"
        );
        for f in PaneFace::ALL {
            let switch = a.hit_rect(Hit::PaneFace(f)).expect("a switch");
            assert!(!overlap(sort, switch), "{w}: the sort over {f:?}");
            assert!(!overlap(plus, switch), "{w}: the plus over {f:?}");
        }
    }
}

// ---- F25: the row a click on the bar remembered, the rows made again meanwhile ----------------

#[test]
fn ai_task_from_the_main_menu_works_on_the_row_remembered_after_the_rows_changed() {
    use super::library_write_tests::{read, slash};
    use crate::commands::CommandId as C;
    let (mut a, l) = Two::new("rv-f25");
    a.size = (1280, 800);
    assert!(a.library_focus(), "the pane takes the keyboard");
    a.ui.library.set_cur(row_of(&a, "Cherry"));
    a.compose();
    let r = a
        .hit_rect(Hit::Bar(crate::ui::BarItem::More))
        .expect("the main menu");
    a.ui.mouse = (r.cx(), r.cy());
    a.left_press();
    a.left_release();
    assert!(a.ui.popup.is_some(), "the main menu is open");
    // While it is open, another program writes a note above Cherry, and the pane reads it.
    let text = read(&l.personal).replace(
        "# Personal\n\n",
        &format!("# Personal\n\n- [Avocado]({})\n", slash(&l.note["plan"])),
    );
    std::fs::write(&l.personal, text).unwrap();
    super::library_order_tests::tick_and_wait(&mut a);
    assert!(a.ui.popup.is_some(), "the menu stays");
    a.choose(Act::Cmd(C::AiTaskFiles), false);
    let s = a.task.as_ref().expect("the task window is open");
    let files: Vec<_> = s.files.iter().map(|f| f.path.clone()).collect();
    assert_eq!(
        files,
        vec![l.note["cherry"].clone()],
        "Cherry's, the row it was on"
    );
}

// ---- F23: the notes list's headers after a sort by time moved the groups ----------------------

#[test]
fn the_notes_lists_headers_follow_its_groups_after_the_times_reorder_them() {
    use super::library_order_tests::region;
    let (mut a, l) = Two::new("rv-f23");
    for (name, days) in [
        ("plan", 9),
        ("banana", 1),
        ("apple", 2),
        ("cherry", 3),
        ("taxes", 4),
    ] {
        l.changed_ago(name, days * 86_400);
    }
    a.library_changed();
    super::library_order_tests::settle(&mut a);
    a.act(Act::LibrarySort(Sort::Changed));
    assert_eq!(labels(&a)[0], "Personal");
    a.library_open();
    // Plan changed in another program; a group file saved, the library and its times read again:
    // Work is the newest group now.
    l.changed_ago("plan", 60);
    std::fs::write(
        &l.work,
        format!("{}\n", super::library_write_tests::read(&l.work)),
    )
    .unwrap();
    super::library_order_tests::tick_and_wait(&mut a);
    assert_eq!(a.docs.library.groups[0].name, "Work");
    // A letter typed and taken back: the list is made again from the library as it is now.
    type_text(&mut a, "a");
    press(&mut a, KeyName::Backspace);
    a.compose();
    let rect = a.palette.open.as_ref().unwrap().palette.rect();
    let shown = region(&mut a, rect);
    // The same list opened afresh on the same library.
    a.close_palette();
    a.library_open();
    a.compose();
    assert_eq!(
        region(&mut a, rect),
        shown,
        "the headers name the groups under them"
    );
}

// ---- F20: a library.ini that is not UTF-8 text, read on the event loop ------------------------

#[test]
fn a_library_ini_that_is_not_text_is_read_once_on_the_event_loop() {
    use mdshared_app::library::order::FILE;
    let (mut a, l) = Two::new("rv-f20");
    let mut bytes = b"[library]\nsort=name\n".to_vec();
    bytes.extend_from_slice(&[0xC3, 0x28, b'\n']);
    std::fs::write(l.lib.join(FILE), &bytes).unwrap();
    // The pane lists the library again on the event loop (the first list, after a write), three
    // times: the quickest of them.
    let mut quickest = std::time::Duration::MAX;
    for _ in 0..3 {
        a.docs.forget_library();
        let t = std::time::Instant::now();
        a.library_rows();
        quickest = quickest.min(t.elapsed());
    }
    assert_eq!(a.docs.library_order.sort, Sort::Name, "its sort is read");
    assert!(
        quickest < std::time::Duration::from_millis(40),
        "no wait between reads of it: {quickest:?}"
    );
}

/// Release review 1.8.0, 6: a window whose library folder is not on disk starts no thread and
/// reads nothing at its close for the files it opened: there is no library to list them.
#[test]
fn a_close_with_no_library_folder_on_disk_starts_no_writer() {
    let dir = super::files_tests::scratch("review18-no-library");
    let mut a = super::files_tests::app();
    a.session_path = Some(dir.join("settings.ini"));
    let note = dir.join("loose.md");
    std::fs::write(&note, "# Loose\n").unwrap();
    a.open(&note);
    assert!(!a.library_opens.unlisted.is_empty(), "the open waits");
    assert!(a.library_dir().is_some_and(|d| !d.exists()));
    a.library_opens_drain();
    assert!(!a.library_opens.started(), "no thread for no library");
    assert!(a.library_opens.unlisted.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
