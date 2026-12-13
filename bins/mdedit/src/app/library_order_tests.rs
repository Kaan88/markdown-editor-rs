//! The library's sorts, the age beside a note (D-307), the record of opens and the manual
//! sort's drags (the work plan's phase 3, items 2 to 4): each against a library folder on disk.

use super::files_tests::{app, open_now, scratch, type_text};
use super::library_write_tests::{press, read, slash};
use super::*;
use crate::commands::CommandId as C;
use crate::keys::{Key, KeyName};
use crate::library_pane::Kind;
use crate::ui::{Act, Drag, Hit, PopupKind};
use mdshared_app::library::order::{FILE, Sort};
use mdshared_app::library::times::OPENED_FILE;
use std::time::{Duration, SystemTime};

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn library_order_refuses_a_fifo_instead_of_reading_from_it() {
    use mdshared_app::library::order::Order;
    use std::io::Write;
    let dir = scratch("library-order-fifo");
    let path = dir.join(FILE);
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let mut pipe = std::fs::File::options()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let mut order = Order::default();
    order.sort = Sort::Name;
    let fake_order = order.to_text();
    assert_ne!(order.sort, Order::default().sort);
    pipe.write_all(fake_order.as_bytes()).unwrap();
    // A regression that reads the stream gets EOF and fails this test instead of hanging.
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(pipe);
    });
    let actual = crate::library_pane::read_order(&dir);
    writer.join().unwrap();
    assert_eq!(actual.sort, Order::default().sort);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn an_untitled_library_fifo_uses_its_file_name_without_reading_the_pipe() {
    use std::io::Write;
    let dir = scratch("library-untitled-fifo");
    let path = dir.join("pipe.md");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(dir.join("group.md"), "# Group\n\n- <pipe.md>\n").unwrap();
    let mut pipe = std::fs::File::options()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    pipe.write_all(b"# A title from the pipe\n").unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        drop(pipe);
    });
    let l = crate::library_pane::read_library_now(&dir);
    writer.join().unwrap();
    assert_eq!(l.library.groups[0].entries[0].title, "pipe.md");
}

/// A library of two groups whose file names and titles sort differently, and five notes:
/// `a-work.md` is "Work" (Plan), `b-personal.md` is "Personal" (Banana, apple, Cherry, and
/// Taxes under Money). Rows in the manual sort: Work, Plan, Personal, Banana, apple, Cherry,
/// Money, Taxes.
pub(super) struct Two {
    pub(super) dir: PathBuf,
    pub(super) lib: PathBuf,
    pub(super) work: PathBuf,
    pub(super) personal: PathBuf,
    pub(super) note: std::collections::HashMap<&'static str, PathBuf>,
}

impl Two {
    pub(super) fn new(tag: &str) -> (App, Two) {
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
        settle(&mut a);
        (
            a,
            Two {
                dir,
                lib,
                work,
                personal,
                note,
            },
        )
    }

