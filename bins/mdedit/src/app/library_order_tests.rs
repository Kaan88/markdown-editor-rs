//! The library's sorts (the work plan's phase 3, items 2 to 4): each against a library folder on disk.

use super::files_tests::{app, scratch};
use super::library_write_tests::{read, slash};
use super::*;
use crate::commands::CommandId as C;
use crate::ui::{Act, Hit, PopupKind};
use mdshared_app::library::order::{FILE, Sort};
use std::time::{Duration, SystemTime};

/// A library of two groups whose file names and titles sort differently, and five notes:
/// `a-work.md` is "Work" (Plan), `b-personal.md` is "Personal" (Banana, apple, Cherry, and
/// Taxes under Money). Rows in the manual sort: Work, Plan, Personal, Banana, apple, Cherry,
/// Money, Taxes.
struct Two {
    dir: PathBuf,
    lib: PathBuf,
    personal: PathBuf,
    note: std::collections::HashMap<&'static str, PathBuf>,
}

impl Two {
    fn new(tag: &str) -> (App, Two) {
        let dir = scratch(tag);
        let lib = dir.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let mut note = std::collections::HashMap::new();
        for name in ["plan", "banana", "apple", "cherry", "taxes"] {
            let p = dir.join(format!("{name}.md"));
            std::fs::write(&p, format!("# {name}\n")).unwrap();
            note.insert(name, p);
        }
        let work = lib.join("a-work.md");
        let personal = lib.join("b-personal.md");
        std::fs::write(
            &work,
            format!("# Work\n\n- [Plan]({})\n", slash(&note["plan"])),
        )
        .unwrap();
        std::fs::write(
            &personal,
            format!(
                "# Personal\n\n- [Banana]({})\n- [apple]({})\n- [Cherry]({})\n\n## Money\n\n- [Taxes]({})\n",
                slash(&note["banana"]),
                slash(&note["apple"]),
                slash(&note["cherry"]),
                slash(&note["taxes"]),
            ),
        )
        .unwrap();
        let mut a = app();
        a.session_path = Some(dir.join("settings.ini"));
        a.command(C::ToggleLibraryPane);
        (
            a,
            Two {
                dir,
                lib,
                personal,
                note,
            },
        )
    }

    /// Sets the note's file's change time `secs` before now.
    fn changed_ago(&self, name: &str, secs: u64) {
        let when = SystemTime::now() - Duration::from_secs(secs);
        std::fs::File::options()
            .write(true)
            .open(&self.note[name])
            .unwrap()
            .set_modified(when)
            .unwrap();
    }
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn labels(a: &App) -> Vec<String> {
    a.ui.library.rows.iter().map(|r| r.label.clone()).collect()
}

/// The library read again, as the folder watch does once its interval is over, and the
/// thread's read taken in.
fn tick_and_wait(a: &mut App) {
    a.library_tick(Instant::now() + crate::library_pane::RECHECK);
    let end = Instant::now() + Duration::from_secs(10);
    while a.library_job.is_some() {
        assert!(Instant::now() < end, "the library read did not finish");
        std::thread::sleep(Duration::from_millis(1));
        a.library_tick(Instant::now());
    }
}

// ---- the sort ---------------------------------------------------------------------------------

#[test]
fn the_sort_button_opens_a_menu_of_every_sort_with_the_one_in_use_ticked() {
    let (mut a, _l) = Two::new("lord-menu");
    a.compose();
    let button = a
        .hit_rect(Hit::LibrarySort)
        .expect("the Notes head has a sort button");
    a.ui.mouse = (button.cx(), button.cy());
    a.activate(Hit::LibrarySort);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibrarySort));
    let menu = crate::overlays::library_sort_menu(Sort::Changed, 0.0, 0.0);
    let ticked: Vec<bool> = menu.items.iter().map(|i| i.checked).collect();
    assert_eq!(ticked, [false, true, false, false, false]);
    let acts: Vec<Act> = menu.items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(
        acts,
        Sort::ALL.map(Act::LibrarySort).to_vec(),
        "every sort, in the toolkit's order"
    );
    // A second press on the button closes it.
    a.activate(Hit::LibrarySort);
    assert_eq!(a.ui.popup_kind(), None);
}

#[test]
fn a_sort_chosen_orders_the_rows_and_is_kept_in_the_library_folder() {
    let (mut a, l) = Two::new("lord-name");
    assert_eq!(
        labels(&a),
        [
            "Work", "Plan", "Personal", "Banana", "apple", "Cherry", "Money", "Taxes"
        ],
        "with no library.ini: the files' order, the notes as written"
    );
    assert!(!l.lib.join(FILE).exists(), "nothing written by showing it");
    a.act(Act::LibrarySort(Sort::Name));
    assert_eq!(
        labels(&a),
        [
            "Personal", "apple", "Banana", "Cherry", "Money", "Taxes", "Work", "Plan"
        ],
        "groups by name, notes by title; the section keeps its place"
    );
    let kept = read(&l.lib.join(FILE));
    assert!(kept.contains("sort=name"), "{kept}");
    // The library files themselves are not touched by a sort.
    assert!(read(&l.personal).starts_with("# Personal\n\n- [Banana]"));
    // Manual again: as written.
    a.act(Act::LibrarySort(Sort::Manual));
    assert_eq!(labels(&a)[..4], ["Work", "Plan", "Personal", "Banana"]);
    assert!(read(&l.lib.join(FILE)).contains("sort=manual"));
}

#[test]
fn a_sort_by_last_changed_puts_the_newest_note_and_its_group_first() {
    let (mut a, l) = Two::new("lord-changed");
    l.changed_ago("plan", 10 * 86_400);
    l.changed_ago("banana", 3 * 3_600);
    l.changed_ago("apple", 60);
    l.changed_ago("cherry", 2 * 86_400);
    l.changed_ago("taxes", 5 * 86_400);
    a.docs.forget_library();
    a.library_rows();
    a.act(Act::LibrarySort(Sort::Changed));
    assert_eq!(
        labels(&a),
        [
            "Personal", "apple", "Banana", "Cherry", "Money", "Taxes", "Work", "Plan"
        ]
    );
}

#[test]
fn a_sort_chosen_in_another_window_is_read_when_library_ini_changes() {
    let (mut a, l) = Two::new("lord-watch");
    assert_eq!(labels(&a)[0], "Work");
    std::fs::write(l.lib.join(FILE), "[library]\nsort=name\n").unwrap();
    tick_and_wait(&mut a);
    assert_eq!(a.docs.library_order.sort, Sort::Name);
    assert_eq!(labels(&a)[..2], ["Personal", "apple"], "{:?}", labels(&a));
}

#[test]
fn arranging_again_from_another_sort_gives_the_order_the_files_are_read_in() {
    let (mut a, _l) = Two::new("lord-arrange");
    let read_order = a.docs.library.clone();
    a.docs.library_order.sort = Sort::Name;
    a.docs.rearrange_library();
    assert_ne!(a.docs.library, read_order);
    a.docs.library_order.sort = Sort::Manual;
    a.docs.rearrange_library();
    assert_eq!(a.docs.library, read_order);
}
