//! The five modal tip hits drive the window's existing Tooltip and draw above the modal card.

use super::{files_tests::app, *};
use crate::keys::{Key, KeyName};
use crate::task_ui::{DestChoice, Hit as TaskHit, TaskKind, TaskScreen, tip};
use winit::event::MouseScrollDelta;

const DELAY: Duration = Duration::from_millis(500);

fn window() -> App {
    let mut a = app();
    a.size = (520, 600);
    a.docs.prefs.animations = false;
    let mut task = TaskScreen::new(
        TaskKind::Parts,
        Vec::new(),
        DestChoice::Decide,
        Vec::new(),
        "Claude".into(),
    );
    task.ai_on = true;
    a.task = Some(task);
    a.compose();
    a
}

fn segment(a: &App, kind: TaskKind) -> Rect {
    a.task
        .as_ref()
        .unwrap()
        .hits
        .iter()
        .find(|(h, _)| *h == TaskHit::Kind(kind))
        .unwrap()
        .1
}

fn show(a: &mut App, kind: TaskKind) -> Rect {
    let r = segment(a, kind);
    a.pointer_moved(r.cx(), r.cy());
    if let Some(due) = a.ui.tip.deadline() {
        a.timers(due);
    }
    let over = a.ui.tip.shown().expect("the task's tip shows");
    assert_eq!(over.key, Hit::TaskSegment(kind));
    assert_eq!(over.anchor, r);
    r
}

#[test]
fn every_tip_has_its_own_text_and_a_truthful_ai_off_variant() {
    use TaskKind::*;
    let verbs = [
        "Writes new notes",
        "Puts the files",
        "Cuts each file",
        "Changes each file",
        "Moves parts",
    ];
    for (task, verb) in TaskKind::ALL.into_iter().zip(verbs) {
        let on = tip(task, true);
        let off = tip(task, false);
        assert!(on.starts_with(verb) && off.starts_with(verb));
        assert_ne!(on, off);
        assert!(off.ends_with(if matches!(task, Rewrite | Parts) {
            "The AI is off, and this needs it: Settings › AI turns it on."
        } else {
            "The AI is off: nothing is sent, and the plan is made here."
        }));
    }
}

#[test]
fn a_task_tip_waits_500_ms_from_rest_then_its_neighbour_shows_at_once() {
    let mut a = window();
    let t0 = Instant::now();
    let file = segment(&a, TaskKind::File);
    let edit = segment(&a, TaskKind::Rewrite);
    a.task_point_tip(Some((TaskKind::File, file)), (file.cx(), file.cy()), || t0);
    let rest = t0 + Duration::from_millis(100);
    a.task_point_tip(
        Some((TaskKind::File, file)),
        (file.cx() + 1.0, file.cy()),
        || rest,
    );
    assert_eq!(a.ui.tip.deadline(), Some(rest + DELAY));
    a.timers(rest + DELAY - Duration::from_millis(1));
    assert!(a.ui.tip.shown().is_none());
    a.timers(rest + DELAY);
    assert_eq!(
        a.ui.tip.shown().unwrap().key,
        Hit::TaskSegment(TaskKind::File)
    );
    a.task_point_tip(
        Some((TaskKind::Rewrite, edit)),
        (edit.cx(), edit.cy()),
        || rest + DELAY,
    );
    assert_eq!(
        a.ui.tip.shown().unwrap().key,
        Hit::TaskSegment(TaskKind::Rewrite)
    );
    assert!(a.ui.tip.deadline().is_none());
}

#[test]
fn pressing_a_task_segment_suppresses_its_tip_until_the_pointer_leaves() {
    let mut a = window();
    let r = show(&mut a, TaskKind::Parts);
    a.left_press();
    a.left_release();
    assert!(a.ui.tip.shown().is_none());
    a.pointer_moved(r.cx() + 1.0, r.cy());
    a.timers(Instant::now() + DELAY);
    assert!(a.ui.tip.shown().is_none() && a.ui.tip.deadline().is_none());
    // A key may forget the last tip point, but leaving still clears suppression.
    a.key_pressed(Key::Name(KeyName::Tab), None);
    a.pointer_moved(5.0, 5.0);
    show(&mut a, TaskKind::Parts);
}

