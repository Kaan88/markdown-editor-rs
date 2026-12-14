//! Frosted menus (`menu::Glass`): which popups are frosted, the one blurred copy a menu takes
//! when it opens, and the new one it takes when what is under it is drawn anew (text typed or
//! scrolled under it, the caret moved near it, a resize), and not when only its rows light. A
//! menu holds the caret still, so no blink draws the text under it again.

use super::files_tests::{app, open_now, scratch};
use super::*;

/// A file of many lines, so the text stands under every menu.
fn file() -> std::path::PathBuf {
    let path = scratch("menu-glass").join("a.rs");
    let text: String = (0..80)
        .map(|i| format!("fn line_{i}() {{ let value = {i} * 7; println!(\"{{value}}\"); }}\n"))
        .collect();
    std::fs::write(&path, text).unwrap();
    path
}

fn window() -> App {
    let mut a = app();
    open_now(&mut a, &file());
    a.compose();
    a
}

/// The text menu opened by the pointer in the middle of the text.
fn text_menu(a: &mut App) {
    let t = a.areas.text;
    a.pointer_moved(t.x + 200.0, t.y + 120.0);
    a.right_press();
    a.compose();
}

fn taken(a: &App) -> u32 {
    a.ui.popup.as_ref().expect("a menu").root().glass_taken()
}

/// Both windows show the same pixels.
fn same(a: &App, b: &App, what: &str) {
    let differ = a
        .screen
        .pixels
        .chunks(4)
        .zip(b.screen.pixels.chunks(4))
        .filter(|(x, y)| x != y)
        .count();
    assert_eq!(differ, 0, "{what}: {differ} pixels differ");
}

#[test]
fn every_menu_but_the_completion_list_is_frosted_and_none_under_high_contrast() {
    for kind in [
        PopupKind::Main,
        PopupKind::Recent,
        PopupKind::Preview,
        PopupKind::Ai,
        PopupKind::Text,
        PopupKind::Tab(0),
        PopupKind::LibraryRow(0),
        PopupKind::LibraryEmpty,
        PopupKind::Eol,
    ] {
        assert!(crate::ui::frosted(kind), "{kind:?}");
    }
    assert!(!crate::ui::frosted(PopupKind::Complete));
    let mut a = window();
    text_menu(&mut a);
    let popup = a.ui.popup.as_ref().unwrap();
    assert_eq!(popup.kind, PopupKind::Text);
    assert!(popup.root().glass().is_some(), "the text menu is frosted");
    assert_eq!(taken(&a), 1, "it took its copy when it opened");
    crate::ui::set_high_contrast(true);
    a.ui.popup = None;
    text_menu(&mut a);
    crate::ui::set_high_contrast(false);
    let popup = a.ui.popup.as_ref().unwrap();
    assert!(popup.root().glass().is_none(), "high contrast: opaque");
    assert_eq!(taken(&a), 0);
}

#[test]
fn the_tab_menu_and_the_bar_menus_are_frosted() {
    let mut a = window();
    a.open_popup(PopupKind::Main);
    a.compose();
    assert_eq!(taken(&a), 1, "main menu");
    a.ui.popup = None;
    let tab = a.hit_rect(Hit::Tab(0)).expect("a tab");
    a.pointer_moved(tab.cx(), tab.cy());
    a.right_press();
    a.compose();
    assert!(matches!(
        a.ui.popup.as_ref().unwrap().kind,
        PopupKind::Tab(0)
    ));
    assert_eq!(taken(&a), 1, "tab menu");
}

#[test]
fn a_frosted_menu_takes_no_new_copy_while_only_its_rows_light() {
    let mut a = window();
    text_menu(&mut a);
    assert_eq!(taken(&a), 1);
    let r = a.ui.popup.as_ref().unwrap().root().rect();
    for i in 0..6 {
        a.pointer_moved(r.x + 30.0, r.y + 12.0 + 30.0 * i as f32);
        a.compose();
    }
    assert!(a.ui.popup.as_ref().unwrap().root().hover.is_some());
    assert_eq!(taken(&a), 1, "the rows lit on the copy it had");
}

#[test]
fn text_drawn_anew_under_a_frosted_menu_shows_through_it() {
    // Whitespace marks: every line under the menu is drawn anew, as typing or scrolling does.
    let mut a = window();
    text_menu(&mut a);
    a.docs.whitespace = true;
    a.compose();
    assert_eq!(taken(&a), 2, "a new copy");
    let mut b = window();
    b.docs.whitespace = true;
    b.compose();
    text_menu(&mut b);
    same(&a, &b, "the menu over the marks");
}

#[test]
fn a_scroll_under_a_frosted_menu_shows_through_it() {
    let mut a = window();
    text_menu(&mut a);
    a.docs.active_ready_mut().unwrap().view.top = 10.0;
    a.compose();
    assert_eq!(taken(&a), 2, "a new copy");
}