    /// Sets the note's file's change time `secs` before now.
    pub(super) fn changed_ago(&self, name: &str, secs: u64) {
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

pub(super) fn labels(a: &App) -> Vec<String> {
    a.ui.library.rows.iter().map(|r| r.label.clone()).collect()
}

pub(super) fn row_of(a: &App, label: &str) -> usize {
    a.ui.library
        .rows
        .iter()
        .position(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row called {label} in {:?}", labels(a)))
}

/// The loop's passes until the notes' times, read on a thread after a read on the event loop,
/// are taken in and the rows made again from them.
pub(super) fn settle(a: &mut App) {
    let end = Instant::now() + Duration::from_secs(10);
    while a.library_times_job.is_some() {
        assert!(Instant::now() < end, "the times were not read");
        std::thread::sleep(Duration::from_millis(1));
        a.library_read_take();
    }
    a.library_tick(Instant::now());
}

/// The library read again, as the folder watch does once its interval is over, and the
/// thread's read taken in.
pub(super) fn tick_and_wait(a: &mut App) {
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
    settle(&mut a);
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
fn the_notes_list_follows_the_sort_and_a_search_names_each_notes_group() {
    let (mut a, _l) = Two::new("lord-search");
    a.act(Act::LibrarySort(Sort::Name));
    a.library_open();
    let titles = |a: &App| -> Vec<String> {
        let open = &a.palette.open.as_ref().unwrap().palette;
        open.listed_ids()
            .into_iter()
            .filter_map(|id| open.label_of(id).map(str::to_string))
            .collect()
    };
    assert_eq!(titles(&a), ["apple", "Banana", "Cherry", "Taxes", "Plan"]);
    assert!(!a.palette.open.as_ref().unwrap().library_search());
    // A query: the headers go, and the entries are made again with hints naming the group.
    type_text(&mut a, "a");
    assert!(a.palette.open.as_ref().unwrap().library_search());
    press(&mut a, KeyName::Backspace);
    assert!(!a.palette.open.as_ref().unwrap().library_search());
    // What those entries say.
    let hints = |searching: bool| -> Vec<(String, String)> {
        crate::palette::library(&a.docs.library, searching)
            .0
            .into_iter()
            .map(|e| (e.label, e.hint))
            .collect()
    };
    let listed = hints(false);
    assert_eq!(listed[3], ("Taxes".to_string(), "Money".to_string()));
    assert_eq!(listed[4], ("Plan".to_string(), String::new()));
    let found = hints(true);
    assert_eq!(
        found[3],
        ("Taxes".to_string(), "Personal \u{203a} Money".to_string())
    );
    assert_eq!(found[4], ("Plan".to_string(), "Work".to_string()));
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

// ---- the age ----------------------------------------------------------------------------------

#[test]
fn a_note_shows_how_long_ago_its_file_changed_and_a_group_its_folder() {
    let (mut a, l) = Two::new("lord-age");
    l.changed_ago("banana", 2 * 3_600 + 30);
    l.changed_ago("plan", 3 * 86_400 + 30);
    a.docs.forget_library();
    a.library_rows();
    settle(&mut a);
    let now = SystemTime::now();
    let side = |a: &App, label: &str| {
        let row = &a.ui.library.rows[row_of(a, label)];
        crate::library_pane::row_side(row, &a.docs.library_times, now)
    };
    assert_eq!(side(&a, "Banana").as_deref(), Some("2 h"));
    assert_eq!(side(&a, "Plan").as_deref(), Some("3 d"));
    assert_eq!(side(&a, "Money"), None, "a section shows nothing");
    // A note that is not on disk shows no age.
    std::fs::remove_file(&l.note["cherry"]).unwrap();
    a.docs.forget_library();
    a.library_rows();
    settle(&mut a);
    assert_eq!(side(&a, "Cherry"), None);
}

#[test]
fn the_age_is_drawn_at_the_right_of_a_note_row() {
    let (mut a, l) = Two::new("lord-age-px");
    l.changed_ago("banana", 3 * 86_400);
    a.docs.forget_library();
    a.library_rows();
    settle(&mut a);
    a.compose();
    let row = a.hit_rect(Hit::LibraryRow(row_of(&a, "Banana"))).unwrap();
    let right = mdshared_ui::gfx::Rect::new(row.right() - 50.0, row.y, 44.0, row.h);
    let drawn = region(&mut a, right);
    // The same row with no times known: nothing at its right.
    a.docs.library_times = Default::default();
    let bare = region(&mut a, right);
    assert_ne!(drawn, bare, "the age is drawn");
}

/// The pixels of `r` as drawn now.
pub(super) fn region(a: &mut App, r: mdshared_ui::gfx::Rect) -> Vec<u8> {
    a.compose();
    let s = a.scale;
    let w = a.screen.width as usize;
    let (x0, x1) = ((r.x * s) as usize, (r.right() * s) as usize);
    let mut out = Vec::new();
    for y in (r.y * s) as usize..(r.bottom() * s) as usize {
        out.extend_from_slice(&a.screen.pixels[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    out
}

#[test]
fn saving_a_listed_note_makes_its_age_now_and_moves_it_up_a_sort_by_change() {
    let (mut a, l) = Two::new("lord-save");
    for (name, days) in [
        ("plan", 1),
        ("banana", 2),
        ("apple", 3),
        ("cherry", 4),
        ("taxes", 5),
    ] {
        l.changed_ago(name, days * 86_400);
    }
    a.docs.forget_library();
    a.library_rows();
    settle(&mut a);
    a.act(Act::LibrarySort(Sort::Changed));
    assert_eq!(labels(&a)[..2], ["Work", "Plan"]);
    open_now(&mut a, &l.note["taxes"]);
    type_text(&mut a, "x");
    a.command(C::Save);
    assert!(!a.docs.active_doc().unwrap().modified(), "saved");
    // The next pass of the loop makes the rows again; no read of the library.
    a.library_tick(Instant::now());
    let now = SystemTime::now();
    let row = &a.ui.library.rows[row_of(&a, "Taxes")];
    assert_eq!(
        crate::library_pane::row_side(row, &a.docs.library_times, now).as_deref(),
        Some("now")
    );
    assert_eq!(
        labels(&a)[0],
        "Personal",
        "its group is the newest now: {:?}",
        labels(&a)
    );
}

#[test]
fn a_read_on_the_event_loop_takes_no_times_and_they_follow_from_a_thread() {
    let (mut a, l) = Two::new("lord-times-later");
    l.changed_ago("plan", 6 * 86_400 + 30);
    a.docs.forget_library();
    a.library_rows();
    // The first list: the library and its sort, no look at the notes' files.
    assert_eq!(a.docs.library_times, Default::default());
    assert!(
        a.library_times_job.is_some(),
        "the times are being read on a thread"
    );
    settle(&mut a);
    let row = &a.ui.library.rows[row_of(&a, "Plan")];
    assert_eq!(
        crate::library_pane::row_side(row, &a.docs.library_times, SystemTime::now()).as_deref(),
        Some("6 d")
    );
}

#[test]
fn the_times_come_with_a_read_on_the_worker() {
    let (mut a, l) = Two::new("lord-worker");
    l.changed_ago("plan", 4 * 86_400 + 30);
    // A library file saved: the folder watch reads the library again on its thread.
    std::fs::write(
        &l.work,
        format!("# Work\n\n- [Plan]({})\n\n", slash(&l.note["plan"])),
    )
    .unwrap();
    tick_and_wait(&mut a);
    let row = &a.ui.library.rows[row_of(&a, "Plan")];
    assert_eq!(
        crate::library_pane::row_side(row, &a.docs.library_times, SystemTime::now()).as_deref(),
        Some("4 d")
    );
}

// ---- last opened ------------------------------------------------------------------------------

#[test]
fn opening_a_listed_note_is_written_in_opened_ini_and_sorts_it_first() {
    let (mut a, l) = Two::new("lord-open");
    a.act(Act::LibrarySort(Sort::Opened));
    // A file the library does not list writes nothing.
    let other = l.dir.join("other.md");
    std::fs::write(&other, "x\n").unwrap();
    a.open(&other);
    assert!(
        !l.lib.join(OPENED_FILE).exists(),
        "nothing for an unlisted file"
    );
    a.library_row(row_of(&a, "Cherry"));
    // The log is written by its own thread: what it was handed is written before it is read.
    a.library_opens_drain();
    let log = read(&l.lib.join(OPENED_FILE));
    assert!(log.contains("cherry.md"), "{log}");
    assert!(
        a.docs
            .library_times
            .get(&l.note["cherry"])
            .unwrap()
            .opened
            .is_some()
    );
    a.library_tick(Instant::now());
    // Its group goes first, and it goes first among its group's own notes; the section after
    // them keeps its place (sections are not sorted).
    assert_eq!(
        labels(&a),
        [
            "Personal", "Cherry", "Banana", "apple", "Money", "Taxes", "Work", "Plan"
        ]
    );
}

#[test]
fn pin_open_log_retries_with_the_original_timestamp() {
    use mdshared_app::library::{LibraryLock, times::Times};
    let (mut a, l) = Two::new("opened-log-busy");
    let note = &l.note["cherry"];
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(123_456);
    let lock = LibraryLock::try_acquire(&l.lib).unwrap();
    a.library_opens
        .record(l.lib.clone(), note.clone(), when, None);
    std::thread::sleep(Duration::from_millis(70));
    assert!(!l.lib.join(OPENED_FILE).exists());
    drop(lock);
    a.library_opens_drain();
    let times = Times::read(&a.docs.library);
    assert_eq!(times.get(note).unwrap().opened, Some(when));
}

// ---- the manual sort's drags ------------------------------------------------------------------

/// Presses row `from` and carries it to `(x, y)`, moving, without letting go.
pub(super) fn hold_at(a: &mut App, from: &str, x: f32, y: f32) {
    a.compose();
    let from = row_of(a, from);
    let source = a.hit_rect(Hit::LibraryRow(from)).expect("the row");
    a.ui.mouse = (source.cx(), source.cy());
    a.left_press();
    assert!(
        matches!(a.ui.drag, Some(Drag::LibraryNote { .. })),
        "a press on the row is a drag waiting to move"
    );
    a.ui.mouse = (x, y);
    a.drag_to(a.ui.drag.unwrap(), x, y);
}

/// The top edge of row `i`, inside it: the gap above it.
pub(super) fn top_of(a: &App, i: usize) -> (f32, f32) {
    let r = a.hit_rect(Hit::LibraryRow(i)).unwrap();
    (r.cx(), r.y + 2.0)
}

fn drop_above(a: &mut App, from: &str, above: &str) {
    a.compose();
    let above = row_of(a, above);
    let (x, y) = top_of(a, above);
    hold_at(a, from, x, y);
    assert_eq!(
        a.ui.library.gap,
        Some(above),
        "the gap above the row is marked"
    );
    a.left_release();
}

#[test]
fn a_note_dropped_above_another_in_its_group_is_written_above_it() {
    let (mut a, l) = Two::new("lord-gap");
    drop_above(&mut a, "Cherry", "Banana");
    let text = read(&l.personal);
    let at = |t: &str| text.find(t).unwrap_or_else(|| panic!("{t} gone: {text}"));
    assert!(
        at("[Cherry]") < at("[Banana]") && at("[Banana]") < at("[apple]"),
        "{text}"
    );
    assert_eq!(text.matches("[Cherry]").count(), 1);
    assert_eq!(labels(&a)[3..6], ["Cherry", "Banana", "apple"]);
}

#[test]
fn a_note_dropped_above_a_note_of_another_group_is_moved_there() {
    let (mut a, l) = Two::new("lord-gap-cross");
    drop_above(&mut a, "apple", "Plan");
    let work = read(&l.work);
    assert!(
        work.find("[apple]").unwrap() < work.find("[Plan]").unwrap(),
        "{work}"
    );
    assert!(
        !read(&l.personal).contains("[apple]"),
        "taken out of Personal"
    );
    assert_eq!(labels(&a)[..3], ["Work", "apple", "Plan"]);
}

#[test]
fn review63_moving_a_note_uses_the_library_parser_before_rewriting_an_absolute_link() {
    let (mut a, l) = Two::new("review63-library-target");
    let folder = l.lib.join("notes");
    std::fs::create_dir(&folder).unwrap();
    let note = folder.join("Budget](today).md");
    std::fs::write(&note, "# Budget\n").unwrap();
    let absolute = slash(&note);
    std::fs::write(
        &l.personal,
        format!("# Personal\n\n- [Budget](<{absolute}>)\n"),
    )
    .unwrap();
    a.library_rows();
    drop_above(&mut a, "Budget", "Plan");
    let work = read(&l.work);
    assert!(
        !work.contains(&absolute),
        "the absolute target leaked: {work}"
    );
    let parsed = mdshared_app::library::parse(&work, &l.lib);
    assert_eq!(parsed.entries[0].path, note);
    assert!(!read(&l.personal).contains("[Budget]"));
}

#[test]
fn review63_second_cross_group_move_refuses_a_rewrite_that_changes_the_target() {
    let (mut a, l) = Two::new("review63-second-library-spaced-target");
    let note = l.lib.join(" draft.md");
    std::fs::write(&note, "# Draft\n").unwrap();
    let personal = format!("# Personal\n\n- [Draft](<{}>)\n", slash(&note));
    std::fs::write(&l.personal, &personal).unwrap();
    let work = read(&l.work);
    a.library_rows();

    drop_above(&mut a, "Draft", "Plan");

    assert_eq!(read(&l.work), work, "the destination was left alone");
    assert_eq!(read(&l.personal), personal, "the source was left alone");
    assert!(super::library_write_tests::toast(&a).contains("would not read back"));
}

#[test]
fn review63_second_cross_group_move_keeps_a_hash_path_as_a_list_item() {
    let (mut a, l) = Two::new("review63-second-library-hash-target");
    let note = l.lib.join("#draft.md");
    std::fs::write(&note, "# Draft\n").unwrap();
    std::fs::write(&l.personal, "# Personal\n\n- #draft.md\n").unwrap();
    a.library_rows();
    drop_above(&mut a, "Draft", "Plan");

    let work = read(&l.work);
    assert!(work.contains("- #draft.md"), "{work}");
    assert_eq!(
        mdshared_app::library::parse(&work, &l.lib).entries[0].path,
        note
    );
    assert!(!read(&l.personal).contains("#draft.md"));
}

#[test]
fn a_group_dropped_above_another_is_kept_in_library_ini() {
    let (mut a, l) = Two::new("lord-group");
    drop_above(&mut a, "Personal", "Work");
    assert_eq!(labels(&a)[0], "Personal");
    let kept = read(&l.lib.join(FILE));
    assert!(
        kept.find("group=b-personal.md").unwrap() < kept.find("group=a-work.md").unwrap(),
        "{kept}"
    );
    assert!(read(&l.work).starts_with("# Work"), "no group file written");
}

#[test]
fn the_middle_of_a_note_row_is_still_its_heading_in_the_manual_sort() {
    let (mut a, l) = Two::new("lord-middle");
    let r = a
        .hit_rect(Hit::LibraryRow(row_of(&a, "Taxes")))
        .unwrap_or_else(|| {
            a.compose();
            a.hit_rect(Hit::LibraryRow(row_of(&a, "Taxes"))).unwrap()
        });
    hold_at(&mut a, "Banana", r.cx(), r.cy());
    assert_eq!(a.ui.library.drop, Some(row_of(&a, "Money")));
    assert_eq!(a.ui.library.gap, None);
    a.left_release();
    let text = read(&l.personal);
    assert!(
        text.find("[Banana]").unwrap() > text.find("## Money").unwrap(),
        "{text}"
    );
}

#[test]
fn no_gap_is_offered_outside_the_manual_sort_and_no_group_is_held() {
    let (mut a, l) = Two::new("lord-nogap");
    a.act(Act::LibrarySort(Sort::Name));
    a.compose();
    let (x, y) = top_of(&a, row_of(&a, "apple"));
    hold_at(&mut a, "Cherry", x, y);
    assert_eq!(a.ui.library.gap, None, "between rows is nothing in a sort");
    a.left_release();
    let text = read(&l.personal);
    assert!(
        text.find("[Banana]").unwrap() < text.find("[Cherry]").unwrap(),
        "nothing moved: {text}"
    );
    // A press on a group row is a click (it folds), not a drag.
    a.compose();
    let g = a.hit_rect(Hit::LibraryRow(0)).unwrap();
    a.ui.mouse = (g.cx(), g.cy());
    a.left_press();
    assert!(
        a.ui.drag.is_none(),
        "no group is held outside the manual sort"
    );
    a.left_release();
}

#[test]
fn a_drop_on_its_own_place_writes_nothing() {
    let (mut a, l) = Two::new("lord-same");
    let before = read(&l.personal);
    a.compose();
    // Above itself and above the note after it: where it is already.
    for above in ["apple", "Cherry"] {
        let (x, y) = top_of(&a, row_of(&a, above));
        hold_at(&mut a, "apple", x, y);
        assert_eq!(a.ui.library.gap, None, "above {above}");
        a.left_release();
    }
    assert_eq!(read(&l.personal), before);
    assert!(!l.lib.join(FILE).exists());
}

#[test]
fn escape_and_a_lost_press_put_a_held_note_or_group_back() {
    let (mut a, l) = Two::new("lord-cancel");
    let before = read(&l.personal);
    for lose in [false, true] {
        a.compose();
        let (x, y) = top_of(&a, row_of(&a, "Banana"));
        hold_at(&mut a, "Cherry", x, y);
        assert!(a.ui.library.gap.is_some());
        if lose {
            a.end_held();
        } else {
            a.key_pressed(Key::Name(KeyName::Escape), None);
        }
        assert!(a.ui.drag.is_none(), "the drag is gone");
        assert_eq!(a.ui.library.gap, None, "and its mark");
        a.left_release();
        assert_eq!(read(&l.personal), before, "nothing written");
    }
    // A held group too.
    a.compose();
    let (x, y) = top_of(&a, 0);
    hold_at(&mut a, "Personal", x, y);
    assert_eq!(a.ui.library.gap, Some(0));
    a.end_held();
    a.left_release();
    assert!(!l.lib.join(FILE).exists(), "no order written");
    assert_eq!(labels(&a)[0], "Work");
}

#[test]
fn the_gap_a_held_note_would_go_into_is_drawn() {
    let (mut a, _l) = Two::new("lord-gap-px");
    a.compose();
    let banana = a.hit_rect(Hit::LibraryRow(row_of(&a, "Banana"))).unwrap();
    let line = mdshared_ui::gfx::Rect::new(banana.x + 40.0, banana.y - 3.0, 60.0, 6.0);
    let before = region(&mut a, line);
    let (x, y) = top_of(&a, row_of(&a, "Banana"));
    hold_at(&mut a, "Cherry", x, y);
    assert_ne!(region(&mut a, line), before, "the insert line is drawn");
    a.key_pressed(Key::Name(KeyName::Escape), None);
}

#[test]
fn a_drag_is_offered_on_a_group_row_only_in_the_manual_sort() {
    let (mut a, _l) = Two::new("lord-group-row");
    assert!(a.library_drag_row(0), "Work, in the manual sort");
    assert!(a.library_drag_row(1), "a note always");
    a.act(Act::LibrarySort(Sort::Created));
    let work = row_of(&a, "Work");
    assert!(!a.library_drag_row(work));
    assert!(matches!(a.ui.library.rows[work].kind, Kind::Group));
}

/// Review of #53, F16, and #368's opt-in: an `opened.ini` that is not the library's own is left
/// as it is, and the window says why, once.
#[test]
fn a_log_of_opens_that_is_not_the_librarys_is_left_alone_and_said_once() {
    let (mut a, l) = Two::new("lord-open-foreign");
    let foreign = "These are someone else's notes, not a log of opens.\n";
    std::fs::write(l.lib.join(OPENED_FILE), foreign).unwrap();
    a.library_row(row_of(&a, "Cherry"));
    a.library_opens_drain();
    assert_eq!(read(&l.lib.join(OPENED_FILE)), foreign, "left as it is");
    a.library_read_take();
    let said = a
        .docs
        .toast(Instant::now())
        .map(str::to_string)
        .unwrap_or_default();
    assert!(said.contains("could not be kept"), "{said}");
    // The same reason is not said again on the next open.
    a.docs.clear_toast();
    a.library_row(row_of(&a, "Cherry"));
    a.library_opens_drain();
    a.library_read_take();
    assert!(a.docs.toast(Instant::now()).is_none());
}

#[test]
fn bounds_sort_keeps_the_group_order_written_after_its_read() {
    use mdshared_app::library::order::Order;
    let (mut a, l) = Two::new("bounds-sort-keeps-groups");
    let file = l.lib.join(FILE);
    let other = Order::parse("[library]\nsort=manual\ngroup=b-personal.md\ngroup=a-work.md\n");
    let written_by_other = other.clone();
    super::library_write::between::set(move || {
        std::fs::write(file, written_by_other.to_text()).unwrap();
    });

    a.act(Act::LibrarySort(Sort::Name));

    let order = Order::read(&l.lib);
    assert_eq!(order.sort, Sort::Name);
    assert_eq!(order.groups(), other.groups());
    assert_eq!(
        a.docs.library_order, order,
        "keep the merged order in the window"
    );

    a.act(Act::LibrarySort(Sort::Manual));
    assert_eq!(Order::read(&l.lib).groups(), other.groups());
    assert_eq!(labels(&a)[0], "Personal");
}

#[test]
fn bounds_group_drop_keeps_the_sort_written_after_its_read() {
    use mdshared_app::library::order::Order;
    let (mut a, l) = Two::new("bounds-drag-keeps-sort");
    a.compose();
    let (x, y) = top_of(&a, 0);
    hold_at(&mut a, "Personal", x, y);
    assert_eq!(a.ui.library.gap, Some(0));
    let file = l.lib.join(FILE);
    super::library_write::between::set(move || {
        std::fs::write(file, "[library]\nsort=name\n").unwrap();
    });

    a.left_release();

    let written = Order::read(&l.lib);
    assert_eq!(written.sort, Sort::Name);
    assert_eq!(
        written.groups(),
        [PathBuf::from("b-personal.md"), PathBuf::from("a-work.md")]
    );
    assert_eq!(a.docs.library_order, written);
    assert_eq!(&labels(&a)[..2], ["Personal", "apple"]);
}

#[cfg(unix)]
#[test]
fn gap_regular_file_open_never_waits_for_a_fifo_writer() {
    let dir = scratch("gap-fifo-no-writer");
    let path = dir.join(FILE);
    crate::library_pane::test_read::with_fifo(&path, || {
        assert_eq!(
            crate::library_pane::read_regular_bounded(&path, 100)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    });
}

#[cfg(unix)]
#[test]
fn gap_untitled_note_does_not_wait_for_a_fifo_writer() {
    let dir = scratch("gap-no-title-writer");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let pipe = dir.join("stream.md");
    std::fs::write(library.join("group.md"), "# Group\n- <../stream.md>\n").unwrap();
    crate::library_pane::test_read::with_fifo(&pipe, || {
        let read = crate::library_pane::read_groups(&library);
        assert_eq!(read.groups[0].entries[0].title, "stream.md");
    });
}

#[test]
fn a_move_snapshot_cannot_replace_an_order_accepted_after_the_snapshot() {
    let (mut a, l) = Two::new("library-order-after-move");
    let saved = crate::library_pane::read_library_for_commit(&l.lib).unwrap();
    let revision = a.library_read_revision;
    std::fs::write(l.lib.join(FILE), "[library]\nsort=name\n").unwrap();
    a.ui.library.checked = None;
    a.library_tick(Instant::now());
    assert_eq!(a.docs.library_order.sort, Sort::Name);
    a.library_after_disk_change(Some(saved), revision);
    assert_eq!(a.docs.library_order.sort, Sort::Name);
    assert!(a.library_job.is_some());
}

#[test]
fn a_local_sort_or_drag_invalidates_earlier_library_reads() {
    for (tag, sort) in [
        ("sort-supersedes-read", true),
        ("drag-supersedes-read", false),
    ] {
        let (mut a, l) = Two::new(tag);
        a.library_start_read();
        let saved = crate::library_pane::read_library_for_commit(&l.lib).unwrap();
        let revision = a.library_read_revision;
        if sort {
            a.library_set_sort(Sort::Name);
        } else {
            let held = l.lib.join("b-personal.md");
            let before = l.lib.join("a-work.md");
            a.library_move_group(&held, Some(&before));
        }
        let written = a.docs.library_order.clone();
        assert_ne!(written, saved.order);
        assert!(a.library_job.is_none());
        a.library_after_disk_change(Some(saved), revision);
        assert_eq!(a.docs.library_order, written);
    }
}
