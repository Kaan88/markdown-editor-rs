//! The main window's scroll bars on `BarPointer`: the track pages again while it is held, the
//! thumb follows the pointer, and losing the window's focus lets go. Pointer events are made the
//! way the window gets them; time is the `now` the timers are given.

use super::files_tests::{app, open_now, scratch};
use super::*;
use std::time::Duration;
use winit::event::WindowEvent;

fn long_doc() -> (App, std::path::PathBuf) {
    let dir = scratch("bars");
    let text: String = (0..6000).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("a.txt"), text).unwrap();
    let mut a = app();
    open_now(&mut a, &dir.join("a.txt"));
    a.compose();
    (a, dir)
}

fn top(a: &App) -> f64 {
    a.docs.active_ready().unwrap().view.top
}

fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-3, "{what}: {got} is not {want}");
}

fn press_at(a: &mut App, x: f32, y: f32) {
    a.pointer_moved(x, y);
    a.left_press();
}

#[test]
fn holding_the_track_pages_again_after_200_ms_then_every_50_and_stops_at_the_pointer() {
    let (mut a, dir) = long_doc();
    let (track, thumb) = a.text_bars(0).unwrap().0.expect("a vertical bar");
    let page = a.text_bars(0).unwrap().2.view_lines - 1.0;
    // Press near the bottom of the track, far below the thumb.
    let (x, y) = (track.cx(), track.bottom() - 4.0);
    assert!(y > thumb.bottom() + 20.0);
    assert_eq!(top(&a), 0.0);
    press_at(&mut a, x, y);
    near(
        top(&a),
        page,
        "one page at the press, a row of the old one kept in view",
    );
    let due = a.ui.bars.deadline().expect("a repeat is waiting");
    let pressed_at = due - Duration::from_millis(200);
    a.timers(pressed_at + Duration::from_millis(199));
    near(top(&a), page, "nothing at 199 ms");
    a.timers(due);
    near(top(&a), 2.0 * page, "a page at 200 ms");
    assert_eq!(a.ui.bars.deadline(), Some(due + Duration::from_millis(50)));
    a.timers(due + Duration::from_millis(50));
    near(top(&a), 3.0 * page, "then one every 50 ms");
    // Let go: the repeat ends and no wake is asked for.
    a.left_release();
    assert!(a.ui.bars.deadline().is_none());
    assert!(a.ui.drag.is_none());
    a.timers(due + Duration::from_millis(500));
    near(top(&a), 3.0 * page, "nothing after the release");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_repeat_stops_when_the_thumb_reaches_the_pointer() {
    let (mut a, dir) = long_doc();
    let (track, thumb) = a.text_bars(0).unwrap().0.unwrap();
    // Just below the thumb: the first page already brings the thumb past it.
    press_at(&mut a, track.cx(), thumb.bottom() + 3.0);
    let after_press = top(&a);
    assert!(after_press > 0.0);
    let due = a.ui.bars.deadline().unwrap();
    a.timers(due);
    near(
        top(&a),
        after_press,
        "the thumb passed the pointer: no second page",
    );
    assert!(
        a.ui.bars.deadline().is_none(),
        "and nothing is left to wake for"
    );
    a.left_release();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_thumb_held_does_not_jump_and_follows_the_pointer() {
    let (mut a, dir) = long_doc();
    let (track, thumb) = a.text_bars(0).unwrap().0.unwrap();
    let (x, y) = (thumb.cx(), thumb.cy());
    press_at(&mut a, x, y);
    near(top(&a), 0.0, "the press moves nothing");
    assert!(matches!(a.ui.drag, Some(Drag::Thumb { .. })));
    // Past the bar's own width and down: the offset is still the pointer's along the bar.
    a.pointer_moved(x - 200.0, y + 40.0);
    let moved = top(&a);
    assert!(moved > 0.0, "{moved}");
    a.pointer_moved(x, track.bottom() + 500.0);
    let (_, end) = (0, a.text_bars(0).unwrap().2);
    assert!(
        top(&a) >= end.rows as f64 - end.view_lines - 1.0,
        "{} at the end",
        top(&a)
    );
    a.left_release();
    assert!(a.ui.drag.is_none() && a.ui.bars.held().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Winit sends no release when the window loses the mouse in the middle of a hold: the focus
/// loss drops the hold and its deadline, and the offset stays.
#[test]
fn losing_focus_drops_a_held_track_and_its_repeat() {
    let (mut a, dir) = long_doc();
    let (track, _) = a.text_bars(0).unwrap().0.unwrap();
    press_at(&mut a, track.cx(), track.bottom() - 4.0);
    let held = top(&a);
    assert!(a.ui.bars.deadline().is_some() && a.ui.bars.held().is_some());
    a.on_window_event(WindowEvent::Focused(false));
    assert!(a.ui.bars.held().is_none() && a.ui.bars.deadline().is_none());
    assert!(a.ui.drag.is_none());
    a.timers(Instant::now() + Duration::from_secs(5));
    near(top(&a), held, "no page after the focus left");
    // A release that comes later is nobody's.
    a.left_release();
    near(top(&a), held, "held");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_idle_window_has_no_bar_deadline() {
    let (mut a, dir) = long_doc();
    a.compose();
    assert!(a.ui.bars.deadline().is_none());
    assert!(a.ui.bars.held().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