/// Moves the caret to the start of `line` (from 0).
fn caret_to(a: &mut App, line: usize) {
    let offset = a.docs.active_ready().unwrap().buffer.line_start(line);
    a.docs.active_ready_mut().unwrap().view.sel = mdedit_core::Selection::at(offset);
}

#[test]
fn the_caret_moved_under_a_frosted_menu_takes_a_new_copy() {
    let mut a = window();
    text_menu(&mut a);
    let before = taken(&a);
    caret_to(&mut a, 1);
    a.compose();
    assert_eq!(taken(&a), before + 1);
}

#[test]
fn a_menu_holds_the_caret_still_and_it_blinks_again_when_the_menu_closes() {
    let Some(period) = crate::platform::caret_blink_time() else {
        return; // The system's caret does not blink.
    };
    let mut a = window();
    a.focused = true;
    let now = Instant::now();
    a.timers(now);
    assert!(a.ui.caret_due.is_some(), "the caret blinks");
    a.ui.caret_on = false;
    text_menu(&mut a);
    assert!(a.ui.caret_on, "shown from the frame that opens the menu");
    let copies = taken(&a);
    for k in 1..6 {
        a.wants_frame = false;
        a.timers(now + period * k);
        assert_eq!(
            a.ui.caret_due, None,
            "no blink deadline while the menu is open"
        );
        assert!(a.ui.caret_on && !a.wants_frame, "no blink frame");
        a.compose();
    }
    assert_eq!(taken(&a), copies, "no new copy for the caret");
    a.ui.popup = None;
    a.compose();
    a.timers(now + period * 6);
    let due =
        a.ui.caret_due
            .expect("the caret blinks again once the menu is closed");
    a.timers(due);
    assert!(!a.ui.caret_on, "and goes off at its deadline");
}

#[test]
fn the_caret_moved_far_from_a_frosted_menu_takes_no_new_copy() {
    let mut a = window();
    // The caret on line 31, far under the tab menu.
    caret_to(&mut a, 30);
    a.compose();
    let tab = a.hit_rect(Hit::Tab(0)).expect("a tab");
    a.pointer_moved(tab.cx(), tab.cy());
    a.right_press();
    a.compose();
    assert!(matches!(
        a.ui.popup.as_ref().unwrap().kind,
        PopupKind::Tab(0)
    ));
    let before = taken(&a);
    caret_to(&mut a, 31);
    a.compose();
    assert_eq!(
        taken(&a),
        before,
        "the caret's lines are out of the blur's reach"
    );
}

#[test]
fn a_resize_under_a_frosted_menu_takes_a_new_copy() {
    let mut a = window();
    text_menu(&mut a);
    a.size = (1200, 760);
    a.compose();
    assert_eq!(taken(&a), 2);
}

#[test]
fn a_submenu_takes_a_new_copy_when_the_root_beside_it_lights_another_row() {
    let mut a = window();
    a.open_popup(PopupKind::Main);
    a.compose();
    if let Some(p) = a.ui.popup.as_mut() {
        p.root_mut().hover = p.root().items.iter().position(|i| i.id == Act::ViewMenu);
    }
    a.open_sub(PopupKind::Main, PopupKind::View, true);
    a.compose();
    let sub = |a: &App| a.ui.popup.as_ref().unwrap().sub().unwrap().glass_taken();
    let first = sub(&a);
    assert!(first >= 1, "the submenu is frosted");
    a.compose();
    assert_eq!(sub(&a), first, "nothing changed: no new copy");
    // The root's row beside the submenu goes out: what the submenu blurs at its side changed.
    if let Some(p) = a.ui.popup.as_mut() {
        p.root_mut().hover = None;
    }
    a.compose();
    assert_eq!(sub(&a), first + 1, "the root drew another row beside it");
}

#[test]
fn a_frosted_menus_row_fades_in_and_rests() {
    use crate::motion::Motion;
    let mut a = app();
    a.motion = Motion::moving(mdshared_ui::anim::ManualClock::new());
    open_now(&mut a, &file());
    a.focused = false;
    a.compose();
    a.open_popup(PopupKind::Main);
    a.compose();
    let tick = |a: &mut App, ms: u64| {
        if let Some(c) = &a.motion.clock {
            c.advance_ms(ms);
        }
        a.compose();
    };
    for _ in 0..80 {
        if a.motion.due.is_none() {
            break;
        }
        tick(&mut a, 16);
    }
    assert_eq!(a.motion.due, None, "the menu arrived");
    let copies = taken(&a);
    let arrived = a.screen.pixels.clone();
    let menu = a.ui.popup.as_ref().unwrap().root().rect();
    a.pointer_moved(menu.cx(), menu.y + 26.0);
    a.compose();
    assert!(a.motion.due.is_some(), "a row's fill is on its way");
    for _ in 0..80 {
        if a.motion.due.is_none() {
            break;
        }
        tick(&mut a, 17);
    }
    assert_eq!(a.motion.due, None, "and no timer once it rests");
    assert!(a.screen.pixels != arrived, "the row is lit");
    assert_eq!(taken(&a), copies, "on the copy the menu had");
}

