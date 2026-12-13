//! File them names a copy from its title (work plan phase 5, item 3): on "Copy them in" and
//! "Move them in" the copy takes its name from the title the model gave, or the owner typed with
//! F2; never on "Link them". Run against the AI tests' engine (`ai_tests`): COPYNAMES titles
//! `bread.md` "!!!" and `pasta.md` "Fresh pasta for Sunday", COPYTWINS gives both one title.

use super::ai_tests::{engine, wait};
use super::files_tests::{app, scratch, type_text};
use super::*;
use crate::keys::{Key, KeyName};
use crate::task_ui::{CopyName, DestChoice, Hit, TaskKind};
use mdedit_core::ai::Connection;
use mdedit_core::prefs::FilesGo;
use mdedit_core::runs;

/// File them over `bread.md` and `pasta.md` with the AI on, a group "Recipes" made and chosen,
/// THE FILES on `go`, and the model asked with `instruction`: the app and the scratch folder,
/// once the plan is in.
fn planned(tag: &str, go: FilesGo, instruction: &str) -> (App, PathBuf) {
    planned_into(&scratch(tag), go, instruction)
}

/// [`planned`] into the folder `dir`, which may already hold what a test put there.
fn planned_into(dir: &Path, go: FilesGo, instruction: &str) -> (App, PathBuf) {
    planned_files(dir, go, instruction, "pasta.md")
}

fn planned_files(dir: &Path, go: FilesGo, instruction: &str, second: &str) -> (App, PathBuf) {
    engine();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let bread = dir.join("bread.md");
    std::fs::write(&bread, "# Bread\n\nBake it.\n").expect("bread");
    let pasta = dir.join(second);
    std::fs::write(&pasta, "# Pasta\n\nBoil it.\n").expect("pasta");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    a.docs.prefs.ai_files = go;
    a.task_open(TaskKind::File, vec![bread, pasta]);
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.files_go = go;
        s.dest = DestChoice::New("Recipes".to_string());
        s.new_group = Some(mdshared_ui::textfield::TextField::new());
        s.new_group.as_mut().expect("field").set_text("Recipes");
    }
    a.task_new_group_commit();
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text(instruction);
    }
    a.task_run();
    wait(&mut a, |a| a.task.as_ref().is_some_and(|s| s.planned));
    a.compose();
    (a, dir.to_path_buf())
}

/// The place of the file called `name` in the window.
fn row(a: &App, name: &str) -> usize {
    let s = a.task.as_ref().expect("the window");
    s.files
        .iter()
        .position(|f| f.name == name)
        .expect("the file's row")
}

/// The folder the plan's copies go to.
fn pasta_folder(dir: &Path) -> PathBuf {
    dir.join("library").join("Recipes").join("Pasta")
}

/// The pointer on the drawn rectangle of `hit`.
fn point_at(a: &mut App, hit: Hit) {
    a.compose();
    let at = a.task.as_ref().and_then(|s| {
        s.hits
            .iter()
            .rev()
            .find(|(h, _)| *h == hit)
            .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
    });
    let (x, y) = at.expect("drawn");
    a.ui.mouse = (x, y);
    a.task_pointer(x, y);
}

fn key(a: &mut App, name: KeyName) {
    a.key_pressed(Key::Name(name), None);
}