#[test]
fn key_scroll_add_menu_and_lost_press_hide_the_task_tip() {
    let mut a = window();
    show(&mut a, TaskKind::Notes);
    a.key_pressed(Key::Name(KeyName::Tab), None);
    assert!(a.ui.tip.shown().is_none() && a.ui.tip.deadline().is_none());
    show(&mut a, TaskKind::File);
    a.wheel(MouseScrollDelta::LineDelta(0.0, -1.0));
    assert!(a.ui.tip.shown().is_none() && a.ui.tip.deadline().is_none());
    show(&mut a, TaskKind::Split);
    a.task_add_menu();
    assert!(a.ui.tip.shown().is_none() && a.ui.tip.deadline().is_none());
    a.task_key(Some(KeyName::Escape), None);
    show(&mut a, TaskKind::Rewrite);
    a.end_held();
    assert!(a.ui.tip.shown().is_none() && a.ui.tip.deadline().is_none());
}

#[test]
fn a_wrapped_tip_paints_over_the_card_and_leaves_the_title_tips_unchanged() {
    let mut a = window();
    let r = segment(&a, TaskKind::Parts);
    a.pointer_moved(r.cx(), r.cy());
    a.compose();
    let pixels = a.screen.pixels.clone();
    assert!(a.ui.tip.tick(a.ui.tip.deadline().unwrap()));
    a.redraw();
    a.compose();
    let tip = mdshared_ui::overlay::Bubble::tip_wrapped(
        &mut mdshared_ui::gfx::Painter::new(&mut a.screen, &mut a.gfx, 1.0),
        &tip(TaskKind::Parts, true),
        r,
        520.0,
        600.0,
        340.0,
    )
    .rect();
    assert!(tip.y >= r.bottom() && tip.right() <= 512.0 && tip.h > 26.0);
    assert!(
        (tip.y.ceil() as usize..tip.bottom().floor() as usize).any(|y| {
            let left = (y * 520 + tip.x.ceil() as usize) * 4;
            let right = (y * 520 + tip.right().floor() as usize) * 4;
            a.screen.pixels[left..right] != pixels[left..right]
        }),
        "tooltip covers the card"
    );
    a.task_close();
    assert!(a.ui.tip.shown().is_none());
    let key = Hit::WinClose;
    let expected = chrome::tooltip(key, &a.docs, a.maximized).unwrap();
    let now = Instant::now();
    a.update_tip(Some(key), (10.0, 10.0), now);
    a.timers(now + DELAY);
    assert_eq!(a.ui.tip.shown().unwrap().text, expected);
}

#[test]
fn a_move_on_a_still_shown_segment_does_not_touch_the_tip_or_queue_a_frame() {
    let mut a = window();
    let r = show(&mut a, TaskKind::Parts);
    a.compose();
    let start = a.ui.tip.shown().unwrap().text.as_ptr();
    let point = a.ui.tip_point;
    a.wants_frame = false;
    a.task_point_tip(Some((TaskKind::Parts, r)), (r.cx() + 1.0, r.cy()), || {
        panic!("no timer work")
    });
    const MOVES: u32 = 100_000;
    let clock = Instant::now();
    for i in 0..MOVES {
        let x = std::hint::black_box(r.cx() + (i % 2) as f32);
        a.pointer_moved(x, r.cy());
    }
    let ns = clock.elapsed().as_nanos() as f64 / f64::from(MOVES);
    eprintln!("{MOVES} unchanged task pointer moves: {ns:.1} ns/move, no new frame or tip update");
    assert!(!a.wants_frame);
    assert!(a.ui.tip.deadline().is_none());
    assert_eq!(a.ui.tip.shown().unwrap().text.as_ptr(), start);
    assert_eq!(a.ui.tip_point, point);
}
