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