/// The copy is named from the model's title and keeps the file's extension; the row says the
/// name before anything is written; the line, the record and undo name the copy by it.
#[test]
fn a_copy_takes_its_name_from_the_model_s_title_and_undo_takes_it_away() {
    let (mut a, dir) = planned("names-copy", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    let s = a.task.as_ref().expect("the window");
    let name = "fresh-pasta-for-sunday.md".to_string();
    assert_eq!(s.copy_name(pasta), &CopyName::Named(name.clone()));
    assert_eq!(
        crate::task_ui::copy_name_note(s.copy_name(pasta)).as_deref(),
        Some("as fresh-pasta-for-sunday.md"),
        "the row says the name before anything is written"
    );
    assert!(
        !pasta_folder(&dir).exists(),
        "nothing is written by the plan"
    );
    a.task_act(Hit::Primary);
    assert!(
        a.task.is_none(),
        "written: {}",
        a.docs.toast(Instant::now()).unwrap_or_default()
    );
    let copy = pasta_folder(&dir).join(&name);
    assert_eq!(
        std::fs::read_to_string(&copy).expect("the copy"),
        "# Pasta\n\nBoil it.\n"
    );
    assert!(
        !pasta_folder(&dir).join("pasta.md").exists(),
        "no copy under the old name"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("pasta.md")).expect("the original"),
        "# Pasta\n\nBoil it.\n"
    );
    let library = dir.join("library");
    let group = std::fs::read_to_string(library.join("Recipes.md")).expect("the group");
    assert!(
        group.contains("Pasta/fresh-pasta-for-sunday.md"),
        "the line leads to the copy: {group}"
    );
    let run = runs::list(&library).remove(0);
    assert!(
        run.record
            .copied
            .iter()
            .any(|c| mdshared_app::paths::same_path(&c.path, &copy)),
        "the record names the copy by its name: {:?}",
        run.record.copied
    );
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.run_undo_for_test(run.path);
    assert!(!copy.exists(), "undo takes the named copy away");
    assert!(dir.join("pasta.md").is_file(), "and leaves the original");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A title that gives no file name (only punctuation) leaves the file its own name, and its row
/// says so.
#[test]
fn a_title_that_gives_no_name_leaves_the_copy_its_own_and_the_row_says_so() {
    let (mut a, dir) = planned("names-none", FilesGo::Copy, "COPYNAMES");
    let bread = row(&a, "bread.md");
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.files[bread].title.as_deref(), Some("!!!"));
    assert_eq!(s.copy_name(bread), &CopyName::NoName);
    assert_eq!(
        crate::task_ui::copy_name_note(s.copy_name(bread)).as_deref(),
        Some("under its own name: the title gives no file name")
    );
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    assert_eq!(
        std::fs::read_to_string(pasta_folder(&dir).join("bread.md")).expect("its own name"),
        "# Bread\n\nBake it.\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Link them" names nothing: the line leads to the file where it lies, and nothing is copied.
#[test]
fn link_them_names_no_copy() {
    let (mut a, dir) = planned("names-link", FilesGo::Link, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.copy_name(pasta), &CopyName::Own);
    assert!(s.copy_names.is_empty());
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    assert!(
        !dir.join("library").join("Recipes").exists(),
        "nothing copied"
    );
    let group = std::fs::read_to_string(dir.join("library").join("Recipes.md")).expect("the group");
    assert!(group.contains("Fresh pasta for Sunday"), "{group}");
    assert!(!group.contains("fresh-pasta"), "{group}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Moving one in: the copy is named from the title, the original goes, and undo puts it back
/// under its own name.
#[test]
fn a_move_names_the_copy_and_undo_puts_the_original_back_as_it_was() {
    let (mut a, dir) = planned("names-move", FilesGo::Move, "COPYNAMES");
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    let copy = pasta_folder(&dir).join("fresh-pasta-for-sunday.md");
    assert!(copy.is_file(), "the named copy");
    assert!(!dir.join("pasta.md").exists(), "the original went");
    let library = dir.join("library");
    let run = runs::list(&library).remove(0);
    a.run_undo_for_test(run.path);
    assert_eq!(
        std::fs::read_to_string(dir.join("pasta.md")).expect("put back"),
        "# Pasta\n\nBoil it.\n"
    );
    assert!(!copy.exists(), "the copy goes");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_enter_keeps_a_title_edit_without_sending_again() {
    let (mut a, _) = planned("enter-title", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "Lasagne");
    let sent = a.task_sent.requests;
    let enter = Key::Name(KeyName::Enter);
    a.key_event(enter.clone(), None, false);
    let s = a.task.as_ref().expect("the window");
    assert!(s.title_edit.is_none());
    assert_eq!(s.files[pasta].title.as_deref(), Some("Lasagne"));
    assert_eq!(a.task_sent.requests, sent);
    a.key_event(enter.clone(), None, true);
    assert_eq!(a.task_sent.requests, sent);
    a.key_event(enter, None, false);
    assert_eq!(a.task_sent.requests, sent + 1);
}

/// F2 on a row types its title anew: Escape leaves it as it was, Enter keeps what was typed and
/// the copy's name follows; an empty title gives the file its own title and its own name back.
#[test]
fn f2_types_a_title_and_the_copy_s_name_follows_it() {
    let (mut a, dir) = planned("names-f2", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    let s = a.task.as_ref().expect("the window");
    let edit = s.title_edit.as_ref().expect("F2 opens the title");
    assert_eq!(edit.row, pasta);
    assert_eq!(edit.field.text(), "Fresh pasta for Sunday");
    assert_eq!(s.focus, crate::task_ui::Focus::Title);
    type_text(&mut a, "Lasagne");
    key(&mut a, KeyName::Escape);
    let s = a
        .task
        .as_ref()
        .expect("Escape leaves the title, not the window");
    assert!(s.title_edit.is_none());
    assert_eq!(
        s.files[pasta].title.as_deref(),
        Some("Fresh pasta for Sunday")
    );
    // Enter keeps it.
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "Lasagne al forno");
    key(&mut a, KeyName::Enter);
    let s = a.task.as_ref().expect("the window");
    assert!(s.title_edit.is_none());
    assert!(s.asking.is_none(), "Enter in the title asks nothing");
    assert_eq!(s.files[pasta].title.as_deref(), Some("Lasagne al forno"));
    assert_eq!(
        s.copy_name(pasta),
        &CopyName::Named("lasagne-al-forno.md".to_string())
    );
    // Nothing typed: the file's own title and its own name.
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    key(&mut a, KeyName::Delete);
    key(&mut a, KeyName::Enter);
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.files[pasta].title.as_deref(),
        Some("Pasta"),
        "its heading"
    );
    assert_eq!(s.copy_name(pasta), &CopyName::Own);
    // Typed again, then written: the copy has the typed name.
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "Sunday pasta");
    key(&mut a, KeyName::Enter);
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    assert!(pasta_folder(&dir).join("sunday-pasta.md").is_file());
    let group = std::fs::read_to_string(dir.join("library").join("Recipes.md")).expect("the group");
    assert!(
        group.contains("[Sunday pasta]"),
        "the line's label too: {group}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A click on a row's title opens the same field as F2; a press beside it leaves the title.
#[test]
fn a_click_on_the_title_types_it_and_a_press_beside_leaves_it() {
    let (mut a, dir) = planned("names-click", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::Title(pasta));
    a.task_press();
    a.task_release();
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.title_edit.as_ref().map(|e| e.row), Some(pasta));
    // The field is drawn, and takes a drag as the window's other fields do.
    point_at(&mut a, Hit::TitleField);
    let s = a.task.as_ref().expect("the window");
    assert!(
        s.field_area(crate::task_ui::Focus::Title).is_some(),
        "wired as a field"
    );
    point_at(&mut a, Hit::Field);
    a.task_press();
    a.task_release();
    let s = a.task.as_ref().expect("the window");
    assert!(s.title_edit.is_none(), "a press beside leaves it");
    assert_eq!(
        s.files[pasta].title.as_deref(),
        Some("Fresh pasta for Sunday")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name a file in the folder has is refused on its row, with the reason, and never written
/// over: the row is not written, and F2 renames it free.
#[test]
fn a_name_the_folder_has_is_refused_on_its_row_and_never_written_over() {
    let dir = scratch("names-taken-folder");
    let folder = pasta_folder(&dir);
    std::fs::create_dir_all(&folder).expect("the folder");
    let theirs = folder.join("fresh-pasta-for-sunday.md");
    std::fs::write(&theirs, "someone else's\n").expect("theirs");
    let (mut a, dir) = planned_into(&dir, FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    let s = a.task.as_ref().expect("the window");
    let why = s.reason_of(pasta).expect("refused");
    assert!(
        why.contains("a file named fresh-pasta-for-sunday.md is in the folder")
            && why.contains("F2 renames it"),
        "{why}"
    );
    assert!(!s.to_write().contains(&pasta), "the row is not written");
    // A click does not take its tick off and its refusal with it.
    a.task_act(Hit::File(pasta));
    let s = a.task.as_ref().expect("open");
    assert!(s.files[pasta].ticked && s.reason_of(pasta).is_some());
    assert!(!s.to_write().contains(&pasta));
    a.task_act(Hit::Primary);
    assert!(a.task.is_none(), "the other row is written");
    assert_eq!(
        std::fs::read_to_string(&theirs).expect("theirs"),
        "someone else's\n",
        "never written over"
    );
    assert!(!folder.join("pasta.md").exists() && !folder.join("pasta-2.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two rows whose titles make one name: the later is refused, naming the earlier; unticking the
/// earlier frees the name, and F2 can rename the later.
#[test]
fn a_name_an_earlier_row_takes_is_refused_until_it_is_free() {
    let (mut a, dir) = planned("names-twins", FilesGo::Copy, "COPYTWINS");
    let (bread, pasta) = (row(&a, "bread.md"), row(&a, "pasta.md"));
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.copy_name(bread),
        &CopyName::Named("fresh-pasta.md".into())
    );
    let why = s.reason_of(pasta).expect("the second is refused");
    assert!(why.contains("bread.md's copy"), "{why}");
    a.task_act(Hit::File(bread));
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.copy_name(pasta),
        &CopyName::Named("fresh-pasta.md".into())
    );
    assert_eq!(s.to_write(), vec![pasta]);
    a.task_act(Hit::File(bread));
    assert!(a.task.as_ref().expect("open").reason_of(pasta).is_some());
    // F2 with the pointer on no row renames the refused one.
    a.ui.mouse = (1.0, 1.0);
    a.task_pointer(1.0, 1.0);
    if let Some(s) = a.task.as_mut() {
        s.title_row = None;
    }
    key(&mut a, KeyName::F(2));
    assert_eq!(
        a.task
            .as_ref()
            .and_then(|s| s.title_edit.as_ref())
            .map(|e| e.row),
        Some(pasta)
    );
    type_text(&mut a, "Pasta sauce");
    key(&mut a, KeyName::Enter);
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    assert!(pasta_folder(&dir).join("fresh-pasta.md").is_file());
    assert_eq!(
        std::fs::read_to_string(pasta_folder(&dir).join("pasta-sauce.md")).expect("renamed"),
        "# Pasta\n\nBoil it.\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name taken after the plan was drawn stops the write: nothing is written, and the row says
/// why.
#[test]
fn a_name_taken_after_the_plan_stops_the_write() {
    let (mut a, dir) = planned("names-taken-late", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    std::fs::create_dir_all(pasta_folder(&dir)).expect("folder");
    let theirs = pasta_folder(&dir).join("fresh-pasta-for-sunday.md");
    std::fs::write(&theirs, "made since\n").expect("theirs");
    a.task_act(Hit::Primary);
    let s = a.task.as_ref().expect("the window stays");
    assert_eq!(s.notice.as_deref(), Some(crate::task_ui::NAMES_CHANGED));
    assert!(s.reason_of(pasta).is_some());
    assert!(
        !pasta_folder(&dir).join("bread.md").exists(),
        "nothing written"
    );
    assert_eq!(
        std::fs::read_to_string(&theirs).expect("theirs"),
        "made since\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing more is sent for the names: the request is the same whatever THE FILES says.
#[test]
fn nothing_more_is_sent_for_the_names() {
    let (mut a, dir) = planned("names-sent", FilesGo::Copy, "COPYNAMES");
    let sent = |a: &mut App, go: FilesGo| {
        if let Some(s) = a.task.as_mut() {
            s.files_go = go;
            s.planned = false;
        }
        a.task_request_text().expect("the request")
    };
    let copy = sent(&mut a, FilesGo::Copy);
    let link = sent(&mut a, FilesGo::Link);
    assert_eq!(copy, link);
    assert!(!copy.contains("file name") && !copy.contains("fresh-pasta"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The whole pixels of file `i`'s row, as the window last drew them.
fn row_pixels(a: &App, i: usize) -> Vec<u8> {
    let (_, r) = a
        .task
        .as_ref()
        .expect("open")
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::File(i))
        .copied()
        .expect("the row was drawn");
    let w = a.screen.width as usize;
    let s = a.scale;
    let (y0, y1) = ((r.y * s) as usize, (r.bottom() * s) as usize);
    let (x0, x1) = ((r.x * s) as usize, (r.right() * s) as usize);
    let mut out = Vec::new();
    for y in y0..y1 {
        let at = (y * w + x0) * 4;
        out.extend_from_slice(&a.screen.pixels[at..at + (x1 - x0) * 4]);
    }
    out
}

/// The row draws the name: its pixels differ from the same row whose copy keeps its own name,
/// and the row above it, which keeps its own, is drawn the same both times.
#[test]
fn the_row_draws_the_copy_s_name() {
    let (mut a, dir) = planned("names-drawn", FilesGo::Copy, "COPYNAMES");
    let (bread, pasta) = (row(&a, "bread.md"), row(&a, "pasta.md"));
    a.compose();
    let (named, other) = (row_pixels(&a, pasta), row_pixels(&a, bread));
    if let Some(s) = a.task.as_mut() {
        s.files[pasta].title_names = false;
        s.refresh_copy_names();
        assert_eq!(s.copy_name(pasta), &CopyName::Own);
    }
    a.compose();
    assert_ne!(row_pixels(&a, pasta), named, "the name is drawn on the row");
    assert_eq!(row_pixels(&a, bread), other);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A model's title of only spaces is no title: the copy keeps the file's own name, and the row
/// says so.
#[test]
fn an_empty_title_leaves_the_copy_its_own_name_and_the_row_says_so() {
    let (mut a, dir) = planned("names-empty", FilesGo::Copy, "COPYEMPTY");
    let bread = row(&a, "bread.md");
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.files[bread].title, None);
    assert_eq!(s.copy_name(bread), &CopyName::NoName);
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    assert!(
        pasta_folder(&dir).join("bread.md").is_file(),
        "its own name"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dotted_title_keeps_readme_extensionless() {
    let dir = scratch("names-readme");
    let (mut a, dir) = planned_files(&dir, FilesGo::Copy, "COPYREADME", "README");
    let readme = row(&a, "README");
    let s = a.task.as_ref().expect("the plan");
    assert_eq!(s.copy_name(readme), &CopyName::Named("release-1-2".into()));
    a.task_act(Hit::Primary);
    assert!(a.task.is_none());
    let copy = pasta_folder(&dir).join("release-1-2");
    assert_eq!(copy.extension(), None);
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        std::fs::read(dir.join("README")).unwrap()
    );
    let run = runs::list(&dir.join("library")).remove(0);
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.run_undo_for_test(run.path);
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_move_stops_when_a_refused_row_becomes_writable() {
    let dir = scratch("names-freed");
    let folder = pasta_folder(&dir);
    std::fs::create_dir_all(&folder).unwrap();
    let blocker = folder.join("fresh-pasta-for-sunday.md");
    std::fs::write(&blocker, "already there").unwrap();
    let (mut a, dir) = planned_into(&dir, FilesGo::Move, "COPYNAMES");
    let group = dir.join("library").join("Recipes.md");
    let before = std::fs::read(&group).unwrap();
    let (bread, pasta) = (row(&a, "bread.md"), row(&a, "pasta.md"));
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.to_write(), vec![bread]);
    assert!(s.reason_of(pasta).is_some());
    std::fs::remove_file(&blocker).unwrap();
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    a.task_act(Hit::Primary);
    assert!(
        dir.join("pasta.md").is_file(),
        "the unseen row's source was moved"
    );
    assert!(dir.join("bread.md").is_file());
    assert!(!blocker.exists());
    assert!(!folder.join("bread.md").exists());
    assert_eq!(std::fs::read(&group).unwrap(), before);
    assert!(runs::list(&dir.join("library")).is_empty());
    let s = a.task.as_ref().expect("the changed plan stays open");
    assert_eq!(s.to_write(), vec![bread, pasta]);
    assert_eq!(s.notice.as_deref(), Some(crate::task_ui::NAMES_CHANGED));
    let _ = std::fs::remove_dir_all(dir);
}

fn make_names_list_scroll(a: &mut App) {
    let s = a.task.as_mut().unwrap();
    for n in 0..30 {
        let mut file = s.files[0].clone();
        file.name = format!("item-{n}.md");
        file.path.set_file_name(&file.name);
        file.title = Some(format!("Item {n}"));
        s.files.push(file);
    }
    s.tick += 1;
    a.compose();
}

fn editing_row(a: &App) -> Option<usize> {
    a.task.as_ref().unwrap().title_edit.as_ref().map(|e| e.row)
}

#[test]
fn review_f2_targets_the_row_now_under_the_pointer_after_wheel_scroll() {
    let (mut a, dir) = planned("names-hover", FilesGo::Copy, "COPYNAMES");
    make_names_list_scroll(&mut a);
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    a.task_wheel(crate::task_ui::ROW_H * 2.0);
    a.compose();
    let (x, y) = a.ui.mouse;
    let Some(Hit::File(under) | Hit::Title(under)) = a.task.as_ref().unwrap().hit_at(x, y) else {
        panic!("there should be another row under the stationary pointer");
    };
    assert_ne!(under, pasta);
    key(&mut a, KeyName::F(2));
    assert_eq!(editing_row(&a), Some(under));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_f2_edits_a_placed_row_without_a_title() {
    let (mut a, dir) = planned("names-untitled-f2", FilesGo::Copy, "COPYEMPTY");
    let (bread, pasta) = (row(&a, "bread.md"), row(&a, "pasta.md"));
    a.task.as_mut().unwrap().title_row = Some(pasta);
    point_at(&mut a, Hit::File(bread));
    key(&mut a, KeyName::F(2));
    assert_eq!(editing_row(&a), Some(bread));
    a.compose();
    assert!(
        a.task
            .as_ref()
            .unwrap()
            .field_area(crate::task_ui::Focus::Title)
            .is_some()
    );
    type_text(&mut a, "Sourdough");
    key(&mut a, KeyName::Enter);
    assert_eq!(
        a.task.as_ref().unwrap().copy_name(bread),
        &CopyName::Named("sourdough.md".into())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_second_f2_keeps_the_open_draft() {
    let (mut a, dir) = planned("names-second-f2", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, "Sunday lunch");
    key(&mut a, KeyName::F(2));
    assert_eq!(
        a.task.as_ref().unwrap().focused_text(),
        Some("Sunday lunch")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_scrolling_a_title_field_out_of_view_releases_its_drag() {
    let (mut a, dir) = planned("names-field-scroll", FilesGo::Copy, "COPYNAMES");
    make_names_list_scroll(&mut a);
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, &"W".repeat(120));
    point_at(&mut a, Hit::TitleField);
    a.task_press();
    let (x, y) = a.ui.mouse;
    a.ui.mouse = (x - 400.0, y);
    a.task_pointer(a.ui.mouse.0, y);
    assert!(
        a.task_field_deadline().is_some(),
        "edge scrolling is waiting"
    );
    a.task_wheel(10_000.0);
    a.compose();
    let s = a.task.as_ref().unwrap();
    assert!(s.field_area(crate::task_ui::Focus::Title).is_none());
    assert!(!s.field_inputs[3].is_dragging());
    assert!(a.task_field_deadline().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_an_unchanged_long_heading_keeps_its_own_name_with_ai_off() {
    let dir = scratch("names-long-heading");
    let source = dir.join("recipe.md");
    let heading = "Fresh pasta ".repeat(14).trim().to_string();
    std::fs::write(&source, format!("# {heading}\n")).unwrap();
    let mut a = app();
    std::fs::create_dir(dir.join("library")).unwrap();
    a.session_path = Some(dir.join("settings.ini"));
    a.docs.prefs.ai_connection = Connection::Off;
    a.docs.prefs.ai_files = FilesGo::Copy;
    a.task_open(TaskKind::File, vec![source]);
    a.task_run();
    let i = row(&a, "recipe.md");
    point_at(&mut a, Hit::File(i));
    key(&mut a, KeyName::F(2));
    key(&mut a, KeyName::Enter);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.files[i].title.as_deref(), Some(heading.as_str()));
    assert!(!s.files[i].title_names);
    assert_eq!(s.copy_name(i), &CopyName::Own);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_discarding_a_plan_clears_row_titles_and_placements() {
    let (mut a, dir) = planned("names-discard", FilesGo::Copy, "COPYNAMES");
    a.task_act(Hit::Kind(TaskKind::Rewrite));
    assert!(a.task.as_ref().unwrap().planned, "the first switch warns");
    a.task_act(Hit::Kind(TaskKind::Rewrite));
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.task, TaskKind::Rewrite);
    assert!(!s.planned);
    assert!(
        s.files.iter().all(|f| f.title.is_none()
            && !f.title_names
            && f.sections.is_empty()
            && f.with.is_none())
    );
    assert!(s.copy_names.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_an_overlong_named_destination_is_refused_on_the_plan() {
    let (mut a, dir) = planned("names-long-path", FilesGo::Move, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    let s = a.task.as_mut().unwrap();
    s.files[pasta].sections = vec!["d".repeat(64); 3];
    s.refresh_copy_names();
    a.compose();
    let s = a.task.as_ref().unwrap();
    assert!(
        s.reason_of(pasta)
            .is_some_and(|why| why.contains("path") && why.contains("F2"))
    );
    assert!(!s.to_write().contains(&pasta));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_named_copy_cannot_turn_into_a_link_at_write_time() {
    let (mut a, dir) = planned("names-source-changed", FilesGo::Copy, "COPYNAMES");
    let group = dir.join("library").join("Recipes.md");
    let before = std::fs::read(&group).unwrap();
    let source = dir.join("pasta.md");
    std::fs::remove_file(&source).unwrap();
    std::fs::create_dir(&source).unwrap();
    a.task_act(Hit::Primary);
    let s = a
        .task
        .as_ref()
        .expect("the write stopped before turning a copy into a link");
    assert!(
        s.notice
            .as_deref()
            .is_some_and(|why| why.contains("not a file"))
    );
    assert!(!pasta_folder(&dir).exists());
    assert_eq!(std::fs::read(&group).unwrap(), before);
    assert!(runs::list(&dir.join("library")).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_long_drawn_title_stays_inside_its_click_target() {
    let (mut a, dir) = planned("names-wide-title", FilesGo::Link, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    let s = a.task.as_mut().unwrap();
    s.files[pasta].title = None;
    s.tick += 1;
    a.compose();
    let before = row_pixels(&a, pasta);
    let s = a.task.as_mut().unwrap();
    s.files[pasta].title = Some("W".repeat(120));
    s.tick += 1;
    a.compose();
    let after = row_pixels(&a, pasta);
    assert!(before != after, "changing the title should change the row");
    let s = a.task.as_ref().unwrap();
    let file = s
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::File(pasta))
        .unwrap()
        .1;
    let title = s
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::Title(pasta))
        .unwrap()
        .1;
    let row_bytes = (file.right() as usize - file.x as usize) * 4;
    let before_title = ((title.x - file.x) as usize) * 4;
    assert!(
        before
            .chunks_exact(row_bytes)
            .zip(after.chunks_exact(row_bytes))
            .all(|(a, b)| a[..before_title] == b[..before_title])
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_named_copy_filed_with_another_row_shows_its_name() {
    let (mut a, dir) = planned("names-with", FilesGo::Copy, "COPYNAMES");
    let (bread, pasta) = (row(&a, "bread.md"), row(&a, "pasta.md"));
    let s = a.task.as_mut().unwrap();
    s.files[pasta].with = Some(bread);
    s.refresh_copy_names();
    s.tick += 1;
    a.compose();
    let named = row_pixels(&a, pasta);
    let s = a.task.as_mut().unwrap();
    s.files[pasta].title_names = false;
    s.refresh_copy_names();
    a.compose();
    assert!(
        row_pixels(&a, pasta) != named,
        "the name should affect the with row"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_narrow_title_field_leaves_the_copy_note_visible() {
    let (mut a, dir) = planned("names-narrow-field", FilesGo::Copy, "COPYEMPTY");
    a.size = (520, 600);
    let bread = row(&a, "bread.md");
    point_at(&mut a, Hit::File(bread));
    key(&mut a, KeyName::F(2));
    a.compose();
    let s = a.task.as_ref().unwrap();
    let file = s
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::File(bread))
        .unwrap()
        .1;
    let field = s
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::TitleField)
        .unwrap()
        .1;
    assert!(
        field.bottom() <= file.y + 22.0,
        "the field overlaps the copy note"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn review_a_section_fits_the_folder_component_byte_limit() {
    let section = "𐐀".repeat(64);
    let cleaned = crate::task_ui::clean_sections(&[section]);
    assert_eq!(cleaned, ["𐐀".repeat(63)]);
}

/// Release review 1.8.0, 10: a deadline armed in a field that one of the window's lists then
/// covers is not asked for while it cannot be ticked, so the window is not woken for it.
#[test]
fn a_field_deadline_is_not_armed_while_a_list_covers_the_field() {
    let (mut a, dir) = planned("names-field-covered", FilesGo::Copy, "COPYNAMES");
    make_names_list_scroll(&mut a);
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    key(&mut a, KeyName::F(2));
    type_text(&mut a, &"W".repeat(120));
    point_at(&mut a, Hit::TitleField);
    a.task_press();
    let (x, y) = a.ui.mouse;
    a.ui.mouse = (x - 400.0, y);
    a.task_pointer(a.ui.mouse.0, y);
    let due = a.task_field_deadline().expect("edge scrolling is waiting");
    a.task.as_mut().unwrap().add_open = true;
    // The tick cannot reach the field now, so nothing would ever clear a deadline asked for.
    a.task_field_tick(due + Duration::from_secs(1));
    assert!(
        a.task_field_deadline().is_none(),
        "no wake-up while covered"
    );
    a.task.as_mut().unwrap().add_open = false;
    assert!(
        a.task_field_deadline().is_some(),
        "and it is back with the field"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r13_file_them_copies_and_links_on_the_write_worker() {
    let (mut a, dir) = planned("file-them-worker", FilesGo::Copy, "COPYNAMES");
    a.split_background_in_test = true;
    a.task_file_write();
    let apply = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    apply(&mut a);
    assert!(
        a.disk_busy(),
        "copy planning and writing must run on the worker"
    );
    assert!(a.task.as_ref().unwrap().filing);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(6);
    while a.disk_busy() {
        assert!(std::time::Instant::now() < until);
        a.split_take_written();
        std::thread::yield_now();
    }
    assert!(a.task.is_none());
    assert!(
        pasta_folder(&dir)
            .join("fresh-pasta-for-sunday.md")
            .exists()
    );
}

#[test]
fn r13_file_them_title_edit_invalidates_the_submitted_add() {
    let (mut a, dir) = planned("file-them-edit-after-add", FilesGo::Copy, "COPYNAMES");
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    a.split_background_in_test = true;
    a.task_file_write();
    assert!(
        a.workflow_reads
            .iter()
            .any(|(lane, _)| *lane == super::disk_scan::ReadLane::CopyNames)
    );
    key(&mut a, KeyName::F(2));
    assert!(a.task.as_ref().unwrap().title_edit.is_some());
    assert!(
        a.workflow_reads
            .iter()
            .all(|(lane, _)| *lane != super::disk_scan::ReadLane::CopyNames)
    );
    assert!(!a.disk_busy() && !pasta_folder(&dir).exists());
}

#[test]
fn r13_name_check_ready_before_title_edit_cannot_commit_during_it() {
    let (mut a, dir) = planned(
        "file-them-edit-with-ready-result",
        FilesGo::Copy,
        "COPYNAMES",
    );
    let pasta = row(&a, "pasta.md");
    point_at(&mut a, Hit::File(pasta));
    a.split_background_in_test = true;
    a.task_file_write();
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    key(&mut a, KeyName::F(2));
    deliver(&mut a);
    assert!(a.task.as_ref().unwrap().title_edit.is_some());
    assert!(!a.disk_busy() && !pasta_folder(&dir).exists());
}
