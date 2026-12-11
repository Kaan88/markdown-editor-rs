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
        active
            .as_deref()
            .map(mdshared_app::paths::canonical_or_absolute),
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

/// The frame as composed, then as a whole new frame of the same state draws it: a frame that
/// left something old on the screen differs from the whole one.
fn same_as_whole(a: &mut App, what: &str) {
    a.compose();
    let drawn = a.screen.pixels.clone();
    a.full = true;
    a.compose();
    let differ = drawn
        .chunks(4)
        .zip(a.screen.pixels.chunks(4))
        .filter(|(x, y)| x != y)
        .count();
    assert_eq!(
        differ, 0,
        "{what}: {differ} pixels differ from a whole frame"
    );
}

/// F2: a file changed on disk is read again on its own thread. The frame drawn while it is
/// read shows the old text; the new buffer, installed under the revision its read started
/// with, has as many lines as wide, the same caret and no colours: it is drawn all the same.
#[test]
fn a_reloaded_file_s_new_text_is_drawn_when_nothing_else_about_it_changed() {
    let dir = scratch("reload-drawn");
    let path = dir.join("a.txt");
    std::fs::write(&path, "alpha\nbravo\n").unwrap();
    let mut a = app();
    a.docs.minimap = true;
    open_now(&mut a, &path);
    a.compose();
    std::fs::write(&path, "gamma\ndelta\n").unwrap();
    a.docs.start_load(0);
    // The frame while it is read.
    a.compose();
    let text = |a: &App| {
        let r = a.docs.active_ready().unwrap();
        let mut s = String::new();
        r.buffer.text(0..r.buffer.len_bytes(), &mut s);
        s
    };
    let end = Instant::now() + std::time::Duration::from_secs(10);
    while text(&a) != "gamma\ndelta\n" && Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.woken(Wake::Loaded);
    }
    assert_eq!(text(&a), "gamma\ndelta\n", "read again");
    same_as_whole(&mut a, "the reloaded text");
    let _ = std::fs::remove_dir_all(&dir);
}

