//! The menus after the review of #49: a key menu never opens under a held press, and a menu
//! for a document closes when that document stops being the one it acts on.

use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::keys::{Key, KeyName};
use winit::event::{DeviceId, ElementState, MouseButton};

/// The left button, through the window's own event path.
fn left(a: &mut App, state: ElementState) {
    a.on_window_event(WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button: MouseButton::Left,
    });
}

fn shift_f10(a: &mut App) {
    a.mods = Mods {
        shift: true,
        ..Mods::default()
    };
    a.key_pressed(Key::Name(KeyName::F(10)), None);
    a.mods = Mods::default();
}

/// A file of `n` short lines in `dir`.
fn file(dir: &std::path::Path, name: &str, n: usize) -> std::path::PathBuf {
    let path = dir.join(name);
    let text: String = (0..n).map(|i| format!("let line_{i} = {i};\n")).collect();
    std::fs::write(&path, text).unwrap();
    path
}

/// F1: a press held on the active tab's close button, the Menu key (or Shift+F10), then the
/// release over the button. The release closes the tab, as it always did; the key opened no
/// menu meanwhile, so none is left over the next tab for Paste to edit.
#[test]
fn no_key_menu_opens_while_a_press_is_held() {
    let dir = scratch("menu-held");
    let mut a = app();
    open_now(&mut a, &file(&dir, "a.rs", 30));
    open_now(&mut a, &file(&dir, "b.rs", 30));
    a.docs.activate(0);
    a.compose();
    let first = a.docs.tabs[0].id;
    let close = a
        .hit_rect(Hit::TabClose(0))
        .expect("the active tab's close button");
    a.pointer_moved(close.cx(), close.cy());
    left(&mut a, ElementState::Pressed);
    assert_eq!(a.ui.pressed, Some(Hit::TabClose(0)));
    a.key_pressed(Key::Menu, None);
    assert!(a.ui.popup.is_none(), "no menu while the press is held");
    shift_f10(&mut a);
    assert!(a.ui.popup.is_none(), "nor from Shift+F10");
    left(&mut a, ElementState::Released);
    assert!(
        a.docs.tabs.iter().all(|d| d.id != first),
        "the release closed the tab"
    );
    assert!(a.ui.popup.is_none());
    // With the button up, the key opens the text's menu again.
    a.compose();
    a.key_pressed(Key::Menu, None);
    assert_eq!(a.ui.popup.as_ref().map(|p| p.kind), Some(PopupKind::Text));
    let _ = std::fs::remove_dir_all(&dir);
}

/// F1: the text's menu, open on one document, closes when another becomes the active one
/// under it (a file dropped on the window opens in a tab of its own and takes the front).
#[test]
fn a_text_menu_closes_when_its_document_is_no_longer_the_active_one() {
    let dir = scratch("menu-doc");
    let (pa, pb) = (file(&dir, "a.rs", 30), file(&dir, "b.rs", 30));
    let mut a = app();
    open_now(&mut a, &pa);
    a.compose();
    a.key_pressed(Key::Menu, None);
    assert_eq!(a.ui.popup.as_ref().map(|p| p.kind), Some(PopupKind::Text));
    a.on_window_event(WindowEvent::DroppedFile(pb.clone()));
    let active = a.docs.active_doc().and_then(|d| d.path.clone());
    assert_eq!(
        active.as_deref().map(mdshared_app::paths::canonical_or_absolute),
        Some(mdshared_app::paths::canonical_or_absolute(&pb)),
        "the dropped file is in front"
    );
    assert!(
        a.ui.popup.is_none(),
        "the menu for the other document closed"
    );
    // A menu that acts on no one document stays: the main menu across the same drop.
    a.open_popup(PopupKind::Main);
    a.on_window_event(WindowEvent::DroppedFile(pa.clone()));
    assert_eq!(a.ui.popup.as_ref().map(|p| p.kind), Some(PopupKind::Main));
    let _ = std::fs::remove_dir_all(&dir);
}
