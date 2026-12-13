//! The notes library's folder setting, and what the pane's menus write: each write checked
//! against the exact text of the library file and against the rows the pane shows after.

use super::files_tests::{app, open_now, scratch, type_text};
use super::library_tests::choose;
use super::*;
use crate::commands::CommandId as C;
use crate::keys::{Key, KeyName};
use crate::library_pane::{EditKind, Kind};
use crate::ui::{BarItem, LibAct, PopupKind};

pub(super) fn app_in(dir: &Path) -> App {
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a
}

pub(super) fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub(super) fn press(a: &mut App, key: KeyName) {
    a.key_pressed(Key::Name(key), None);
}

pub(super) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Two notes on disk and one library file listing them:
/// rows are Personal, Money, Taxes 2026, 2025, Last year, Trips.
pub(super) struct Lib {
    pub(super) dir: PathBuf,
    pub(super) file: PathBuf,
    pub(super) taxes: PathBuf,
    pub(super) last: PathBuf,
}

impl Lib {
    pub(super) fn text(&self) -> String {
        format!(
            "# Personal\n\n## Money\n\n- [Taxes 2026]({})\n\n### 2025\n\n- [Last year]({})\n\n## Trips\n",
            slash(&self.taxes),
            slash(&self.last)
        )
    }
}

pub(super) fn lib(tag: &str) -> (App, Lib) {
    let dir = scratch(tag);
    let folder = dir.join("library");
    std::fs::create_dir_all(&folder).unwrap();
    let l = Lib {
        file: folder.join("personal.md"),
        taxes: dir.join("taxes.md"),
        last: dir.join("last.md"),
        dir,
    };
    std::fs::write(&l.taxes, "# Taxes 2026\n").unwrap();
    std::fs::write(&l.last, "# Last year\n").unwrap();
    std::fs::write(&l.file, l.text()).unwrap();
    let mut a = app_in(&l.dir);
    a.command(C::ToggleLibraryPane);
    (a, l)
}

pub(super) fn labels(a: &App) -> Vec<String> {
    a.ui.library.rows.iter().map(|r| r.label.clone()).collect()
}

pub(super) fn pick(a: &mut App, op: LibAct, row: usize) {
    a.act(Act::Library(op, row));
}

/// Types `name` into the box over the pane and presses Enter.
pub(super) fn name_it(a: &mut App, name: &str) {
    assert!(a.ui.library.edit.is_some(), "the name box is open");
    type_text(a, name);
    press(a, KeyName::Enter);
    assert!(a.ui.library.edit.is_none(), "Enter closes the box");
}

pub(super) fn toast(a: &App) -> String {
    a.docs
        .toast(Instant::now())
        .map(str::to_string)
        .unwrap_or_default()
}

// ---- the folder setting ----------------------------------------------------------------------