#[test]
fn pointer_hover_in_frosted_menus_fades_without_a_line() {
    use crate::motion::Motion;
    use mdedit_core::ai::{Connection, PROMPTS_TEMPLATE, parse_prompts};
    use mdshared_ui::anim::ManualClock;

    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        for scale in [1.0, 1.5] {
            for name in ["AI edit", "Notes", "Main"] {
                let mut a = app();
                a.docs.theme = theme;
                a.scale = scale;
                a.size = ((1280.0 * scale) as u32, (1000.0 * scale) as u32);
                a.motion = Motion::moving(ManualClock::new());
                a.focused = false;
                a.docs.prefs.ai_connection = Connection::ClaudeApi;
                a.ai.prompts_stamp = Some(None);
                a.docs.ai_prompts = parse_prompts(PROMPTS_TEMPLATE);
                open_now(&mut a, &file());
                a.compose();
                match name {
                    "AI edit" => a.open_popup(PopupKind::Ai),
                    "Notes" => assert!(a.library_demo("group-menu")),
                    _ => a.open_popup(PopupKind::Main),
                }
                a.compose();
                let tick = |a: &mut App| {
                    a.motion.clock.as_ref().unwrap().advance_ms(17);
                    a.compose();
                };
                for _ in 0..18 {
                    tick(&mut a);
                }
                let menu = a.ui.popup.as_ref().expect("the menu opened").root();
                assert!(menu.glass().is_some());
                let i = menu
                    .items
                    .iter()
                    .position(|item| {
                        item.enabled && (name != "AI edit" || item.id == Act::AiPrompt(2))
                    })
                    .expect("an enabled menu row");
                let row = menu.row_rect(i);
                let x = (row.cx() * scale).round() as usize;
                let y = (row.bottom() * scale).round() as usize;
                let stride = a.screen.width as usize * 4;
                let has_line = |a: &App| {
                    let pixel = |y| {
                        let from = y * stride + x * 4;
                        &a.screen.pixels[from..from + 4]
                    };
                    pixel(y - 3) == [0, 0, 0, 255] && pixel(y - 2) == [255; 4]
                };

                let idle = a.screen.pixels.clone();
                a.pointer_moved(row.x + 24.0, row.cy());
                a.compose();
                assert_eq!(a.ui.popup.as_ref().unwrap().root().hover, Some(i));
                for _ in 0..14 {
                    assert!(
                        !has_line(&a),
                        "{name} at {scale}: pointer hover drew the contrast line"
                    );
                    tick(&mut a);
                }
                assert!(
                    !has_line(&a),
                    "{name} at {scale}: the resting row has a line"
                );
                assert!(a.screen.pixels != idle, "{name} at {scale}: the row is lit");
            }
        }
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// What frosting costs a frame, on this thread, drawn and not presented: the frame that opens
/// the text menu (the menu made, placed and drawn, its copy taken), a frame at the caret's
/// blink time (the caret turned off as a blink would; the menu holds it on, so nothing under
/// the menu is drawn again: the app draws no such frame, having no blink deadline), and a frame
/// that lights another row (the copy laid down again), opaque and frosted, at scale 1 and 1.5. Run with
/// `cargo test --release -p mdedit menu_glass_cost -- --ignored --nocapture --test-threads 1`.
#[test]
#[ignore]
fn menu_glass_cost() {
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    for scale in [1.0_f32, 1.5] {
        for opaque in [true, false] {
            crate::ui::set_high_contrast(opaque);
            let mut a = window();
            a.scale = scale;
            a.size = ((1280.0 * scale) as u32, (800.0 * scale) as u32);
            a.compose();
            let (mut open, mut blink, mut light) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..41 {
                a.ui.popup = None;
                a.compose();
                let t = Instant::now();
                text_menu(&mut a);
                open.push(ms(t));
                a.ui.caret_on = !a.ui.caret_on;
                let t = Instant::now();
                a.compose();
                blink.push(ms(t));
                if let Some(p) = a.ui.popup.as_mut() {
                    p.root_mut().hover = Some(2);
                }
                let t = Instant::now();
                a.compose();
                light.push(ms(t));
            }
            let glass = if opaque { "opaque " } else { "frosted" };
            println!(
                "scale {scale} {glass}: opens {:.2} ms, caret held {:.2} ms, row lit {:.2} ms",
                median(open),
                median(blink),
                median(light)
            );
        }
    }
    crate::ui::set_high_contrast(false);
}