/// F3: Shift+F10 opens the text's menu at the caret; a right-click elsewhere in the selection
/// opens another of the same kind and rows, with no row lit, at the pointer. The frame draws
/// the new one and the old one's place again, with or without motion.
#[test]
fn a_menu_put_in_the_place_of_one_like_it_is_drawn_where_it_is() {
    for animations in [false, true] {
        let dir = scratch("menu-again");
        let mut a = app();
        a.docs.prefs.animations = animations;
        open_now(&mut a, &file(&dir, "a.rs", 40));
        let r = a.docs.active_ready_mut().unwrap();
        // Lines 2 to 39 selected, the caret at the top.
        let (from, to) = (r.buffer.line_start(1), r.buffer.line_start(39));
        r.view.sel = mdedit_core::Selection {
            anchor: to,
            caret: from,
            goal_col: None,
        };
        a.compose();
        shift_f10(&mut a);
        assert_eq!(a.ui.popup.as_ref().map(|p| p.kind), Some(PopupKind::Text));
        a.compose();
        let first = a.ui.popup.as_ref().unwrap().root().rect();
        // A point in the selection, away from the first menu.
        let (x, y) = (first.right() + 60.0, first.y + 20.0);
        assert!(!first.contains(x, y) && a.areas.text.contains(x, y));
        a.pointer_moved(x, y);
        a.right_press();
        let sel = a.docs.active_ready().unwrap().view.sel;
        assert_eq!((sel.anchor, sel.caret), (to, from), "the selection stays");
        let second = a.ui.popup.as_ref().expect("a menu").root().rect();
        assert_eq!(a.ui.popup.as_ref().unwrap().kind, PopupKind::Text);
        // Let any entrance end, then compare with a whole frame.
        let end = Instant::now() + std::time::Duration::from_millis(400);
        while Instant::now() < end {
            a.compose();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let placed = a.ui.popup.as_ref().unwrap().root().rect();
        assert_ne!(first, placed, "{second:?}");
        same_as_whole(&mut a, &format!("the second menu, animations {animations}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn typed(a: &mut App, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        a.key_pressed(Key::Name(KeyName::Char(c)), Some(&s));
    }
}

fn all_text(a: &App) -> String {
    let r = a.docs.active_ready().unwrap();
    let mut s = String::new();
    r.buffer.text(0..r.buffer.len_bytes(), &mut s);
    s
}

/// F5: Shift+F10 and the Menu key, pressed while a macro is recorded, open their menu but are
/// not recorded (the Escape that closes the menu is the menu's), so the macro plays to its
/// end; one recorded before holds the key, and playback passes it over.
#[test]
fn a_key_that_opens_a_menu_is_left_out_of_a_macro_and_passed_over_in_an_older_one() {
    let mut a = app();
    let k = a.docs.new_untitled();
    a.docs.activate(k);
    a.compose();
    a.macros.recording = Some(Vec::new());
    typed(&mut a, ".");
    shift_f10(&mut a);
    assert!(a.ui.popup.is_some(), "the menu opened while recording");
    a.key_pressed(Key::Name(KeyName::Escape), None);
    a.key_pressed(Key::Menu, None);
    a.key_pressed(Key::Name(KeyName::Escape), None);
    assert!(a.ui.popup.is_none());
    typed(&mut a, ",");
    a.macros.finish();
    let steps = a.macros.steps.clone();
    assert_eq!(steps.len(), 2, "the two marks: {steps:?}");
    a.play_macro(false);
    assert_eq!(all_text(&a), ".,.,", "played to its end");
    assert!(a.ui.popup.is_none());
    // An older macro, with Shift+F10 between the letters.
    let step = |key: Key, mods: Mods, typed: Option<&str>| crate::macros::Step {
        key,
        mods,
        typed: typed.map(str::to_string),
    };
    a.macros.steps = vec![
        step(Key::Name(KeyName::Char(';')), Mods::default(), Some(";")),
        step(
            Key::Name(KeyName::F(10)),
            Mods {
                shift: true,
                ..Mods::default()
            },
            None,
        ),
        step(Key::Menu, Mods::default(), None),
        step(Key::Name(KeyName::Char(':')), Mods::default(), Some(":")),
    ];
    a.play_macro(false);
    assert_eq!(all_text(&a), ".,.,;:", "the openers passed over");
    assert!(a.ui.popup.is_none());
}

/// A high contrast read that waits, as the settings portal can on Linux.
fn slow_high_contrast() -> bool {
    std::thread::sleep(std::time::Duration::from_millis(400));
    true
}

/// F6: the window gains the focus and asks after high contrast; the window's thread does not
/// wait for the answer. It comes by a wake, and the menus opened after it are opaque.
#[test]
fn high_contrast_is_read_off_the_window_s_thread_when_the_focus_comes_back() {
    let (tx, rx) = std::sync::mpsc::channel::<Wake>();
    let tx = std::sync::Mutex::new(tx);
    let waker: crate::docs::Waker = Arc::new(move |w| {
        let _ = tx.lock().unwrap().send(w);
    });
    let mut a = App::new(
        Args::default(),
        Docs::new(1252, waker),
        Trace::new(false, Instant::now()),
        None,
        Session::default(),
        None,
    );
    a.size = (1280, 800);
    a.docs.new_untitled();
    a.high_contrast_read = slow_high_contrast;
    crate::ui::set_high_contrast(false);
    let t0 = Instant::now();
    a.on_window_event(WindowEvent::Focused(true));
    let took = t0.elapsed();
    assert!(
        took < std::time::Duration::from_millis(200),
        "the focus waited for the read: {took:?}"
    );
    // A menu opened before the answer keeps the last value: frosted.
    a.compose();
    a.open_popup(PopupKind::Main);
    a.compose();
    assert!(a.ui.popup.as_ref().unwrap().root().glass().is_some());
    let wake = loop {
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(w @ Wake::HighContrast(_)) => break w,
            Ok(_) => continue,
            Err(e) => panic!("no answer: {e}"),
        }
    };
    a.woken(wake);
    assert!(crate::ui::high_contrast());
    assert!(a.ui.popup.is_none(), "the frosted menu closed");
    a.open_popup(PopupKind::Main);
    a.compose();
    assert!(
        a.ui.popup.as_ref().unwrap().root().glass().is_none(),
        "opaque under high contrast"
    );
    crate::ui::set_high_contrast(false);
}

/// F7: in a comparison, lines stand on later rows where the other file has lines this one has
/// not. A caret moved alone draws its two lines again where they stand, not where their
/// numbers would put them without the gap.
#[test]
fn in_a_comparison_the_caret_s_lines_are_drawn_again_on_their_rows() {
    let (mut a, dir, ia, _) = super::files_tests::compared(
        "1\n2\n3\n4\n5\n6\n7\n8\n9\n",
        "1\n2\n3\nx\ny\nz\n4\n5\n6\n7\n8\n9\n",
    );
    a.focused = true;
    let r = a.docs.tabs[ia].ready_mut().unwrap();
    assert!(r.row_of_line(5) > 5, "a gap above line 6");
    r.view.sel = mdedit_core::Selection::at(r.buffer.line_start(5));
    a.compose();
    a.full = true;
    a.compose();
    a.key_pressed(Key::Name(KeyName::Down), None);
    let r = a.docs.tabs[ia].ready().unwrap();
    assert_eq!(r.buffer.line_of(r.view.sel.caret), 6);
    same_as_whole(&mut a, "the caret moved down a line");
    let _ = std::fs::remove_dir_all(&dir);
}

/// F8: with word wrap on, the Menu key opens the text's menu under the caret on a later row of
/// a wrapped line, at the caret's x on that row (the line's whole advance put it far right,
/// or past the text and so at its corner).
#[test]
fn the_key_menu_hangs_under_a_caret_on_a_wrapped_row() {
    let dir = scratch("menu-wrap");
    let path = dir.join("a.txt");
    let line: String = (0..120).map(|i| format!("word{} ", i % 10)).collect();
    std::fs::write(&path, format!("{line}\nshort\n")).unwrap();
    let mut a = app();
    open_now(&mut a, &path);
    a.compose();
    a.command(crate::commands::CommandId::ToggleWrap);
    a.compose();
    let r = a.docs.active_ready_mut().unwrap();
    assert!(r.wrapped());
    let rows = crate::view::wrap::rows(r, 0);
    assert!(rows.len() >= 3, "the line wraps: {} rows", rows.len());
    // Three columns into the line's third row, and into its first.
    let (start, first) = (rows[2].offset + 3, 3);
    let menu_at = |a: &mut App, at: usize| {
        a.docs.active_ready_mut().unwrap().view.sel = mdedit_core::Selection::at(at);
        a.compose();
        a.key_pressed(Key::Menu, None);
        a.compose();
        let r = a.ui.popup.as_ref().expect("the text's menu").root().rect();
        a.key_pressed(Key::Name(KeyName::Escape), None);
        r
    };
    let on_first = menu_at(&mut a, first);
    let on_third = menu_at(&mut a, start);
    assert!(
        (on_third.x - on_first.x).abs() < 1.0,
        "the same x as three columns into the first row: {on_third:?} {on_first:?}"
    );
    assert!(on_third.y > on_first.y, "two rows lower");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A window tall enough for the main menu to hang from "⋯" and join it.
fn tall(tag: &str) -> App {
    let dir = scratch(tag);
    let mut a = app();
    a.size = (1280, 1000);
    open_now(&mut a, &file(&dir, "a.rs", 10));
    a.compose();
    a
}

/// F9: the main menu hangs from "⋯"; the window widened (by the keyboard: Win+arrows) moves the
/// button. The menu closes rather than hang from where the button was. A resize that keeps
/// the size keeps it.
#[test]
fn a_new_window_size_closes_the_menu_hung_from_the_bar() {
    use winit::dpi::PhysicalSize;
    let mut a = tall("menu-resize");
    a.open_popup(PopupKind::Main);
    a.compose();
    assert!(a.ui.popup.as_ref().unwrap().tab.is_some(), "joined");
    a.on_window_event(WindowEvent::Resized(PhysicalSize::new(1280, 1000)));
    assert!(a.ui.popup.is_some(), "the same size: it stays");
    a.on_window_event(WindowEvent::Resized(PhysicalSize::new(1500, 1000)));
    assert!(a.ui.popup.is_none(), "a new size closes it");
    a.compose();
    // Opened again, it hangs from the button where it is now.
    a.open_popup(PopupKind::Main);
    a.compose();
    let more = a.hit_rect(Hit::Bar(crate::ui::BarItem::More)).expect("⋯");
    assert_eq!(a.ui.popup.as_ref().unwrap().tab.map(|t| t.rect), Some(more));
}

/// F10: a frosted menu open when the window loses the focus closes, as a system menu does: none
/// is left with its glass when high contrast is turned on meanwhile.
#[test]
fn losing_the_focus_closes_the_menu() {
    let mut a = tall("menu-focus");
    a.on_window_event(WindowEvent::Focused(true));
    a.key_pressed(Key::Menu, None);
    a.compose();
    assert!(a.ui.popup.as_ref().unwrap().root().glass().is_some());
    a.on_window_event(WindowEvent::Focused(false));
    assert!(a.ui.popup.is_none());
}

/// F11: a tab opened since the last frame (its file not read yet, so the tab's menu is the
/// one the key opens) has no hit yet; its menu opens under it, where the next frame draws it.
#[test]
fn the_key_opens_the_menu_of_a_tab_no_frame_has_drawn_yet() {
    let dir = scratch("menu-new-tab");
    let mut a = app();
    open_now(&mut a, &file(&dir, "a.rs", 10));
    a.compose();
    let i = a.docs.open(&file(&dir, "b.rs", 10));
    assert!(a.hit_rect(Hit::Tab(i)).is_none(), "not drawn yet");
    assert!(a.docs.active_ready().is_none());
    a.key_pressed(Key::Menu, None);
    assert_eq!(
        a.ui.popup.as_ref().map(|p| p.kind),
        Some(PopupKind::Tab(i)),
        "the new tab's menu"
    );
    a.compose();
    let tab = a.hit_rect(Hit::Tab(i)).expect("drawn now");
    let menu = a.ui.popup.as_ref().unwrap().root().rect();
    assert!(
        (menu.x - tab.x).abs() < 1.0 && (menu.y - (tab.bottom() + 2.0)).abs() < 1.0,
        "under the tab: {menu:?} {tab:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