#[test]
fn the_library_folder_is_beside_the_settings_file_while_the_preference_is_empty() {
    let dir = scratch("libdir-default");
    let a = app_in(&dir);
    assert_eq!(a.docs.prefs.library_dir, "");
    assert_eq!(a.library_dir(), Some(dir.join("library")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_library_folder_in_the_preference_is_read_instead_of_the_default() {
    let (mut a, l) = lib("libdir-set");
    assert_eq!(labels(&a)[0], "Personal");
    let other = l.dir.join("onedrive");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("work.md"),
        format!("# Work\n\n- [Taxes work]({})\n", slash(&l.taxes)),
    )
    .unwrap();

    a.set_library_dir(&other.to_string_lossy());
    assert_eq!(a.library_dir(), Some(other.clone()));
    assert_eq!(
        labels(&a),
        vec!["Work", "Taxes work"],
        "the pane shows it now"
    );
    assert_eq!(a.docs.library.dir, other);
    assert!(
        a.docs.prefs.library_dir.ends_with("onedrive"),
        "kept as a preference"
    );

    // A path with no root is taken from the settings folder.
    a.set_library_dir("onedrive");
    assert_eq!(a.library_dir(), Some(l.dir.join("onedrive")));
    // Empty is the default again.
    a.set_library_dir("");
    assert_eq!(labels(&a)[0], "Personal");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn typing_a_folder_in_settings_changes_where_the_library_is_read() {
    let (mut a, l) = lib("libdir-typed");
    let other = l.dir.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("a.md"), "# Elsewhere\n").unwrap();
    a.apply_setting(
        super::modal::LIBRARY_DIR,
        mdshared_ui::settings::Value::Text(other.to_string_lossy().into_owned()),
    );
    assert_eq!(labels(&a), vec!["Elsewhere"]);
    assert_eq!(
        a.session.prefs.library_dir,
        other.to_string_lossy(),
        "the session file will keep it"
    );
    // The folder the picker answered is the same thing.
    a.library_dir_picked(l.dir.join("library"));
    assert_eq!(labels(&a)[0], "Personal");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_library_folder_that_is_not_there_is_an_empty_library() {
    let (mut a, l) = lib("libdir-gone");
    let gone = l.dir.join("no").join("such").join("folder");
    a.set_library_dir(&gone.to_string_lossy());
    assert!(a.ui.library.rows.is_empty(), "the pane's empty state");
    assert!(a.docs.library.is_empty() && a.docs.library.groups.is_empty());
    assert!(
        a.ui.library.checked.is_some(),
        "it was looked at, and said so"
    );
    a.library_tick(Instant::now() + crate::library_pane::RECHECK);
    a.command(C::Library);
    assert!(a.palette_open(), "the note list opens, empty");
    a.key_pressed(Key::Name(KeyName::Escape), None);

    // Edit makes the folder and its first file, as it does for an empty library today.
    a.command(C::LibraryEdit);
    let file = gone.join("notes.md");
    assert!(file.exists(), "made in the folder chosen");
    assert!(read(&file).starts_with("# Notes"));
    let _ = std::fs::remove_dir_all(&l.dir);
}

// ---- the writes ------------------------------------------------------------------------------

#[test]
fn renaming_a_group_rewrites_its_heading_and_the_pane_shows_it() {
    let (mut a, l) = lib("libw-rename-group");
    pick(&mut a, LibAct::Rename, 0);
    assert_eq!(
        a.ui.library.edit.as_ref().map(|e| e.kind),
        Some(EditKind::RenameGroup)
    );
    assert_eq!(
        a.ui.library.field.text(),
        "Personal",
        "starts on the name it has"
    );
    name_it(&mut a, "Home");
    assert_eq!(read(&l.file), l.text().replacen("# Personal", "# Home", 1));
    assert_eq!(labels(&a)[0], "Home");
    assert_eq!(labels(&a).len(), 6);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn renaming_a_section_keeps_its_level_and_what_is_under_it() {
    let (mut a, l) = lib("libw-rename-section");
    pick(&mut a, LibAct::Rename, 1);
    name_it(&mut a, "Cash");
    assert_eq!(read(&l.file), l.text().replacen("## Money", "## Cash", 1));
    assert_eq!(
        labels(&a),
        vec![
            "Personal",
            "Cash",
            "Taxes 2026",
            "2025",
            "Last year",
            "Trips"
        ]
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn renaming_a_note_changes_the_text_of_its_link_and_not_its_file() {
    let (mut a, l) = lib("libw-rename-note");
    pick(&mut a, LibAct::Rename, 2);
    assert_eq!(a.ui.library.field.text(), "Taxes 2026");
    name_it(&mut a, "Tax return");
    assert_eq!(
        read(&l.file),
        l.text().replacen("[Taxes 2026]", "[Tax return]", 1)
    );
    assert_eq!(labels(&a)[2], "Tax return");
    assert_eq!(read(&l.taxes), "# Taxes 2026\n", "the note is untouched");
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// A library file the window wrote is read again even when its stamp did not move: the same
/// length, and the same time within the clock's tick.
#[test]
fn a_write_that_leaves_the_files_stamp_as_it_was_is_still_read_again() {
    let (mut a, l) = lib("libw-same-stamp");
    assert_eq!(labels(&a)[2], "Taxes 2026");
    let when = std::fs::metadata(&l.file).unwrap().modified().unwrap();
    let text = l.text().replacen("[Taxes 2026]", "[Tax return]", 1);
    assert_eq!(text.len(), l.text().len());
    std::fs::write(&l.file, &text).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&l.file)
        .unwrap()
        .set_modified(when)
        .unwrap();
    a.library_changed();
    assert_eq!(labels(&a)[2], "Tax return");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_new_section_is_written_under_its_parent_after_the_box_names_it() {
    let (mut a, l) = lib("libw-new-section");
    pick(&mut a, LibAct::NewSection, 1);
    // The box sits in a row of its own under the heading, until it is named.
    assert_eq!(a.ui.library.rows[2].kind, Kind::Editing);
    assert_eq!(a.ui.library.rows.len(), 7);
    name_it(&mut a, "Banks");
    assert_eq!(
        read(&l.file),
        l.text().replacen("### 2025", "### Banks\n\n### 2025", 1)
    );
    assert_eq!(a.ui.library.rows.len(), 7);
    assert!(a.ui.library.rows.iter().all(|r| r.kind != Kind::Editing));
    assert!(labels(&a).contains(&"Banks".to_string()));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_new_group_makes_a_library_file_from_the_template() {
    let (mut a, l) = lib("libw-new-group");
    a.act(Act::Library(LibAct::NewGroup, 0));
    assert_eq!(
        a.ui.library.rows.last().map(|r| r.kind.clone()),
        Some(Kind::Editing)
    );
    name_it(&mut a, "Work: 2026");
    // The file name is the name made fit for a file; the group's name is the heading.
    let made = l.dir.join("library").join("Work_ 2026.md");
    let text = read(&made);
    assert!(text.starts_with("# Work: 2026\n"), "{text}");
    assert_eq!(
        text,
        mdshared_app::library::new_group_with_home("Work: 2026", Some(Path::new("Work_ 2026")))
            .unwrap()
    );
    assert!(labels(&a).contains(&"Work: 2026".to_string()));

    // A name already taken is refused and nothing is overwritten.
    let before = read(&made);
    a.act(Act::Library(LibAct::NewGroup, 0));
    name_it(&mut a, "Work: 2026");
    assert!(toast(&a).contains("already there"), "{}", toast(&a));
    assert_eq!(read(&made), before);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_new_note_is_made_in_its_groups_folder_listed_under_its_heading_and_opened() {
    let (mut a, l) = lib("libw-new-note");
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    let note = l
        .dir
        .join("library")
        .join("Personal")
        .join("Money")
        .join("budget.md");
    assert_eq!(read(&note), "# Budget\n");
    // The group got its `home:` line with its first note, and the note is in the heading's
    // folder inside it.
    let mut want = l
        .text()
        .replacen("# Personal\n", "# Personal\nhome: Personal\n", 1);
    want = want.replacen(
        "\n\n### 2025",
        "\n- [Budget](Personal/Money/budget.md)\n\n### 2025",
        1,
    );
    assert_eq!(read(&l.file), want);
    assert!(labels(&a).contains(&"Budget".to_string()));
    assert_eq!(
        a.docs.active_doc().and_then(|d| d.path.clone()).as_deref(),
        Some(note.as_path()),
        "opened in a tab"
    );
    // The same name again does not overwrite the first note.
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    assert_eq!(read(&note), "# Budget\n");
    assert!(
        l.dir
            .join("library")
            .join("Personal")
            .join("Money")
            .join("budget 2.md")
            .exists()
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_new_note_under_a_heading_goes_in_the_folder_that_heading_names() {
    let (mut a, l) = lib("libw-home-note");
    // Inside the library folder, the group's folder is written relative to it.
    std::fs::write(
        &l.file,
        l.text()
            .replacen("# Personal\n", "# Personal\nhome: Personal notes\n", 1),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    let inside = l.dir.join("library").join("Personal notes");
    assert_eq!(
        read(&inside.join("Money").join("budget.md")),
        "# Budget\n",
        "the folder is made for the note"
    );
    let text = read(&l.file);
    assert!(text.contains("home: Personal notes"), "{text}");
    assert!(
        text.contains("- [Budget](<Personal notes/Money/budget.md>)"),
        "{text}"
    );

    // Outside it, the line is the whole path and so is the link.
    let outside = l.dir.join("outside notes");
    std::fs::write(
        &l.file,
        l.text().replacen(
            "# Personal\n",
            &format!("# Personal\nhome: {}\n", slash(&outside)),
            1,
        ),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Plans");
    let note = outside.join("Money").join("plans.md");
    assert_eq!(read(&note), "# Plans\n");
    assert!(
        read(&l.file).contains(&format!("- [Plans](<{}>)", slash(&note))),
        "{}",
        read(&l.file)
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn the_first_note_a_group_gets_writes_its_home_and_says_where_the_notes_go() {
    let (mut a, l) = lib("libw-first-home");
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    let note = l
        .dir
        .join("library")
        .join("Personal")
        .join("Money")
        .join("budget.md");
    assert_eq!(read(&note), "# Budget\n");
    let text = read(&l.file);
    assert!(text.starts_with("# Personal\nhome: Personal\n"), "{text}");
    assert!(
        text.contains("- [Budget](Personal/Money/budget.md)"),
        "{text}"
    );
    // The toast names the group and the folder its notes now go in, which is the group's own
    // name: the folder reads in Explorer as the group reads in the pane.
    let says = toast(&a);
    let folder = std::path::Path::new("library").join("Personal");
    assert!(
        says.contains("Personal") && says.contains(&*folder.to_string_lossy()),
        "{says}"
    );
    // Nothing that was already there was moved, and the second note adds no second line.
    assert_eq!(read(&l.taxes), "# Taxes 2026\n");
    assert_eq!(read(&l.last), "# Last year\n");
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Plans");
    assert_eq!(read(&l.file).matches("home:").count(), 1);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_folder_that_cannot_be_made_is_a_toast_and_no_note_is_written() {
    let (mut a, l) = lib("libw-home-blocked");
    // A file where the group's folder goes: the folder cannot be made.
    std::fs::write(l.dir.join("library").join("Personal"), "not a folder").unwrap();
    let before = read(&l.file);
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    assert!(toast(&a).contains("cannot be made"), "{}", toast(&a));
    assert_eq!(read(&l.file), before);
    assert!(
        !l.dir
            .join("library")
            .join("Personal")
            .join("Money")
            .exists()
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_group_is_pointed_at_a_folder_the_owner_already_has() {
    let (mut a, l) = lib("libw-set-home");
    let notes = l.dir.join("library").join("Japan 2025");
    std::fs::create_dir_all(&notes).unwrap();
    a.library_group_home_picked(&l.file, notes.clone());
    assert_eq!(
        read(&l.file),
        l.text()
            .replacen("# Personal\n", "# Personal\nhome: Japan 2025\n", 1)
    );
    assert!(toast(&a).contains("Japan 2025"), "{}", toast(&a));
    // A folder inside the library folder is named relative to it, and the note follows it.
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Tokyo");
    assert_eq!(read(&notes.join("Money").join("tokyo.md")), "# Tokyo\n");
    assert!(
        read(&l.file).contains("](<Japan 2025/Money/tokyo.md>)"),
        "{}",
        read(&l.file)
    );

    // Outside it, the line and the link are whole paths.
    let outside = l.dir.join("elsewhere");
    std::fs::create_dir_all(&outside).unwrap();
    a.library_group_home_picked(&l.file, outside.clone());
    assert!(
        read(&l.file).contains(&format!("home: {}\n", slash(&outside))),
        "{}\n{}",
        toast(&a),
        read(&l.file)
    );
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Plans");
    let note = outside.join("Money").join("plans.md");
    assert_eq!(read(&note), "# Plans\n");
    assert!(
        read(&l.file).contains(&mdshared_app::library::link_line("Plans", &note)),
        "{}",
        read(&l.file)
    );
    // What was written under the old folder is still there.
    assert!(notes.join("Money").join("tokyo.md").exists());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn clearing_the_groups_folder_leaves_the_notes_where_they_are() {
    let (mut a, l) = lib("libw-clear-home");
    std::fs::write(
        &l.file,
        l.text()
            .replacen("# Personal\n", "# Personal\nhome: elsewhere\n", 1),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    pick(&mut a, LibAct::ClearHome, 0);
    let text = read(&l.file);
    assert!(!text.contains("home:"), "{text}");
    assert!(text.starts_with("# Personal\n\n## Money"), "{text}");
    assert!(a.docs.library.groups[0].home.is_none());
    assert_eq!(read(&l.taxes), "# Taxes 2026\n");
    assert!(l.taxes.exists() && l.last.exists());
    assert!(toast(&a).contains("not moved"), "{}", toast(&a));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_new_group_is_written_with_the_folder_its_notes_go_in() {
    let (mut a, l) = lib("libw-new-group-home");
    a.act(Act::Library(LibAct::NewGroup, 0));
    name_it(&mut a, "Japan 2025");
    let made = l.dir.join("library").join("Japan 2025.md");
    let text = read(&made);
    assert!(
        text.starts_with("# Japan 2025\nhome: Japan 2025\n"),
        "{text}"
    );
    // Its first note goes into that folder without a second `home:` line.
    let at =
        a.ui.library
            .rows
            .iter()
            .position(|r| r.kind == Kind::Group && r.label == "Japan 2025")
            .unwrap();
    pick(&mut a, LibAct::NewNote, at);
    name_it(&mut a, "Tokyo");
    assert_eq!(
        read(&l.dir.join("library").join("Japan 2025").join("tokyo.md")),
        "# Tokyo\n"
    );
    assert_eq!(read(&made).matches("home:").count(), 1);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn removing_a_note_takes_one_line_out_and_leaves_the_note() {
    let (mut a, l) = lib("libw-remove-note");
    pick(&mut a, LibAct::Remove, 2);
    assert_eq!(
        read(&l.file),
        l.text()
            .replacen(&format!("- [Taxes 2026]({})\n", slash(&l.taxes)), "", 1)
    );
    assert!(!labels(&a).contains(&"Taxes 2026".to_string()));
    assert!(l.taxes.exists(), "the file is not deleted");
    assert!(toast(&a).contains("untouched"), "{}", toast(&a));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn removing_a_section_asks_first_and_takes_what_is_under_it() {
    let (mut a, l) = lib("libw-remove-section");
    pick(&mut a, LibAct::Remove, 1);
    assert_eq!(
        a.ui.dialog.as_ref().map(|d| d.kind),
        Some(crate::ui::DialogKind::LibraryRemove)
    );
    let body = a.ui.dialog.as_ref().unwrap().subject.clone();
    assert!(body.contains("Money") && body.contains("2 notes"), "{body}");
    // Escape asks no more and writes nothing.
    press(&mut a, KeyName::Escape);
    assert!(a.ui.dialog.is_none());
    assert_eq!(read(&l.file), l.text());
    // Remove writes.
    pick(&mut a, LibAct::Remove, 1);
    press(&mut a, KeyName::Enter);
    assert!(a.ui.dialog.is_none());
    assert_eq!(read(&l.file), "# Personal\n\n## Trips\n");
    assert_eq!(labels(&a), vec!["Personal", "Trips"]);
    assert!(l.taxes.exists() && l.last.exists());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_note_moves_to_another_section_of_its_file_through_the_picker() {
    let (mut a, l) = lib("libw-move-same");
    pick(&mut a, LibAct::MoveTo, 2);
    assert!(a.palette_open(), "the places are listed");
    choose(&mut a, "Trips");
    assert_eq!(
        read(&l.file),
        format!(
            "# Personal\n\n## Money\n\n\n### 2025\n\n- [Last year]({})\n\n## Trips\n- [Taxes 2026]({})\n",
            slash(&l.last),
            slash(&l.taxes)
        )
    );
    assert!(toast(&a).contains("Personal"), "{}", toast(&a));
    assert!(a.ui.library.moving.is_none());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_note_moves_to_another_library_file_with_the_target_written_first() {
    let (mut a, l) = lib("libw-move-two");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    pick(&mut a, LibAct::MoveTo, 2);
    choose(&mut a, "Projects");
    assert_eq!(
        read(&work),
        format!(
            "# Work\n\n## Projects\n- [Taxes 2026]({})\n",
            slash(&l.taxes)
        )
    );
    assert_eq!(
        read(&l.file),
        l.text()
            .replacen(&format!("- [Taxes 2026]({})\n", slash(&l.taxes)), "", 1)
    );
    assert!(toast(&a).contains("Work"), "{}", toast(&a));
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// C1 in the pane: "Add this file" on a group's own row writes the note in the group's own
/// notes, above its first section, not under its last one.
#[test]
fn adding_a_file_to_a_groups_own_row_puts_it_before_the_first_section() {
    let (mut a, l) = lib("libw-put-group");
    let folder = l.dir.join("notes");
    std::fs::create_dir_all(&folder).unwrap();
    let extra = folder.join("extra.md");
    std::fs::write(&extra, "# Extra\n").unwrap();
    open_now(&mut a, &extra);
    a.library_put(&l.file, &[]);
    let text = read(&l.file);
    let parsed = mdshared_app::library::parse(&text, &l.dir.join("library"));
    let entry = parsed
        .entries
        .iter()
        .find(|e| e.title == "Extra")
        .unwrap_or_else(|| panic!("the link is not there: {text}"));
    assert!(entry.sections.is_empty(), "{:?}", entry.sections);
    let section = mdshared_app::library::section_line(&text, &["Money".to_string()]).unwrap();
    assert!(entry.line < section, "above the first section: {text}");
    // The notes the file already listed are untouched.
    assert!(
        text.contains(&format!("- [Taxes 2026]({})", slash(&l.taxes))),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// C1 in the pane: "New note here…" on a group's own row makes the note in the group's own
/// notes, above its first section.
#[test]
fn a_new_note_in_a_groups_own_row_is_written_before_its_first_section() {
    let (mut a, l) = lib("libw-new-group");
    a.library_new_note(&l.file, &[], "Idea");
    let text = read(&l.file);
    assert!(text.contains("- [Idea](Personal/idea.md)"), "{text}");
    assert!(l.dir.join("library/Personal/idea.md").is_file());
    let parsed = mdshared_app::library::parse(&text, &l.dir.join("library"));
    let idea = parsed.entries.iter().find(|e| e.title == "Idea").unwrap();
    assert!(idea.sections.is_empty(), "{:?}", idea.sections);
    let section = mdshared_app::library::section_line(&text, &["Money".to_string()]).unwrap();
    assert!(idea.line < section, "above the first section: {text}");
    assert!(
        text.find("home: Personal").unwrap() < text.find("(Personal/idea.md)").unwrap(),
        "the `home:` line stays above the note: {text}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// C1 in the pane: "Move to…" on a group's own row writes the note in the group's own notes,
/// above its first section, in the same file and in another one.
#[test]
fn a_note_moved_to_a_groups_own_row_goes_before_its_first_section() {
    let (mut a, l) = lib("libw-move-group");
    assert!(
        a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &l.file, &[]),
        "{}",
        toast(&a)
    );
    let text = read(&l.file);
    let parsed = mdshared_app::library::parse(&text, &l.dir.join("library"));
    let taxes = parsed
        .entries
        .iter()
        .find(|e| e.title == "Taxes 2026")
        .unwrap();
    assert!(taxes.sections.is_empty(), "{:?}", taxes.sections);
    let section = mdshared_app::library::section_line(&text, &["Money".to_string()]).unwrap();
    assert!(taxes.line < section, "above the first section: {text}");
    assert!(
        text.contains("- [Last year]"),
        "the other note stays: {text}"
    );

    // Another file's own row, with a section below it.
    let (mut a2, l2) = lib("libw-move-group-two");
    let work = l2.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    assert!(
        a2.library_move(&l2.file, 5, "Taxes 2026", &l2.taxes, &work, &[]),
        "{}",
        toast(&a2)
    );
    let text = read(&work);
    let parsed = mdshared_app::library::parse(&text, &l2.dir.join("library"));
    let taxes = parsed
        .entries
        .iter()
        .find(|e| e.title == "Taxes 2026")
        .unwrap();
    assert!(taxes.sections.is_empty(), "{:?}", taxes.sections);
    assert!(
        taxes.line < mdshared_app::library::section_line(&text, &["Projects".to_string()]).unwrap(),
        "above the first section: {text}"
    );
    let _ = std::fs::remove_dir_all(&l2.dir);
}

/// Which one-shot confirmations of the library stack, and which message replaces (D-257): a
/// moved note and a deleted group come in under the toasts showing; a refusal takes their place.
#[test]
fn a_moved_note_and_a_deleted_group_stack_and_a_refusal_replaces() {
    let (mut a, l) = lib("libw-toast-kinds");
    assert!(
        a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &l.file, &[]),
        "{}",
        toast(&a)
    );
    let line = a.docs.toast_line().expect("a toast for the move");
    assert!(line.stack, "a note moved stacks: {}", line.text);
    assert!(line.text.contains("Personal"), "{}", line.text);

    // A group file of its own, deleted from the pane.
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\nhome: Work\n").unwrap();
    a.library_rows();
    assert!(a.library_delete_file(&work), "{}", toast(&a));
    let line = a.docs.toast_line().expect("a toast for the deletion");
    assert!(line.stack, "a group deleted stacks: {}", line.text);
    assert!(line.text.contains("Work"), "{}", line.text);

    // A file the library folder does not hold: refused, and the refusal replaces.
    let outside = l.dir.join("elsewhere.md");
    std::fs::write(&outside, "# Elsewhere\n").unwrap();
    assert!(!a.library_delete_file(&outside));
    let line = a.docs.toast_line().expect("a toast for the refusal");
    assert!(!line.stack, "a refusal replaces: {}", line.text);
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// The note moved into another file confirms as a toast of its own too (D-257).
#[test]
fn a_note_moved_into_another_file_stacks_its_toast() {
    let (mut a, l) = lib("libw-toast-move-file");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    a.library_rows();
    assert!(
        a.library_move(
            &l.file,
            5,
            "Taxes 2026",
            &l.taxes,
            &work,
            &["Projects".to_string()],
        ),
        "{}",
        toast(&a)
    );
    let line = a.docs.toast_line().expect("a toast for the move");
    assert!(line.stack, "a note moved stacks: {}", line.text);
    assert!(line.text.contains("Work"), "{}", line.text);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_read_only_source_keeps_both_listings_and_explains_why() {
    let (mut a, l) = lib("libw-move-half");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    a.library_rows();
    // The old file is made read-only after the pane read it. The look at the note's line before
    // the new place is written only reads it and passes (audit 4, C12a); the removal's write is
    // refused.
    let mut perms = std::fs::metadata(&l.file).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&l.file, perms.clone()).unwrap();
    let moved = a.library_move(
        &l.file,
        5,
        "Taxes 2026",
        &l.taxes,
        &work,
        &["Projects".to_string()],
    );
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&l.file, perms).unwrap();
    assert!(!moved);
    assert_eq!(
        read(&work),
        format!(
            "# Work\n\n## Projects\n- [Taxes 2026]({})\n",
            slash(&l.taxes)
        ),
        "the destination keeps the inserted listing"
    );
    assert_eq!(read(&l.file), l.text(), "the old place is as it was");
    let said = toast(&a);
    assert!(
        said.contains("is incomplete")
            && said.contains("read-only")
            && said.contains("Check both groups"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_library_file_open_with_unsaved_changes_is_never_written() {
    let (mut a, l) = lib("libw-busy");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    open_now(&mut a, &l.file);
    type_text(&mut a, "x");
    assert!(a.docs.active_doc().unwrap().modified());
    a.library_rows();
    let before = read(&l.file);
    let secs = vec!["Money".to_string()];

    a.library_rename_group(&l.file, "Home");
    a.library_rename_section(&l.file, &secs, "Cash");
    a.library_rename_note(&l.file, 5, &l.taxes, "Tax return");
    a.library_new_section(&l.file, &secs, "Banks");
    a.library_new_note(&l.file, &secs, "Budget");
    a.library_remove_note(&l.file, 5, &l.taxes, "Taxes 2026");
    a.library_set_note_path(&l.file, 5, &l.taxes, &l.last);
    a.library_put(&l.file, &secs);
    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert!(!a.library_move(&work, 1, "x", &l.taxes, &l.file, &secs));
    a.library_rename_file(&l.file, "other");
    assert_eq!(read(&l.file), before, "not a byte of it");
    assert_eq!(read(&work), "# Work\n\n## Projects\n");
    assert!(
        !l.dir.join("library").join("Budget.md").exists(),
        "no note made for a refused link"
    );
    assert!(l.file.exists());
    assert!(toast(&a).contains("not saved"), "{}", toast(&a));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_writer_with_nothing_to_do_writes_nothing_and_says_nothing() {
    let (mut a, l) = lib("libw-none");
    let before = read(&l.file);
    let modified = || std::fs::metadata(&l.file).unwrap().modified().unwrap();
    let stamp = modified();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let secs = |s: &str| vec![s.to_string()];
    // Line 1 is the heading, 2 a blank line: neither is a note.
    a.library_remove_note(&l.file, 1, &l.taxes, "x");
    a.library_remove_note(&l.file, 2, &l.taxes, "x");
    a.library_remove_note(&l.file, 99, &l.taxes, "x");
    a.library_remove_note(&l.file, 0, &l.taxes, "x");
    // Another note's line.
    a.library_rename_note(&l.file, 9, &l.taxes, "Wrong");
    a.library_set_note_path(&l.file, 5, &l.last, &l.taxes);
    // A section that is not written, a name that is not one, the name it has already.
    a.library_rename_section(&l.file, &secs("Nope"), "X");
    a.library_rename_section(&l.file, &secs("Money"), "   ");
    a.library_rename_section(&l.file, &secs("Money"), "Money");
    a.library_rename_group(&l.file, "Personal");
    a.library_new_section(&l.file, &secs("Nope"), "X");
    assert_eq!(read(&l.file), before);
    assert_eq!(
        modified(),
        stamp,
        "not even written again with the same text"
    );
    assert_eq!(toast(&a), "", "quietly");
    // A file with no group heading cannot be renamed by its heading.
    let plain = l.dir.join("library").join("plain.md");
    std::fs::write(&plain, "- just text\n").unwrap();
    a.library_rename_group(&plain, "Named");
    assert_eq!(read(&plain), "- just text\n");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_name_is_used_on_enter_dropped_on_escape_and_used_by_a_click_elsewhere() {
    let (mut a, l) = lib("libw-box");
    // Escape drops it.
    pick(&mut a, LibAct::Rename, 1);
    assert!(a.ui.find_focused && a.ui.field == crate::ui::BarField::Library);
    type_text(&mut a, "Dropped");
    press(&mut a, KeyName::Escape);
    assert!(a.ui.library.edit.is_none() && !a.ui.find_focused);
    assert_eq!(read(&l.file), l.text(), "nothing was written");
    assert_eq!(labels(&a)[1], "Money");

    // Enter uses it.
    pick(&mut a, LibAct::Rename, 1);
    type_text(&mut a, "Kept");
    press(&mut a, KeyName::Enter);
    assert_eq!(labels(&a)[1], "Kept");
    assert!(read(&l.file).contains("## Kept\n"));

    // A click elsewhere uses it too.
    pick(&mut a, LibAct::Rename, 1);
    type_text(&mut a, "Clicked");
    a.compose();
    let open = a
        .hit_rect(Hit::Bar(BarItem::Open))
        .expect("the bar is drawn");
    a.ui.mouse = (open.cx(), open.cy());
    a.left_press();
    assert!(a.ui.library.edit.is_none());
    assert!(read(&l.file).contains("## Clicked\n"), "{}", read(&l.file));

    // An empty name writes nothing, for a rename and for a new one.
    pick(&mut a, LibAct::Rename, 1);
    press(&mut a, KeyName::Backspace);
    press(&mut a, KeyName::Enter);
    pick(&mut a, LibAct::NewSection, 0);
    press(&mut a, KeyName::Enter);
    assert!(read(&l.file).contains("## Clicked\n"));
    assert_eq!(labels(&a).len(), 6);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn the_box_is_gone_when_the_pane_shows_something_else() {
    let (mut a, l) = lib("libw-box-away");
    pick(&mut a, LibAct::Rename, 1);
    a.command(C::ToggleFiles);
    assert!(a.ui.library.edit.is_none() && !a.ui.find_focused);
    assert_eq!(read(&l.file), l.text());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn find_the_file_points_the_link_at_the_file_chosen_and_keeps_its_title() {
    let (mut a, l) = lib("libw-find");
    let moved = l.dir.join("moved").join("taxes-2026.md");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&l.taxes, &moved).unwrap();
    // The pane does not stat the notes by itself; Refresh reads them again.
    assert!(matches!(
        a.ui.library.rows[2].kind,
        Kind::Note { missing: false, .. }
    ));
    a.act(Act::Library(LibAct::Refresh, 0));
    assert!(matches!(
        a.ui.library.rows[2].kind,
        Kind::Note { missing: true, .. }
    ));
    let Kind::Note { line, .. } = a.ui.library.rows[2].kind else {
        unreachable!()
    };
    a.library_set_note_path(&l.file, line, &l.taxes, &moved);
    assert_eq!(
        read(&l.file),
        l.text().replace(&slash(&l.taxes), &slash(&moved))
    );
    assert!(matches!(
        a.ui.library.rows[2].kind,
        Kind::Note { missing: false, .. }
    ));
    assert_eq!(labels(&a)[2], "Taxes 2026");

    // It is offered for a missing note and only then.
    let menu = |a: &App, i: usize| {
        let Kind::Note { .. } = a.ui.library.rows[i].kind else {
            unreachable!()
        };
        crate::overlays::library_row_menu(
            &a.ui.library.rows[i].kind,
            None,
            i,
            true,
            0.0,
            0.0,
            false,
        )
    };
    let find = |m: &mdshared_ui::menu::Menu<Act>| {
        m.items
            .iter()
            .any(|i| i.id == Act::Library(LibAct::FindFile, 2))
    };
    assert!(!find(&menu(&a, 2)));
    std::fs::remove_file(&moved).unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    assert!(find(&menu(&a, 2)));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn renaming_the_library_file_keeps_its_group_and_refuses_a_name_in_use() {
    let (mut a, l) = lib("libw-rename-file");
    let other = l.dir.join("library").join("zeta.md");
    std::fs::write(&other, "# Zeta\n").unwrap();
    a.library_rows();
    pick(&mut a, LibAct::RenameFile, 0);
    assert_eq!(a.ui.library.field.text(), "personal");
    name_it(&mut a, "Aardvark");
    let renamed = l.dir.join("library").join("Aardvark.md");
    assert!(renamed.exists() && !l.file.exists());
    assert_eq!(read(&renamed), l.text(), "the group keeps its heading");
    assert_eq!(labels(&a)[0], "Personal");
    // A name in use is refused.
    pick(&mut a, LibAct::RenameFile, 0);
    name_it(&mut a, "zeta");
    assert!(
        renamed.exists() && toast(&a).contains("already there"),
        "{}",
        toast(&a)
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

// ---- the menus -------------------------------------------------------------------------------

pub(super) fn right_click_at(a: &mut App, x: f32, y: f32) {
    a.compose();
    a.ui.mouse = (x, y);
    a.right_press();
}

#[test]
fn a_right_click_on_a_row_moves_the_pane_to_it_and_opens_its_menu() {
    let (mut a, l) = lib("libm-row");
    a.compose();
    for (i, group_row) in [(0, true), (1, false), (2, false)] {
        let r = a.hit_rect(Hit::LibraryRow(i)).expect("the row is drawn");
        a.ui.popup = None;
        a.ui.library.cursor = None;
        right_click_at(&mut a, r.cx(), r.cy());
        assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryRow(i)), "row {i}");
        assert_eq!(
            a.ui.library.cursor.as_deref(),
            Some(l.file.as_path()),
            "the pane's row is the one under the pointer"
        );
        let menu = a.ui.popup.as_ref().unwrap().root();
        assert_eq!(
            menu.items
                .iter()
                .any(|m| m.id == Act::Library(LibAct::RenameFile, i)),
            group_row,
            "only a group has its file renamed"
        );
        assert!(!a.ui.popup.as_ref().unwrap().cues, "opened by the pointer");
    }
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_right_click_in_the_empty_space_of_the_pane_opens_the_pane_menu_and_so_does_the_plus_button() {
    let (mut a, l) = lib("libm-empty");
    a.compose();
    let pane = a.areas.files.expect("the pane is drawn");
    right_click_at(&mut a, pane.cx(), pane.bottom() - 20.0);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryEmpty));
    a.ui.popup = None;
    // Not over the head, where the switches are.
    right_click_at(&mut a, pane.cx(), pane.y + 8.0);
    assert!(a.ui.popup.is_none());

    a.compose();
    a.activate(Hit::LibraryAdd);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryEmpty));
    a.activate(Hit::LibraryAdd);
    assert!(a.ui.popup.is_none(), "again closes it");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_menu_item_runs_what_it_says_and_a_letter_picks_it() {
    let (mut a, l) = lib("libm-letter");
    a.compose();
    let r = a.hit_rect(Hit::LibraryRow(2)).unwrap();
    right_click_at(&mut a, r.cx(), r.cy());
    // "Remove from the library": its letter is y.
    a.key_pressed(Key::Name(KeyName::Char('y')), Some("y"));
    assert!(a.ui.popup.is_none());
    assert!(!labels(&a).contains(&"Taxes 2026".to_string()));
    assert_eq!(read(&l.file).matches("Taxes").count(), 0);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn the_group_menu_says_where_new_notes_go_and_reads_choose_when_it_does_not() {
    use mdshared_ui::menu::{access_key_of, parse_access};
    let (mut a, l) = lib("libm-home-said");
    let set_home = |a: &App| {
        let row = &a.ui.library.rows[0];
        let menu = crate::overlays::library_row_menu(
            &row.kind,
            row.home.as_deref(),
            0,
            true,
            0.0,
            0.0,
            false,
        );
        let item = menu
            .items
            .iter()
            .find(|i| i.id == Act::Library(LibAct::SetHome, 0))
            .expect("the group offers where its notes go");
        (parse_access(&item.label).text, item.label.clone())
    };
    assert_eq!(
        set_home(&a).0,
        "Choose where new notes go\u{2026}",
        "with no folder it asks for one"
    );
    std::fs::write(
        &l.file,
        l.text()
            .replacen("# Personal\n", "# Personal\nhome: Japan 2025\n", 1),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    let (text, label) = set_home(&a);
    assert_eq!(
        text, "New notes go in: Japan 2025 \u{2014} Change\u{2026}",
        "with a folder it says where the notes go"
    );
    assert_eq!(
        access_key_of(&label),
        Some('g'),
        "the item keeps its own letter: {label:?}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn clearing_the_group_folder_is_offered_only_when_the_group_has_one() {
    let (mut a, l) = lib("libm-home-clear");
    let offered = |a: &App| {
        let row = &a.ui.library.rows[0];
        crate::overlays::library_row_menu(&row.kind, row.home.as_deref(), 0, true, 0.0, 0.0, false)
            .items
            .iter()
            .any(|i| i.id == Act::Library(LibAct::ClearHome, 0))
    };
    assert!(!offered(&a), "nothing to clear, so nothing to offer");
    std::fs::write(
        &l.file,
        l.text()
            .replacen("# Personal\n", "# Personal\nhome: elsewhere\n", 1),
    )
    .unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    assert!(offered(&a), "the folder can be cleared");
    // And clearing it takes the line away, after which it is not offered again.
    pick(&mut a, LibAct::ClearHome, 0);
    assert!(!read(&l.file).contains("home:"), "{}", read(&l.file));
    assert!(!offered(&a));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn the_pane_menus_mark_every_item_with_its_own_letter_and_delete_only_a_library_file() {
    use mdshared_ui::menu::{access_key_of, parse_access};
    let note = |missing: bool| Kind::Note {
        path: PathBuf::from("D:/n.md"),
        missing,
        line: 3,
    };
    let mut menus = Vec::new();
    for can_add in [false, true] {
        for home in [None, Some("work")] {
            for kind in [Kind::Group, Kind::Section, note(false), note(true)] {
                menus.push((
                    format!("{kind:?} {can_add} {home:?}"),
                    crate::overlays::library_row_menu(&kind, home, 1, can_add, 0.0, 0.0, false),
                ));
            }
        }
    }
    for has_file in [false, true] {
        menus.push((
            format!("empty {has_file}"),
            crate::overlays::library_empty_menu(has_file, 0.0, 0.0, false),
        ));
    }
    for (name, menu) in &menus {
        let mut seen = std::collections::HashSet::new();
        for item in &menu.items {
            let key = access_key_of(&item.label)
                .unwrap_or_else(|| panic!("{name}: no key on {:?}", item.label));
            assert!(
                seen.insert(key.to_lowercase().next().unwrap()),
                "{name}: two items with the key {key}: {:?}",
                item.label
            );
            // Nothing deletes a note or a section's file; the one deletion is of the group's
            // own library file, which is the app's index and not a document of the owner's.
            let text = parse_access(&item.label).text.to_lowercase();
            let deletes = text.contains("delete") || text.contains("on disk");
            let library_file = matches!(item.id, Act::Library(LibAct::DeleteFile, _));
            assert!(
                !deletes
                    || (library_file && name.starts_with("Group") && text.contains("library file")),
                "{name}: {text}"
            );
        }
    }
    // What each kind of row offers. The group is the one with a folder: "Clear" is its own.
    let has = |kind: &Kind, home: Option<&str>, op: LibAct| {
        crate::overlays::library_row_menu(kind, home, 1, true, 0.0, 0.0, false)
            .items
            .iter()
            .any(|i| i.id == Act::Library(op, 1))
    };
    for op in [
        LibAct::NewNote,
        LibAct::NewSection,
        LibAct::AddOpen,
        LibAct::SetHome,
        LibAct::ClearHome,
        LibAct::Rename,
        LibAct::RenameFile,
        LibAct::EditFile,
        LibAct::CopyPath,
        LibAct::Reveal,
    ] {
        assert!(has(&Kind::Group, Some("work"), op), "group: {op:?}");
    }
    for op in [
        LibAct::NewNote,
        LibAct::NewSection,
        LibAct::AddOpen,
        LibAct::Rename,
        LibAct::GoToLine,
        LibAct::Remove,
    ] {
        assert!(has(&Kind::Section, None, op), "section: {op:?}");
    }
    for op in [
        LibAct::Open,
        LibAct::OpenOther,
        LibAct::Rename,
        LibAct::MoveTo,
        LibAct::CopyPath,
        LibAct::Reveal,
        LibAct::GoToLine,
        LibAct::Remove,
    ] {
        assert!(has(&note(false), None, op), "note: {op:?}");
    }
    assert!(!has(&note(false), None, LibAct::FindFile) && has(&note(true), None, LibAct::FindFile));
    // The open document is offered only when it can be written.
    let add = crate::overlays::library_row_menu(&Kind::Group, None, 0, false, 0.0, 0.0, false);
    assert!(
        !add.items
            .iter()
            .find(|i| i.id == Act::Library(LibAct::AddOpen, 0))
            .unwrap()
            .enabled
    );
}

#[test]
fn go_to_opens_the_library_file_with_the_caret_on_the_note_or_the_heading() {
    let (mut a, l) = lib("libm-goto");
    open_now(&mut a, &l.file);
    let caret_line = |a: &App| {
        let r = a.docs.active_ready().unwrap();
        r.buffer.line_of(r.view.sel.caret) + 1
    };
    // Row 2 is the note on line 5; row 1 is the heading "Money" on line 3.
    pick(&mut a, LibAct::GoToLine, 2);
    assert_eq!(caret_line(&a), 5);
    pick(&mut a, LibAct::GoToLine, 5);
    assert_eq!(caret_line(&a), 11, "## Trips");
    pick(&mut a, LibAct::GoToLine, 1);
    assert_eq!(caret_line(&a), 3);
    pick(&mut a, LibAct::EditFile, 0);
    assert_eq!(
        a.docs.active_doc().and_then(|d| d.path.clone()).as_deref(),
        Some(l.file.as_path())
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

// ---- the name box draws what is typed ---------------------------------------------------------

/// The box on screen, drawn now: its pixels, to tell one drawing of it from another.
fn box_pixels(a: &mut App) -> Vec<u8> {
    a.compose();
    let f = a
        .hit_rect(Hit::LibraryField)
        .expect("the name box is on screen");
    let s = a.scale;
    let (x0, y0) = ((f.x * s).ceil() as usize + 4, (f.y * s).ceil() as usize + 3);
    let (x1, y1) = (
        ((f.right() * s) as usize).saturating_sub(4),
        ((f.bottom() * s) as usize).saturating_sub(3),
    );
    assert!(x1 > x0 && y1 > y0, "the box has room: {f:?}");
    let w = a.screen.width as usize;
    let mut out = Vec::new();
    for y in y0..y1 {
        out.extend_from_slice(&a.screen.pixels[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    out
}

/// Types in the open box, and checks that the drawing of it follows the text: the typed text
/// is drawn, and not the same as another text or none.
fn assert_box_draws(a: &mut App, what: &str) {
    assert_eq!(
        a.ui.library.field.text(),
        "",
        "{what}: the box starts empty"
    );
    let none = box_pixels(a);
    type_text(a, "Work");
    assert_eq!(
        a.ui.library.field.text(),
        "Work",
        "{what}: the keys reach the box"
    );
    let typed = box_pixels(a);
    assert!(typed != none, "{what}: nothing of what was typed is drawn");
    a.ui.library.field.set_text("Wxrk");
    assert!(
        box_pixels(a) != typed,
        "{what}: the text drawn is not the text typed"
    );
    a.ui.library.field.set_text("Work");
    assert!(
        box_pixels(a) == typed,
        "{what}: the same text draws the same"
    );
}

#[test]
fn a_new_group_box_opened_from_the_menu_draws_what_is_typed() {
    let (mut a, l) = lib("libw-draw-newgroup");
    a.compose();
    let pane = a.areas.files.expect("the pane is drawn");
    right_click_at(&mut a, pane.cx(), pane.bottom() - 20.0);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryEmpty));
    a.key_pressed(Key::Name(KeyName::Char('g')), Some("g"));
    assert!(a.ui.library.edit.is_some(), "New group opens the box");
    assert_box_draws(&mut a, "new group by its letter");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn every_way_of_opening_the_name_box_draws_what_is_typed() {
    for (name, op, row) in [
        ("new group", LibAct::NewGroup, 0),
        ("new section", LibAct::NewSection, 1),
        ("new note", LibAct::NewNote, 1),
        ("new section in a group", LibAct::NewSection, 0),
        ("new note in a group", LibAct::NewNote, 0),
    ] {
        let (mut a, l) = lib("libw-draw-new");
        pick(&mut a, op, row);
        assert_box_draws(&mut a, name);
        let _ = std::fs::remove_dir_all(&l.dir);
    }
    for (name, row, text) in [
        ("rename a group", 0, "Personal"),
        ("rename a section", 1, "Money"),
        ("rename a note", 2, "Taxes 2026"),
    ] {
        let (mut a, l) = lib("libw-draw-rename");
        pick(&mut a, LibAct::Rename, row);
        assert_eq!(a.ui.library.field.text(), text);
        a.ui.library.field.set_text("");
        assert_box_draws(&mut a, name);
        let _ = std::fs::remove_dir_all(&l.dir);
    }
}

#[test]
fn a_new_group_box_in_an_empty_library_draws_what_is_typed() {
    let dir = scratch("libw-draw-empty");
    let mut a = app_in(&dir);
    a.command(C::ToggleLibraryPane);
    assert!(a.ui.library.rows.is_empty());
    pick(&mut a, LibAct::NewGroup, 0);
    assert_box_draws(&mut a, "new group, nothing in the library");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- deleting a library file ------------------------------------------------------------------

#[test]
fn deleting_a_library_file_asks_then_removes_only_that_file_and_reads_the_library_again() {
    let (mut a, l) = lib("libw-delete");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n- [Taxes work](x.md)\n").unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    assert_eq!(labels(&a)[0], "Personal");
    assert!(labels(&a).contains(&"Work".to_string()));

    pick(&mut a, LibAct::DeleteFile, 0);
    assert_eq!(
        a.ui.dialog.as_ref().map(|d| d.kind),
        Some(crate::ui::DialogKind::LibraryDelete)
    );
    assert!(l.file.exists(), "nothing is deleted before the answer");
    // Escape is no.
    press(&mut a, KeyName::Escape);
    assert!(a.ui.dialog.is_none() && l.file.exists());
    assert!(a.ui.library.deleting.is_none());

    pick(&mut a, LibAct::DeleteFile, 0);
    press(&mut a, KeyName::Enter);
    assert!(a.ui.dialog.is_none());
    assert!(!l.file.exists(), "the library file is gone");
    assert!(work.exists(), "another library file is not touched");
    assert_eq!(
        labels(&a),
        vec!["Work", "Taxes work"],
        "the pane read again"
    );
    assert!(
        toast(&a).contains("Personal") && toast(&a).contains("untouched"),
        "{}",
        toast(&a)
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn the_notes_a_deleted_library_file_listed_are_still_on_disk() {
    let (mut a, l) = lib("libw-delete-notes");
    pick(&mut a, LibAct::DeleteFile, 0);
    press(&mut a, KeyName::Enter);
    assert!(!l.file.exists());
    assert_eq!(read(&l.taxes), "# Taxes 2026\n");
    assert_eq!(read(&l.last), "# Last year\n");
    assert!(a.ui.library.rows.is_empty(), "no group is left");
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn release_gate_delete_asks_again_after_a_replacement_or_edit() {
    for replacement in [true, false] {
        let (mut a, l) = lib("delete-revision");
        pick(&mut a, LibAct::DeleteFile, 0);
        if replacement {
            std::fs::rename(&l.file, l.dir.join("before.md")).unwrap();
            std::fs::write(&l.file, l.text()).unwrap();
        } else {
            std::fs::write(&l.file, "# Current group\n").unwrap();
        }
        press(&mut a, KeyName::Enter);
        assert!(
            l.file.is_file(),
            "the old approval cannot delete the current file"
        );
        let body = &a.ui.dialog.as_ref().unwrap().subject;
        assert!(body.contains("The file changed"), "{body}");
        press(&mut a, KeyName::Enter);
        assert!(!l.file.exists(), "the renewed approval can delete it");
    }
}

#[test]
fn release_gate_a_different_alias_cannot_hide_that_a_group_is_a_note() {
    let (mut a, l) = lib("delete-alias-name");
    let alias = l.dir.join("alias.md");
    #[cfg(windows)]
    std::fs::hard_link(&l.file, &alias).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&l.file, &alias).unwrap();
    std::fs::write(
        l.file.with_file_name("links.md"),
        "# Links\n- [Note](../alias.md)\n",
    )
    .unwrap();
    assert!(!a.library_delete_file(&l.file));
    assert!(l.file.is_file());
    assert!(toast(&a).contains("is a note in Links"));
}

#[test]
fn release_gate_unlinked_note_is_kept_after_a_failed_library_write() {
    use super::library_write::between;
    let (mut a, l) = lib("new-note-lost-link");
    let group = l.file.clone();
    between::set(move || between::set(move || std::fs::write(group, "# Changed\n").unwrap()));
    a.library_new_note(&l.file, &[], "Kept");
    let said = toast(&a);
    assert!(
        said.contains("was kept at") && said.contains("kept.md"),
        "{said}"
    );
    assert!(
        std::path::Path::new(
            said.trim_end_matches('.')
                .split("was kept at ")
                .last()
                .unwrap()
        )
        .is_file()
    );
}

#[test]
fn release_gate_a_bomless_utf16_library_group_is_kept_byte_for_byte() {
    let (mut a, l) = lib("group-utf16");
    for encode in [u16::to_le_bytes, u16::to_be_bytes] {
        let bytes: Vec<_> = "# Work\n".encode_utf16().flat_map(encode).collect();
        std::fs::write(&l.file, &bytes).unwrap();
        // A rename can also stop because this fixture has no parseable UTF-8 heading.
        // Test the writer's read guard directly so that independent refusal cannot mask it.
        let why =
            super::library_write::library_text(&l.file).expect_err("the writer rejects NUL text");
        assert!(why.contains("UTF-8"), "{why}");
        a.library_rename_group(&l.file, "New name");
        assert_eq!(std::fs::read(&l.file).unwrap(), bytes);
    }
}

#[cfg(windows)]
#[test]
fn pin_move_reports_when_windows_keeps_the_source_after_the_destination_write() {
    let (mut a, l) = lib("move-locked-destination");
    let work = l.file.with_file_name("work.md");
    std::fs::write(&work, "# Work\n## Projects\n").unwrap();
    // The source can be read but cannot be replaced while another Windows process holds it.
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    let held = std::fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&l.file)
        .unwrap();
    assert!(!a.library_move(
        &l.file,
        5,
        "Taxes 2026",
        &l.taxes,
        &work,
        &["Projects".into()]
    ));
    drop(held);
    assert_eq!(read(&l.file), l.text());
    assert!(read(&work).contains("[Taxes 2026]"), "{}", toast(&a));
    assert!(toast(&a).contains("incomplete"), "{}", toast(&a));
}

#[test]
fn release_known_delete_confirmation_uses_the_current_group_listing() {
    let (mut a, l) = lib("delete-current-listing");
    let old = read(&l.file);
    std::fs::write(&l.file, format!("{old}\n- [New note](new-note.md)\n")).unwrap();
    pick(&mut a, LibAct::DeleteFile, 0);
    let body = &a.ui.dialog.as_ref().unwrap().subject;
    assert!(
        body.contains("lists 3 notes") && body.contains("kept on disk"),
        "{body}"
    );
    assert!(
        body.contains("removes their listings from the library"),
        "{body}"
    );
}

#[test]
fn the_question_about_a_library_file_says_its_name_and_how_many_notes_it_lists() {
    let (mut a, l) = lib("libw-delete-count");
    let none = l.dir.join("library").join("empty.md");
    std::fs::write(&none, "# Empty\n").unwrap();
    let one = l.dir.join("library").join("one.md");
    std::fs::write(&one, format!("# One\n\n- [Taxes](<{}>)\n", slash(&l.taxes))).unwrap();
    a.act(Act::Library(LibAct::Refresh, 0));
    let row_of = |a: &App, name: &str| {
        a.ui.library
            .rows
            .iter()
            .position(|r| r.kind == Kind::Group && r.label == name)
            .unwrap()
    };
    // The last pair is whether the question says where the listed notes stay: a file that lists
    // none says so, and nothing about notes it does not list.
    for (group, file, says, keeps) in [
        ("Personal", "personal.md", "lists 2 notes", true),
        ("One", "one.md", "lists 1 note.", true),
        ("Empty", "empty.md", "lists no notes", false),
    ] {
        let at = row_of(&a, group);
        pick(&mut a, LibAct::DeleteFile, at);
        let body = a.ui.dialog.as_ref().expect("the question").subject.clone();
        assert!(body.contains(group) && body.contains(file), "{body}");
        assert!(body.contains(says), "{group}: {body}");
        assert_eq!(body.contains("kept on disk"), keeps, "{group}: {body}");
        assert!(!body.contains("not touched"), "{body}");
        press(&mut a, KeyName::Escape);
    }
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_library_file_open_with_unsaved_changes_is_not_deleted() {
    let (mut a, l) = lib("libw-delete-busy");
    open_now(&mut a, &l.file);
    type_text(&mut a, "x");
    assert!(a.docs.active_doc().unwrap().modified());
    // The menu item refuses before it asks...
    pick(&mut a, LibAct::DeleteFile, 0);
    assert!(
        a.ui.dialog.is_none(),
        "no question for a file that cannot go"
    );
    assert!(toast(&a).contains("not saved"), "{}", toast(&a));
    // ...and the deletion itself refuses too.
    assert!(!a.library_delete_file(&l.file));
    assert!(l.file.exists());
    assert!(
        read(&l.file).starts_with("# Personal"),
        "not a byte of it changed"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn only_a_markdown_file_directly_in_the_library_folder_is_ever_deleted() {
    let (mut a, l) = lib("libw-delete-outside");
    let library = l.dir.join("library");
    // A Markdown file outside the folder, one in a folder inside it, a file that is not Markdown
    // inside it, and one that is not there.
    let outside = l.dir.join("outside.md");
    std::fs::write(&outside, "# Outside\n").unwrap();
    let deeper = library.join("sub");
    std::fs::create_dir_all(&deeper).unwrap();
    let inner = deeper.join("inner.md");
    std::fs::write(&inner, "# Inner\n").unwrap();
    let text = library.join("readme.txt");
    std::fs::write(&text, "not a library file").unwrap();
    // A path that climbs out of the folder and comes back to a file beside it.
    let climbing = library.join("..").join("outside.md");
    for path in [
        &outside,
        &inner,
        &text,
        &climbing,
        &library.join("gone.md"),
        &library,
    ] {
        assert!(!a.library_delete_file(path), "{path:?}");
        assert!(toast(&a).contains("left alone"), "{path:?}: {}", toast(&a));
    }
    assert!(outside.exists() && inner.exists() && text.exists() && l.file.exists());
    assert!(!a.library_own_file(&outside) && a.library_own_file(&l.file));
    // The same refusal from the menu: a group whose file is not one of the folder's.
    a.docs.library.groups[0].file = outside.clone();
    a.ui.library.build(&a.docs.library);
    pick(&mut a, LibAct::DeleteFile, 0);
    assert!(a.ui.dialog.is_none());
    assert!(outside.exists());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn only_a_group_row_offers_to_delete_a_library_file() {
    let note = Kind::Note {
        path: PathBuf::from("D:/n.md"),
        missing: false,
        line: 3,
    };
    let has = |kind: &Kind| {
        crate::overlays::library_row_menu(kind, None, 1, true, 0.0, 0.0, false)
            .items
            .iter()
            .any(|i| i.id == Act::Library(LibAct::DeleteFile, 1))
    };
    assert!(has(&Kind::Group));
    assert!(!has(&Kind::Section) && !has(&note));
    let empty = crate::overlays::library_empty_menu(true, 0.0, 0.0, false);
    assert!(
        !empty
            .items
            .iter()
            .any(|i| matches!(i.id, Act::Library(LibAct::DeleteFile, _)))
    );
}

/// Audit 4, F12: off Windows the window stays live while the picker of "Find the file…" is
/// open. "Find the file…" on another note meanwhile opens nothing and changes nothing: the
/// answer is written to the link of the note its picker was asked for, never to the other's.
#[cfg(not(windows))]
#[test]
fn find_the_file_writes_the_link_its_picker_was_asked_for() {
    let (mut a, l) = lib("libw-find-target");
    let moved = l.dir.join("moved.md");
    std::fs::write(&moved, "# Last year\n").unwrap();
    // The picker for "Last year" (line 9) is open...
    a.dialog_busy = true;
    let asked = crate::library_pane::Moving {
        file: l.file.clone(),
        line: 9,
        title: "Last year".to_string(),
        note: l.last.clone(),
    };
    // ...when "Find the file…" is chosen on "Taxes 2026" (line 5).
    a.library_find_file(&l.file, 5, "Taxes 2026", &l.taxes);
    assert!(a.dialog_busy, "no second picker");
    a.woken(Wake::Dialog(Picked::LibraryFile(
        asked,
        vec![moved.clone()],
    )));
    let text = read(&l.file);
    let line = |title: &str| {
        text.lines()
            .find(|s| s.starts_with(&format!("- [{title}](")))
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        line("Taxes 2026"),
        format!("- [Taxes 2026]({})", slash(&l.taxes)),
        "{text}"
    );
    assert!(line("Last year").ends_with("moved.md)"), "{text}");
    let _ = std::fs::remove_dir_all(&l.dir);
}

// ---- audit 4: the owner's own files (RB3, F17, F18) --------------------------------------------

/// The names in `dir` that end in `.part`: a temporary a write left behind.
fn temporaries(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".part"))
                .collect()
        })
        .unwrap_or_default()
}

/// Audit 4, RB3 (audit 3 C9): a library write never opens a file of the owner's called
/// `<name>.tmp` (the old write took that name for its temporary, truncated it and renamed it over
/// the library file), and leaves no temporary of its own. The pane's writers and "Add this file"
/// both write this way.
#[test]
fn a_library_write_leaves_the_owners_tmp_file_alone_and_no_temporary_of_its_own() {
    let (mut a, l) = lib("libw-tmp");
    let folder = l.dir.join("library");
    let mine = folder.join("personal.md.tmp");
    std::fs::write(&mine, "words I wrote\n").unwrap();
    pick(&mut a, LibAct::Rename, 0);
    name_it(&mut a, "Home");
    assert_eq!(read(&l.file), l.text().replacen("# Personal", "# Home", 1));
    assert_eq!(
        read(&mine),
        "words I wrote\n",
        "the owner's file is untouched"
    );
    assert!(
        temporaries(&folder).is_empty(),
        "{:?}",
        temporaries(&folder)
    );
    // "Add this file to the notes library".
    let plans = l.dir.join("plans.md");
    std::fs::write(&plans, "# Plans\n").unwrap();
    open_now(&mut a, &plans);
    a.library_put(&l.file, &["Trips".to_string()]);
    assert!(
        read(&l.file).contains(&format!("- [Plans]({})", slash(&plans))),
        "{}",
        read(&l.file)
    );
    assert_eq!(
        read(&mine),
        "words I wrote\n",
        "the owner's file is untouched"
    );
    assert!(
        temporaries(&folder).is_empty(),
        "{:?}",
        temporaries(&folder)
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, F17 (audit 3 C9): a library file that begins with a byte order mark is written by
/// every writer and keeps the mark. Before, the mark hid the group's heading from the writers:
/// "Rename" did nothing without a word, and the first new note dropped the `home:` line it meant
/// to write.
#[test]
fn a_library_file_with_a_byte_order_mark_is_written_and_keeps_it() {
    let (mut a, l) = lib("libw-bom");
    let bom = |t: &str| format!("\u{FEFF}{t}");
    std::fs::write(&l.file, bom(&l.text())).unwrap();
    a.library_rows();
    assert_eq!(labels(&a)[0], "Personal");
    pick(&mut a, LibAct::Rename, 0);
    name_it(&mut a, "Home");
    assert_eq!(
        read(&l.file),
        bom(&l.text().replacen("# Personal", "# Home", 1))
    );
    assert_eq!(labels(&a)[0], "Home");
    // The group has no `home:` line: its first new note writes one.
    pick(&mut a, LibAct::NewNote, 1);
    name_it(&mut a, "Budget");
    let text = read(&l.file);
    assert!(text.starts_with("\u{FEFF}# Home\nhome: Home\n"), "{text:?}");
    assert!(
        text.contains("- [Budget](Home/Money/budget.md)"),
        "{text:?}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, F17 and D3's rule: a library file that is not UTF-8 text (here Windows-1254) is not
/// written back changed, and the toast says why in plain words.
#[test]
fn a_library_file_that_is_not_utf8_is_left_as_it_is_and_the_toast_says_why() {
    let (mut a, l) = lib("libw-cp1254");
    // "# Çağrı" in Windows-1254, and a note under it.
    let mut bytes = b"# \xC7a\xF0r\xFD\n\n".to_vec();
    bytes.extend_from_slice(format!("- [Taxes 2026]({})\n", slash(&l.taxes)).as_bytes());
    std::fs::write(&l.file, &bytes).unwrap();
    a.library_rows();
    pick(&mut a, LibAct::Rename, 0);
    name_it(&mut a, "Home");
    assert_eq!(std::fs::read(&l.file).unwrap(), bytes, "not written back");
    let said = toast(&a);
    assert!(said.contains("is not UTF-8 text"), "{said}");
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, F18: "Edit a library file" in a library that read as empty makes `notes.md` from
/// the template, but never over a `notes.md` that is there: that one is opened as it is.
#[test]
fn edit_a_library_file_never_writes_the_template_over_a_notes_file() {
    let dir = scratch("libw-first-file");
    let folder = dir.join("library");
    let made = super::library::first_library_file(&folder).expect("made");
    assert_eq!(made, folder.join("notes.md"));
    assert_eq!(read(&made), mdshared_app::library::TEMPLATE);
    // One there already, which the read did not list: opened as it is.
    std::fs::write(&made, "# Mine\n").unwrap();
    assert_eq!(
        super::library::first_library_file(&folder).expect("there"),
        made
    );
    assert_eq!(read(&made), "# Mine\n", "not written over");
    // Something by that name that is not a file is refused.
    std::fs::remove_file(&made).unwrap();
    std::fs::create_dir_all(&made).unwrap();
    assert!(super::library::first_library_file(&folder).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, F14: `home: Trip/..` is the library folder whether or not a `Trip` folder is there.
/// With no `Trip`, Linux and macOS keep the `..` in the absolute path, so only its spelling can
/// fold it, which shared `comparable` does (D-165); with one, the disk folds it. A folder beside
/// the library is not the library.
#[test]
fn a_dot_dot_after_a_folder_that_is_not_there_is_folded() {
    let dir = scratch("libw-dot-dot");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let same = super::library_write::same_folder;
    assert!(same(&library.join("Gone").join(".."), &library));
    assert!(same(&library.join("Gone").join("..").join("."), &library));
    assert!(same(
        &library.join("A").join("B").join("..").join(".."),
        &library
    ));
    assert!(!same(&library.join("Gone"), &library));
    assert!(!same(&library.join("..").join("library2"), &library));
    std::fs::create_dir_all(library.join("Trip")).unwrap();
    assert!(same(&library.join("Trip").join(".."), &library));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, RB5: a library file that is UTF-16 behind a UTF-8 byte order
/// mark is refused by the window's writers as a plain UTF-16 one is; one marked UTF-8 alone is
/// read, its mark set aside to be written back.
#[test]
fn the_writers_refuse_a_utf16_file_behind_a_utf8_mark() {
    let dir = scratch("libw-utf16-behind");
    let file = dir.join("Recipes.md");
    let mut bytes = vec![0xEF, 0xBB, 0xBF, 0xFF, 0xFE];
    for u in "# Recipes\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&file, &bytes).unwrap();
    assert!(super::library_write::library_text(&file).is_err());
    std::fs::write(&file, "\u{FEFF}# Recipes\n").unwrap();
    assert_eq!(
        super::library_write::library_text(&file),
        Ok(("# Recipes\n".to_string(), true))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, A F16: every rebuild of the rows goes through `library_build`,
/// not only a finished read. The name box of a new note goes while a row's menu is open below it,
/// so every row under the box moves up one, and the menu closes rather than act on another row.
#[test]
fn a_row_menu_closes_when_the_name_box_above_it_goes() {
    let (mut a, l) = lib("libw-menu-box");
    let money = labels(&a)
        .iter()
        .position(|r| r == "Money")
        .expect("the section");
    pick(&mut a, LibAct::NewNote, money);
    assert!(a.ui.library.edit.is_some(), "the name box is open");
    let at = labels(&a)
        .iter()
        .position(|r| r == "Last year")
        .expect("the note's row");
    a.library_row_menu(at, 0.0, 0.0, false);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryRow(at)));
    a.library_edit_cancel();
    assert_ne!(labels(&a)[at], "Last year", "the rows moved up");
    assert_eq!(
        a.ui.popup_kind(),
        None,
        "the menu is not left on another row"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, A F16: a row's menu left open while the rows are made again from a finished read
/// acted on whatever row then had its index: "Remove from the library" took another note's line
/// out with no question. The menu closes when its row is another; a read that leaves the row
/// where it was keeps it.
#[test]
fn a_row_menu_left_open_closes_when_the_rows_under_it_are_made_again() {
    let (mut a, l) = lib("libw-menu-moved");
    let folder = l.dir.join("library");
    let at = labels(&a)
        .iter()
        .position(|r| r == "Last year")
        .expect("the note's row");
    a.library_row_menu(at, 0.0, 0.0, false);
    assert_eq!(a.ui.popup_kind(), Some(PopupKind::LibraryRow(at)));
    // A note is added under Trips, below it: its row is where it was, and the menu stays.
    let other = l.dir.join("other.md");
    std::fs::write(&other, "# Other\n").unwrap();
    std::fs::write(
        &l.file,
        format!("{}\n- [Other]({})\n", l.text(), slash(&other)),
    )
    .unwrap();
    assert!(a.library_accept(crate::library_pane::read_library(&folder)));
    assert_eq!(labels(&a)[at], "Last year");
    assert_eq!(
        a.ui.popup_kind(),
        Some(PopupKind::LibraryRow(at)),
        "the menu stays"
    );
    // Another program adds a note above it: every row below moves down one.
    let more = l.dir.join("more.md");
    std::fs::write(&more, "# More\n").unwrap();
    let text = std::fs::read_to_string(&l.file).unwrap();
    std::fs::write(
        &l.file,
        text.replacen(
            "## Money\n",
            &format!("## Money\n\n- [More]({})\n", slash(&more)),
            1,
        ),
    )
    .unwrap();
    assert!(a.library_accept(crate::library_pane::read_library(&folder)));
    assert_ne!(labels(&a)[at], "Last year", "the rows moved under the menu");
    assert_eq!(a.ui.popup_kind(), None, "the menu went with its row");
    // So nothing acts on the row that now has its index, and every line is still there.
    let now = std::fs::read_to_string(&l.file).unwrap();
    assert!(
        now.contains("[Last year]") && now.contains("[Taxes 2026]"),
        "{now}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Audit 4, C12a: a move between two files looks at the note's line in its own file before the
/// new place is written. A line number from before that file changed (the pane had not read it
/// again) listed the note in both, with the "half" toast. Now neither file is written, and the
/// toast says why.
#[test]
fn a_move_across_files_by_a_stale_line_writes_neither_file() {
    let (mut a, l) = lib("libw-move-stale");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n\n## Projects\n").unwrap();
    let before = read(&l.file);
    // Line 9 holds "Last year", not "Taxes 2026".
    assert!(!a.library_move(&l.file, 9, "Taxes 2026", &l.taxes, &work, &[]));
    assert_eq!(
        read(&work),
        "# Work\n\n## Projects\n",
        "the new place is not written"
    );
    assert_eq!(read(&l.file), before, "nor the old one");
    let said = toast(&a);
    assert!(
        said.contains("has changed since the pane read it"),
        "{said}"
    );
    // The line that does hold it moves, as before.
    assert!(
        a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]),
        "{}",
        toast(&a)
    );
    assert!(read(&work).contains("[Taxes 2026]"));
    assert!(!read(&l.file).contains("[Taxes 2026]"));
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn a_source_revision_change_refuses_a_move_before_either_write() {
    let (mut a, l) = lib("libw-move-rollback");
    let work = l.dir.join("library").join("work.md");
    let destination = "# Work\r\n\r\n## Projects\r\n";
    std::fs::write(&work, destination).unwrap();
    let changed_source = format!("\n{}", read(&l.file));
    let file = l.file.clone();
    let changed = changed_source.clone();
    super::library_write::between::set(move || std::fs::write(file, changed).unwrap());

    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert_eq!(read(&work), destination);
    assert_eq!(read(&l.file), changed_source);
    assert!(toast(&a).contains("original listing changed"));
}

#[test]
fn a_move_does_not_discard_a_concurrent_title_edit_on_the_source_row() {
    let (mut a, l) = lib("libw-move-concurrent-title");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n").unwrap();
    let changed_source = read(&l.file).replace("[Taxes 2026]", "[Tax records]");
    let file = l.file.clone();
    let changed = changed_source.clone();
    super::library_write::between::set(move || std::fs::write(file, changed).unwrap());

    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert_eq!(read(&l.file), changed_source);
    assert_eq!(read(&work), "# Work\n");
    assert!(toast(&a).contains("original listing changed"));
}

#[test]
fn a_move_leaves_the_source_if_the_reviewed_destination_changes() {
    let (mut a, l) = lib("libw-move-concurrent-destination");
    let work = l.dir.join("library").join("work.md");
    std::fs::write(&work, "# Work\n").unwrap();
    let edited = work.clone();
    super::library_write::between::set(move || std::fs::write(edited, "# Updated Work\n").unwrap());
    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert_eq!(read(&l.file), l.text());
    assert_eq!(read(&work), "# Updated Work\n");
    assert!(toast(&a).contains("destination changed"));
}

/// Review of #53, F5, and #368's opt-in: a note moved into another group's file is written
/// there as it was written, its link kept (`%20`, brackets, angle brackets), not rebuilt from
/// its title and path; at the end of a section and above a note alike.
#[test]
fn a_note_moved_between_groups_is_written_there_as_it_was_written() {
    for above in [false, true] {
        let (mut a, l) = lib(&format!("libw-move-written-{above}"));
        let lib_dir = l.dir.join("library");
        let notes = lib_dir.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("trip plan.md"), "# Trip plan\n").unwrap();
        std::fs::write(notes.join("budget.md"), "# Budget\n").unwrap();
        let written = "[Trip [draft] plan](notes/trip%20plan.md)";
        std::fs::write(&l.file, format!("# Personal\n\n- {written}\n")).unwrap();
        let work = lib_dir.join("work.md");
        std::fs::write(&work, "# Work\n\n- [Budget](notes/budget.md)\n").unwrap();
        a.library_rows();
        let budget = notes.join("budget.md");
        let before = above.then(|| super::library_write::Before {
            line: 3,
            note: &budget,
            section: &[],
        });
        let moved = a.library_move_before(
            &l.file,
            3,
            "Trip [draft] plan",
            &notes.join("trip plan.md"),
            &work,
            &[],
            before,
        );
        assert!(moved, "{}", toast(&a));
        let text = read(&work);
        assert!(text.contains(&format!("- {written}\n")), "{above}: {text}");
        assert!(!read(&l.file).contains("trip"), "{}", read(&l.file));
        let _ = std::fs::remove_dir_all(&l.dir);
    }
}

#[test]
fn pin_library_worker_retries_a_busy_cross_group_edit() {
    use mdshared_app::library::LibraryLock;
    let (mut a, l) = lib("move-busy-worker");
    let root = l.file.parent().unwrap();
    let work = root.join("work.md");
    std::fs::write(&work, "# Work\n").unwrap();
    let lock = LibraryLock::try_acquire(root).unwrap();
    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert_eq!(toast(&a), crate::commands::strings::LIBRARY_WRITE_BUSY);
    assert_eq!(read(&work), "# Work\n");
    assert_eq!(read(&l.file), l.text());

    a.split_background_in_test = true;
    assert!(!a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &work, &[]));
    assert!(
        a.split_job.is_some(),
        "the busy edit stays with the disk worker"
    );
    std::thread::sleep(Duration::from_millis(70));
    assert!(a.split_job.as_ref().unwrap().take().is_none());
    drop(lock);
    let deadline = Instant::now() + Duration::from_secs(8);
    while a.split_job.is_some() {
        assert!(Instant::now() < deadline, "{}", toast(&a));
        a.split_take_written();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(read(&work).contains("[Taxes 2026]"), "{}", toast(&a));
    assert!(!read(&l.file).contains("[Taxes 2026]"));
}

#[test]
fn bounds_group_writer_refuses_an_oversized_input_even_to_shrink_it() {
    use mdshared_app::library::MAX_FILE_BYTES;
    let (mut a, l) = lib("bounds-group-writer");
    let original = l.text();
    let mut large = original.clone();
    large.push_str(&" ".repeat(MAX_FILE_BYTES + 1 - large.len()));
    std::fs::write(&l.file, &large).unwrap();

    let result = a.library_attempt(
        &l.file,
        |_| Some(original),
        |old, new| old.entries == new.entries,
    );

    let super::library_write::Wrote::Refused(why) = result else {
        panic!("the oversized group cannot be rewritten: {result:?}");
    };
    assert!(why.contains("larger than a library file"), "{why}");
    assert_eq!(read(&l.file), large);
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn bounds_go_to_section_leaves_the_caret_alone_when_the_group_grew_too_large() {
    use mdshared_app::library::MAX_FILE_BYTES;
    let (mut a, l) = lib("bounds-go-to-section");
    open_now(&mut a, &l.file);
    let mut large = l.text();
    large.push_str(&" ".repeat(MAX_FILE_BYTES + 1 - large.len()));
    std::fs::write(&l.file, large).unwrap();

    pick(&mut a, LibAct::GoToLine, 1);

    let ready = a.docs.active_ready().unwrap();
    assert_eq!(ready.buffer.line_of(ready.view.sel.caret), 0);
    let _ = std::fs::remove_dir_all(&l.dir);
}

fn check_add_open_size_refusal(size: usize, reason: &str) {
    let (mut a, l) = lib("bounds-add-open");
    let draft = l.dir.join("draft.md");
    std::fs::write(&draft, "# Draft\n").unwrap();
    open_now(&mut a, &draft);
    let original = format!(
        "# Personal\n{}\n",
        " ".repeat(size - "# Personal\n\n".len())
    );
    std::fs::write(&l.file, &original).unwrap();

    pick(&mut a, LibAct::AddOpen, 0);

    let said = toast(&a);
    assert!(
        said.starts_with("Could not add the note to personal.md"),
        "{said}"
    );
    assert!(said.contains(reason), "{said}");
    assert!(said.contains("1024 KB"), "{said}");
    assert_eq!(
        read(&l.file),
        original,
        "the group and its entries are kept"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn bounds_add_open_explains_when_the_group_is_already_too_large() {
    check_add_open_size_refusal(
        mdshared_app::library::MAX_FILE_BYTES + 1,
        "the file is larger",
    );
}

#[test]
fn bounds_add_open_explains_when_the_added_link_would_make_the_group_too_large() {
    check_add_open_size_refusal(
        mdshared_app::library::MAX_FILE_BYTES,
        "the file would be larger",
    );
}

/// Release review 1.8.0, High 5: a file that takes a new note's name between the look for a
/// free name and the write is not written over: the note gets the next name.
#[test]
fn a_new_note_never_replaces_a_file_made_at_its_name_meanwhile() {
    let (mut a, l) = lib("libw-new-note-race");
    let money = l.dir.join("library").join("Personal").join("Money");
    let theirs = money.join("budget.md");
    let (dir, at) = (money.clone(), theirs.clone());
    super::library_write::between::set(move || {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&at, "theirs\n").unwrap();
    });
    a.library_new_note(&l.file, &["Money".to_string()], "Budget");
    assert_eq!(
        read(&theirs),
        "theirs\n",
        "the other program's file is whole"
    );
    assert_eq!(read(&money.join("budget 2.md")), "# Budget\n");
    let text = read(&l.file);
    assert!(
        text.contains("budget%202.md") || text.contains("budget 2.md"),
        "the link names the note that was made: {text}"
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

/// Release review 1.8.0, High 5: renaming a library file never replaces a file made at the new
/// name between the look and the rename: it is refused, and both files are as they were.
#[test]
fn renaming_a_library_file_never_replaces_a_file_made_at_its_name_meanwhile() {
    let (mut a, l) = lib("libw-rename-race");
    let before = read(&l.file);
    let other = l.dir.join("library").join("other.md");
    let at = other.clone();
    super::library_write::between::set(move || std::fs::write(&at, "# Theirs\n").unwrap());
    a.library_rename_file(&l.file, "other");
    assert_eq!(
        read(&other),
        "# Theirs\n",
        "the other program's file is whole"
    );
    assert_eq!(read(&l.file), before, "and the file keeps its name");
    assert!(toast(&a).contains("already there"), "{}", toast(&a));
    // With the name free the rename goes through, to one file under the new name.
    std::fs::remove_file(&other).unwrap();
    a.library_rename_file(&l.file, "other");
    assert_eq!(read(&other), before);
    assert!(!l.file.exists());
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn gap_delete_rechecks_oversize_groups_at_confirmation() {
    let (mut a, l) = lib("gap-delete-oversize");
    pick(&mut a, LibAct::DeleteFile, 0);
    assert!(a.ui.dialog.is_some());
    let folder = l.file.parent().unwrap();
    std::fs::write(
        folder.join("unread.md"),
        vec![b'x'; mdshared_app::library::MAX_FILE_BYTES + 1],
    )
    .unwrap();
    press(&mut a, KeyName::Enter);
    assert_eq!(read(&l.file), l.text());
    assert!(toast(&a).contains("checked in full"));
}

#[test]
fn gap_delete_rechecks_omitted_groups_at_confirmation() {
    let (mut a, l) = lib("gap-delete-omitted");
    pick(&mut a, LibAct::DeleteFile, 0);
    assert!(a.ui.dialog.is_some());
    let folder = l.file.parent().unwrap();
    for i in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(folder.join(format!("z{i:03}.md")), "# Group\n").unwrap();
    }
    press(&mut a, KeyName::Enter);
    assert_eq!(read(&l.file), l.text());
    assert!(toast(&a).contains("checked in full"));
}

#[test]
fn gap_case_rename_uses_disk_identity_and_preserves_existing_files() {
    let dir = scratch("gap-case-rename");
    // A Windows test machine can provide an empty NTFS directory with per-directory case
    // sensitivity enabled. Run the same command there and on the default filesystem.
    let mut roots = vec![dir.clone()];
    if let Some(base) = std::env::var_os("MDEDIT_CASE_TEST_DIR") {
        roots.push(PathBuf::from(base).join(dir.file_name().unwrap()));
    }
    for (n, root) in roots.iter().enumerate() {
        let library = root.join("library");
        std::fs::create_dir_all(&library).unwrap();
        let source = library.join("personal.md");
        let to = library.join("PERSONAL.md");
        let before = "# Personal\n";
        std::fs::write(&source, before).unwrap();
        let mut a = app_in(root);
        a.command(C::ToggleLibraryPane);
        match std::fs::File::create_new(&to) {
            Ok(mut other) => {
                use std::io::Write;
                other.write_all(b"# Other file\n").unwrap();
                drop(other);
                assert!(!crate::docs::same_file_identity(&source, &to).unwrap());
                a.library_rename_file(&source, "PERSONAL");
                assert_eq!(read(&source), before);
                assert_eq!(read(&to), "# Other file\n");
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                assert_eq!(n, 0, "the supplied test filesystem must distinguish case");
                assert!(crate::docs::same_file_identity(&source, &to).unwrap());
                a.library_rename_file(&source, "PERSONAL");
                assert!(
                    std::fs::read_dir(to.parent().unwrap())
                        .unwrap()
                        .any(|e| e.unwrap().file_name() == "PERSONAL.md")
                );
                assert_eq!(read(&to), before);
            }
            Err(e) => panic!("could not set up rename: {e}"),
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn gap_delete_refuses_a_group_with_a_hidden_entry() {
    let (mut a, l) = lib("gap-delete-entry-cap");
    let group = l.file.with_file_name("other.md");
    let full = "- <elsewhere.md>\n".repeat(mdshared_app::library::MAX_ENTRIES);
    std::fs::write(&group, &full).unwrap();
    pick(&mut a, LibAct::DeleteFile, 0);
    assert!(a.ui.dialog.is_some(), "an exactly full group is readable");
    std::fs::write(group, format!("{full}- <personal.md>\n")).unwrap();
    press(&mut a, KeyName::Enter);
    assert_eq!(read(&l.file), l.text());
    assert!(toast(&a).contains("checked in full"));
}

#[test]
fn moving_a_listing_between_case_distinct_groups_uses_both_files() {
    use std::io::Write;
    let (mut a, l) = lib("libw-case-groups");
    let library = l.dir.join("library");
    let upper = library.join("Work.md");
    let lower = library.join("work.md");
    let note = library.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    std::fs::write(&upper, "# Upper\n- [Note](note.md)\n").unwrap();
    let Ok(mut file) = std::fs::File::create_new(&lower) else {
        return;
    };
    file.write_all(b"# Lower\n").unwrap();
    drop(file);
    assert!(
        a.library_move_before(&upper, 2, "Note", &note, &lower, &[], None),
        "{}",
        toast(&a)
    );
    assert!(!read(&upper).contains("note.md"));
    assert!(read(&lower).contains("[Note](note.md)"));
}

#[test]
fn a_listing_move_checks_and_writes_on_the_worker() {
    let (mut a, l) = lib("libw-move-worker");
    a.split_background_in_test = true;
    a.library_move(&l.file, 5, "Taxes 2026", &l.taxes, &l.file, &[]);
    assert!(a.split_job.is_some());
    let until = Instant::now() + std::time::Duration::from_secs(8);
    while a.split_job.is_some() {
        assert!(Instant::now() < until);
        a.split_take_written();
        std::thread::yield_now();
    }
    let parsed = mdshared_app::library::parse(&read(&l.file), &l.dir.join("library"));
    assert!(
        parsed
            .entries
            .iter()
            .any(|e| e.title == "Taxes 2026" && e.sections.is_empty())
    );
    let _ = std::fs::remove_dir_all(&l.dir);
}

#[test]
fn r11_row_menu_checks_add_open_availability_only_on_the_worker() {
    let (mut a, l) = lib("row-menu-add-worker");
    let open = l.dir.join("unlisted.md");
    std::fs::write(&open, "# Unlisted\n").unwrap();
    open_now(&mut a, &open);
    a.split_background_in_test = true;
    a.library_row_menu(0, 20.0, 20.0, false);
    let enabled = |a: &App| {
        a.ui.popup
            .as_ref()
            .unwrap()
            .root()
            .items
            .iter()
            .find(|item| item.id == Act::Library(LibAct::AddOpen, 0))
            .unwrap()
            .enabled
    };
    assert!(!enabled(&a));
    let apply = a
        .workflow_reads
        .pop()
        .expect("the availability worker")
        .1
        .wait()
        .unwrap();
    apply(&mut a);
    assert!(enabled(&a));
}

#[test]
fn r11_move_to_picker_loads_its_destinations_on_a_worker() {
    let (mut a, l) = lib("move-to-picker-worker");
    let file = l.file.with_file_name("brand-new.md");
    std::fs::write(&file, "# Brand new\n").unwrap();
    a.split_background_in_test = true;
    pick(&mut a, LibAct::MoveTo, 2);
    assert!(a.ui.library.moving.is_none());
    let deliver = a
        .workflow_reads
        .pop()
        .expect("the picker worker")
        .1
        .wait()
        .unwrap();
    deliver(&mut a);
    assert!(a.ui.library.moving.is_some());
    assert!(a.docs.library.groups.iter().any(|group| group.file == file));
}

#[test]
fn r11_library_snapshot_already_excludes_groups_listed_as_notes() {
    let (mut a, l) = lib("library-filter-before-delivery");
    let listed = l.file.with_file_name("a-note.md");
    std::fs::write(&listed, "# Just a note\n").unwrap();
    std::fs::write(&l.file, format!("{}\n- [Note](a-note.md)\n", l.text())).unwrap();
    let dir = l.file.parent().unwrap().to_owned();
    let read = std::thread::spawn(move || crate::library_pane::read_library_now(&dir))
        .join()
        .unwrap();
    assert_eq!(read.library.groups.len(), 1);
    a.library_hold_read(read);
    assert_eq!(a.docs.library.groups.len(), 1);
}

#[test]
fn r12_go_to_line_cannot_activate_a_group_after_newer_navigation() {
    let (mut a, l) = lib("go-to-line-navigation");
    open_now(&mut a, &l.taxes);
    open_now(&mut a, &l.last);
    let earlier = a.docs.active().unwrap();
    a.split_background_in_test = true;
    pick(&mut a, LibAct::GoToLine, 1);
    let deliver = a
        .workflow_reads
        .pop()
        .expect("line worker")
        .1
        .wait()
        .unwrap();
    a.docs.activate(0);
    a.docs.activate(earlier);
    deliver(&mut a);
    assert_eq!(a.docs.active(), Some(earlier));
    assert!(
        a.docs
            .tabs
            .iter()
            .all(|doc| doc.path.as_ref() != Some(&l.file))
    );
}

#[test]
fn r12_move_picker_is_discarded_after_a_newer_selection() {
    let (mut a, _) = lib("move-picker-selection");
    a.split_background_in_test = true;
    pick(&mut a, LibAct::MoveTo, 2);
    let deliver = a
        .workflow_reads
        .pop()
        .expect("picker worker")
        .1
        .wait()
        .unwrap();
    a.ui.library.set_cur(4);
    a.ui.library.set_cur(2);
    deliver(&mut a);
    assert!(a.palette.open.is_none() && a.ui.library.moving.is_none());
}

#[test]
fn r12_adding_the_open_file_writes_and_refreshes_on_the_library_worker() {
    let (mut a, l) = lib("add-open-worker");
    let path = l.dir.join("Unlisted.md");
    std::fs::write(&path, "# New note\n").unwrap();
    open_now(&mut a, &path);
    a.split_background_in_test = true;
    pick(&mut a, LibAct::AddOpen, 0);
    assert!(a.disk_busy());
    assert_eq!(a.docs.library.entries().count(), 2);
    let wait = Instant::now() + Duration::from_secs(5);
    while a.disk_busy() && Instant::now() < wait {
        a.woken(Wake::SplitWritten);
        std::thread::yield_now();
    }
    assert!(!a.disk_busy());
    assert!(read(&l.file).contains("New note"));
    assert_eq!(a.docs.library.entries().count(), 3);
}

#[test]
fn r13_go_to_line_cannot_preempt_same_tab_result_navigation() {
    let (mut a, l) = lib("go-to-line-new-search-result");
    let current = open_now(&mut a, &l.taxes);
    a.split_background_in_test = true;
    pick(&mut a, LibAct::GoToLine, 1);
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    // Search-result delivery uses this entry point after activating the already-active tab.
    a.docs.select_in(current, 1..3, None);
    deliver(&mut a);
    assert_eq!(a.docs.active(), Some(current));
    assert_eq!(a.docs.active_ready().unwrap().view.sel.range(), 1..3);
}

#[test]
fn r13_add_to_library_and_palette_load_their_snapshots_on_workers() {
    let (mut a, l) = lib("palette-library-worker");
    let path = l.dir.join("New.md");
    std::fs::write(&path, "# New").unwrap();
    open_now(&mut a, &path);
    a.split_background_in_test = true;
    a.library_add();
    assert!(
        a.palette.open.is_none(),
        "the Add picker is waiting for the worker"
    );
    let (lane, job) = a.workflow_reads.pop().unwrap();
    assert!(lane == super::disk_scan::ReadLane::PaletteLibrary);
    job.wait().unwrap()(&mut a);
    assert!(a.palette.open.is_some());
    a.close_palette();
    a.open_palette(">");
    assert!(a.palette.open.is_some());
    assert!(
        a.workflow_reads
            .iter()
            .any(|(lane, _)| { *lane == super::disk_scan::ReadLane::PaletteLibrary })
    );
}

#[test]
fn r14_add_picker_does_not_replace_a_newer_palette() {
    let (mut a, l) = lib("add-late-picker");
    let note = l.dir.join("New.md");
    std::fs::write(&note, "# A").unwrap();
    open_now(&mut a, &note);
    a.split_background_in_test = true;
    a.library_add();
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    a.open_languages();
    let serial = a.palette.open.as_ref().unwrap().serial;
    deliver(&mut a);
    assert_eq!(a.palette.open.as_ref().unwrap().serial, serial);
}

#[test]
fn r14_add_destination_uses_the_original_tab_after_an_open() {
    let (mut a, l) = lib("add-picker-tab");
    let note = l.dir.join("Original.md");
    let newer = l.dir.join("Newer.md");
    std::fs::write(&note, "# Original").unwrap();
    std::fs::write(&newer, "# Newer").unwrap();
    open_now(&mut a, &note);
    a.library_add();
    let target = a.palette.open.as_ref().unwrap().target(0).unwrap().clone();
    open_now(&mut a, &newer);
    a.run_target(target);
    let text = read(&l.file);
    assert!(text.contains("[Original]"));
    assert!(!text.contains("[Newer]"));
}
