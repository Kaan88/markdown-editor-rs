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
