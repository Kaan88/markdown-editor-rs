//! The Menu key and Shift+F10 (`keys::opens_menu`, the toolkit's `opens_context_menu`): the
//! text's menu at the caret while the text has the keyboard, the active tab's menu under its
//! tab when nothing has, and Ctrl or Alt with F10 opens neither.

use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::keys::{Key, KeyName};

fn window() -> App {
    let path = scratch("menu-key").join("a.rs");
    let text: String = (0..40).map(|i| format!("let line_{i} = {i};\n")).collect();
    std::fs::write(&path, text).unwrap();
    let mut a = app();
    open_now(&mut a, &path);
    // The caret on line 6, column 5.
    let r = a.docs.active_ready_mut().unwrap();
    let at = r.buffer.line_start(5) + 4;
    r.view.sel = mdedit_core::Selection::at(at);
    a.compose();
    a
}

fn shift_f10(a: &mut App, mods: Mods) {
    a.mods = mods;
    a.key_pressed(Key::Name(KeyName::F(10)), None);
    a.mods = Mods::default();
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

/// The caret's place on the screen: x, the top of its line and the line's height.
fn caret(a: &mut App) -> (f32, f32, f32) {
    let caret = a.docs.active_ready().unwrap().view.sel.caret;
    let (area, scale) = (a.areas.text, a.scale);
    let view = &mut a.view;
    a.docs
        .with_pane(0, |doc| view.point_of(doc, area, scale, caret))
        .flatten()
        .expect("the caret is in view")
}

#[test]
fn shift_f10_and_the_menu_key_open_the_text_menu_at_the_caret() {
    for menu_key in [false, true] {
        let mut a = window();
        let (x, y, lh) = caret(&mut a);
        if menu_key {
            a.key_pressed(Key::Menu, None);
        } else {
            shift_f10(&mut a, shift());
        }
        let popup = a.ui.popup.as_ref().expect("a menu");
        assert_eq!(popup.kind, PopupKind::Text, "menu key: {menu_key}");
        assert!(popup.cues, "opened by a key: the letters show");
        a.compose();
        let menu = a.ui.popup.as_ref().unwrap().root().rect();
        assert!(
            (menu.x - x).abs() < 1.0 && (menu.y - (y + lh + 2.0)).abs() < 1.0,
            "under the caret: {menu:?}, caret {x} {y} {lh}"
        );
        // Escape closes it and the text has the keys again.
        a.key_pressed(Key::Name(KeyName::Escape), None);
        assert!(a.ui.popup.is_none());
    }
}

#[test]
fn ctrl_or_alt_with_shift_f10_opens_no_menu() {
    for mods in [
        Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            shift: true,
            ..Mods::default()
        },
        Mods::default(),
    ] {
        let mut a = window();
        shift_f10(&mut a, mods);
        assert!(a.ui.popup.is_none(), "{mods:?}");
    }
}

#[test]
fn with_no_text_to_take_the_keys_the_tab_menu_opens_under_the_tab() {
    let mut a = window();
    // A tab not read yet: there is no text to take the keys.
    a.docs.tabs[0].state = DocState::Pending;
    assert!(a.docs.active_ready().is_none());
    a.key_pressed(Key::Menu, None);
    let popup = a.ui.popup.as_ref().expect("a menu");
    assert_eq!(popup.kind, PopupKind::Tab(0));
    a.compose();
    let tab = a.hit_rect(Hit::Tab(0)).unwrap();
    let menu = a.ui.popup.as_ref().unwrap().root().rect();
    assert!(
        (menu.x - tab.x).abs() < 1.0 && menu.y >= tab.bottom(),
        "under the tab: {menu:?} {tab:?}"
    );
}

#[test]
fn the_keys_to_open_a_menu() {
    use crate::keys::opens_menu;
    assert!(opens_menu(&Key::Menu, Mods::default()));
    assert!(opens_menu(&Key::Name(KeyName::F(10)), shift()));
    assert!(!opens_menu(&Key::Name(KeyName::F(10)), Mods::default()));
    assert!(!opens_menu(&Key::Name(KeyName::F(9)), shift()));
}
