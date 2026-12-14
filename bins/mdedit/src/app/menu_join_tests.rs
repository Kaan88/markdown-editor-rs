//! The bar's menus joined to their buttons (`Menu::draw_join_under`, `draw_join_over`): the
//! menu hangs flush from the button, the button is drawn as its tab, and closing the menu
//! leaves the bar as it was.

use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::ui::BarItem;

/// A window tall enough for the main menu to hang under "⋯" (at 800 px it is pushed up over
/// the bar, see `a_menu_too_tall_to_hang_from_its_button_is_not_joined`).
fn window() -> App {
    let path = scratch("menu-join").join("a.rs");
    std::fs::write(&path, "fn main() {}\n").unwrap();
    let mut a = app();
    a.size = (1280, 1000);
    open_now(&mut a, &path);
    a.compose();
    a
}

fn pixel(a: &App, x: f32, y: f32) -> [u8; 4] {
    let (x, y) = ((x * a.scale) as usize, (y * a.scale) as usize);
    let i = (y * a.screen.width as usize + x) * 4;
    a.screen.pixels[i..i + 4].try_into().unwrap()
}

#[test]
fn the_main_menu_hangs_from_its_button_drawn_as_its_tab() {
    // In high contrast the tab uses a solid fill. A glass tab can legitimately
    // match the bar behind it, so it cannot prove the interior was painted here.
    let contrast = crate::ui::high_contrast();
    crate::ui::set_high_contrast(true);
    let mut a = window();
    let more = a.hit_rect(Hit::Bar(BarItem::More)).expect("the ⋯ button");
    let at = (more.x, more.cy());
    let bar = pixel(&a, at.0, at.1);
    let interior = (more.x + 3.0, more.cy());
    let closed_fill = pixel(&a, interior.0, interior.1);
    let before = a.screen.pixels.clone();
    a.open_popup(PopupKind::Main);
    a.compose();
    let popup = a.ui.popup.as_ref().unwrap();
    let tab = popup.tab.expect("joined to its button");
    assert_eq!(tab.rect, more);
    let menu = popup.root().rect();
    assert_eq!(menu.y, more.bottom(), "flush under the button");
    assert_eq!(menu.right(), more.right(), "its right edge on the button's");
    let [r, g, b] = a.pal.popup_line;
    let outline = [r, g, b, 255];
    assert_ne!(bar, outline, "the closed button has no tab outline");
    assert_eq!(pixel(&a, at.0, at.1), outline, "the tab's side is drawn");
    let [r, g, b] = a.pal.popup;
    let fill = [r, g, b, 255];
    assert_ne!(closed_fill, fill, "the fixture distinguishes the tab fill");
    assert_eq!(
        pixel(&a, interior.0, interior.1),
        fill,
        "the interior is drawn as the menu's tab"
    );
    a.ui.popup = None;
    a.compose();
    assert!(a.screen.pixels == before, "closed, the bar is as it was");
    crate::ui::set_high_contrast(contrast);
}

#[test]
fn recent_hangs_from_its_button_and_not_from_the_main_menu() {
    let mut a = window();
    a.open_popup(PopupKind::Recent);
    a.compose();
    let recent = a.hit_rect(Hit::Bar(BarItem::Recent)).expect("Recent");
    assert_eq!(
        a.ui.popup.as_ref().unwrap().tab.map(|t| t.rect),
        Some(recent)
    );
    assert_eq!(
        a.ui.popup.as_ref().unwrap().tab.unwrap().label,
        Some("Recent")
    );
    a.ui.popup = None;
    a.open_popup(PopupKind::Main);
    a.compose();
    a.open_popup(PopupKind::Recent);
    a.compose();
    let popup = a.ui.popup.as_ref().unwrap();
    assert_eq!(popup.kind, PopupKind::Recent);
    assert_eq!(popup.tab, None, "in the main menu's place: no tab");
}

#[test]
fn a_menu_that_is_not_the_bars_has_no_tab() {
    let mut a = window();
    let t = a.areas.text;
    a.pointer_moved(t.x + 100.0, t.y + 40.0);
    a.right_press();
    a.compose();
    assert_eq!(a.ui.popup.as_ref().unwrap().tab, None);
}

#[test]
fn a_menu_too_tall_to_hang_from_its_button_is_not_joined() {
    let mut a = window();
    a.size = (1280, 700);
    a.compose();
    a.open_popup(PopupKind::Main);
    a.compose();
    let popup = a.ui.popup.as_ref().unwrap();
    let more = a.hit_rect(Hit::Bar(BarItem::More)).unwrap();
    assert!(
        popup.root().rect().y < more.bottom(),
        "pushed up over the bar"
    );
    assert_eq!(popup.tab, None, "drawn apart, as before");
}
