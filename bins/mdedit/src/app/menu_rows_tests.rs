//! The destructive rows of the menus in the error ink (`Item::danger`): "Delete saved
//! macros…", a library group's "Delete this library file…" and a section's "Remove this
//! section…", and not a note's "Remove from the library", which only takes its link out.

use super::files_tests::app;
use super::*;
use crate::commands::CommandId as C;
use crate::library_pane::Kind;
use crate::ui::LibAct as L;

fn danger_rows(m: &mdshared_ui::menu::Menu<Act>) -> Vec<Act> {
    (0..m.items.len())
        .filter(|&i| m.is_danger(i))
        .map(|i| m.items[i].id.clone())
        .collect()
}

#[test]
fn delete_saved_macros_is_a_danger_row_in_its_menu_and_in_the_main_menus() {
    let names = ["one".to_string()];
    let m = crate::overlays::macro_menu(false, true, &names, 0.0, 0.0, false);
    assert_eq!(danger_rows(&m), [Act::Cmd(C::DeleteMacros)]);
    // The same menu opened beside the main menu keeps it.
    let mut a = app();
    a.macros.demo();
    a.open_popup(PopupKind::Main);
    a.compose();
    if let Some(p) = a.ui.popup.as_mut() {
        p.root_mut().hover = p.root().items.iter().position(|i| i.id == Act::MacroMenu);
    }
    a.open_sub(PopupKind::Main, PopupKind::Macro, true);
    let sub = a.ui.popup.as_ref().unwrap().sub().expect("the Macro menu");
    assert_eq!(danger_rows(sub), [Act::Cmd(C::DeleteMacros)]);
}

#[test]
fn a_groups_delete_and_a_sections_remove_are_danger_rows_and_a_notes_remove_is_not() {
    let menu = |kind: &Kind| {
        crate::overlays::library_row_menu_with_ai(kind, None, 3, true, 2, 0.0, 0.0, false)
    };
    assert_eq!(
        danger_rows(&menu(&Kind::Group)),
        [Act::Library(L::DeleteFile, 3)]
    );
    assert_eq!(
        danger_rows(&menu(&Kind::Section)),
        [Act::Library(L::Remove, 3)]
    );
    let note = Kind::Note {
        path: std::path::PathBuf::from("a.md"),
        missing: false,
        line: 1,
    };
    let m = menu(&note);
    assert!(m.items.iter().any(|i| i.id == Act::Library(L::Remove, 3)));
    assert_eq!(danger_rows(&m), [], "a note's Remove only unlinks it");
}
