//! The main window's scroll bars on `BarPointer`: the track pages again while it is held, the
//! thumb follows the pointer, and losing the window's focus lets go. Pointer events are made the
//! way the window gets them; time is the `now` the timers are given.

use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::keys::{Key, KeyName};
use mdedit_highlight::DocId;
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

/// Focus loss in the middle of a held track lets go on every card list, as it does for the
/// window's own bars: the hold and its repeat are dropped, the offset stays, and no page comes
/// later. One scenario per card list; time is the `now` the timers are given.
#[test]
fn losing_focus_lets_go_of_a_held_track_on_every_card() {
    fn hold_loses(
        a: &mut App,
        track: Rect,
        held: &dyn Fn(&mut App) -> bool,
        deadline: &dyn Fn(&mut App) -> Option<Instant>,
        scroll: &dyn Fn(&mut App) -> f64,
        max: &dyn Fn(&mut App) -> f64,
        what: &str,
    ) {
        // Press on the side of the track that has room to page: below the thumb when the view
        // is in the top half, above it otherwise.
        let down = scroll(a) < max(a) / 2.0;
        let at = if down {
            (track.cx(), track.bottom() - 4.0)
        } else {
            (track.cx(), track.y + 4.0)
        };
        a.ui.mouse = at;
        a.left_press();
        let at_press = scroll(a);
        assert!(
            deadline(a).is_some() && held(a),
            "{what}: the track is held and its repeat waits"
        );
        a.on_window_event(WindowEvent::Focused(false));
        assert!(
            !held(a) && deadline(a).is_none(),
            "{what}: the focus loss drops the hold and the repeat"
        );
        a.timers(Instant::now() + Duration::from_secs(5));
        assert_eq!(scroll(a), at_press, "{what}: no page after the focus left");
        // A release that comes later is nobody's.
        a.left_release();
        assert!(!held(a) && deadline(a).is_none(), "{what}: held");
    }

    // The AI review's changes list.
    {
        let dir = scratch("bars-card-ai");
        let old: String = (1..=400)
            .map(|i| format!("Line {i} of the notes.\n"))
            .collect();
        let new: String = (1..=400)
            .map(|i| {
                if i % 20 == 0 {
                    format!("Line {i} of the NOTES.\n")
                } else {
                    format!("Line {i} of the notes.\n")
                }
            })
            .collect();
        std::fs::write(dir.join("a.md"), &old).unwrap();
        std::fs::write(dir.join("a-after.md"), &new).unwrap();
        let mut a = app();
        open_now(&mut a, &dir.join("a.md"));
        a.ai_demo("review-long");
        assert!(a.ai.review().is_some(), "a review");
        a.compose();
        let (track, _) = {
            let rv = a.ai.review().expect("the review");
            crate::hunks_ui::bar(rv.list.area, &rv.list).expect("a scrollbar")
        };
        let held = |a: &mut App| a.ai.review().unwrap().list.bar.held().is_some();
        let deadline = |a: &mut App| a.ai.review().unwrap().list.bar.deadline();
        let scroll = |a: &mut App| f64::from(a.ai.review().unwrap().list.scroll);
        let max = |a: &mut App| {
            let rv = a.ai.review().unwrap();
            f64::from(rv.list.content - rv.list.area.h)
        };
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the review list",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The task window's files list.
    {
        let dir = scratch("bars-card-task");
        let files: Vec<PathBuf> = (0..60)
            .map(|i| {
                let p = dir.join(format!("note{i}.md"));
                std::fs::write(&p, "# A file\n").expect("a file");
                p
            })
            .collect();
        let mut a = app();
        a.session_path = Some(dir.join("settings.ini"));
        a.library_rows();
        std::fs::create_dir_all(dir.join("library")).expect("library");
        a.task_open(crate::task_ui::TaskKind::File, files);
        a.compose();
        let (track, _) = a
            .task
            .as_ref()
            .and_then(|s| s.list.bar())
            .expect("a scrollbar");
        let held = |a: &mut App| a.task.as_ref().unwrap().list.bar.held().is_some();
        let deadline = |a: &mut App| a.task.as_ref().unwrap().list.bar.deadline();
        let scroll = |a: &mut App| f64::from(a.task.as_ref().unwrap().list.scroll);
        let max = |a: &mut App| f64::from(a.task.as_ref().unwrap().list.max_scroll());
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the task list",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The sent card over the task window.
    {
        let dir = scratch("bars-card-sent");
        let files: Vec<PathBuf> = (0..2)
            .map(|i| {
                let p = dir.join(format!("room{i}.png"));
                std::fs::write(&p, b"not read").expect("picture");
                p
            })
            .collect();
        let mut a = app();
        a.session_path = Some(dir.join("settings.ini"));
        a.library_rows();
        std::fs::create_dir_all(dir.join("library")).expect("library");
        a.docs.prefs.ai_connection = mdedit_core::ai::Connection::ClaudeApi;
        a.task_open(crate::task_ui::TaskKind::Notes, files);
        if let Some(s) = a.task.as_mut() {
            s.instruction
                .set_text(&"Write one short note per room, with its pictures. ".repeat(160));
        }
        let card = crate::sent_card::SentCard::of(a.task.as_ref().expect("open"), &[]);
        a.task.as_mut().expect("open").sent = Some(card);
        a.compose();
        let (track, _) = {
            let c = a
                .task
                .as_ref()
                .and_then(|s| s.sent.as_ref())
                .expect("the card");
            mdshared_ui::scroll::scrollbar(c.body, c.content, c.body.h, c.scroll)
                .expect("a scrollbar")
        };
        let held = |a: &mut App| {
            a.task
                .as_ref()
                .unwrap()
                .sent
                .as_ref()
                .unwrap()
                .bar
                .held()
                .is_some()
        };
        let deadline = |a: &mut App| {
            a.task
                .as_ref()
                .unwrap()
                .sent
                .as_ref()
                .unwrap()
                .bar
                .deadline()
        };
        let scroll =
            |a: &mut App| f64::from(a.task.as_ref().unwrap().sent.as_ref().unwrap().scroll);
        let max =
            |a: &mut App| f64::from(a.task.as_ref().unwrap().sent.as_ref().unwrap().max_scroll());
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the sent card",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The plan card's tree of notes.
    {
        let dir = scratch("bars-card-plan");
        let files: Vec<PathBuf> = (0..2)
            .map(|i| {
                let p = dir.join(format!("room{i}.png"));
                std::fs::write(&p, b"not read").expect("picture");
                p
            })
            .collect();
        let notes: Vec<serde_json::Value> = (0..64usize)
            .map(|i| {
                let body = if i == 0 {
                    (0..400)
                        .map(|_| "A line of the note, long enough to wrap a few times.\n")
                        .collect::<String>()
                } else {
                    "Short.\n".to_string()
                };
                serde_json::json!({
                    "title": format!("Note {i}"),
                    "sections": ["House"],
                    "body": body,
                })
            })
            .collect();
        let answer = serde_json::json!({"version": 1, "notes": notes, "unused": []}).to_string();
        let mut a = app();
        a.session_path = Some(dir.join("settings.ini"));
        a.library_rows();
        std::fs::create_dir_all(dir.join("library")).expect("library");
        a.task_open(crate::task_ui::TaskKind::Notes, files);
        let ids: Vec<usize> = (0..2).collect();
        {
            let s = a.task.as_mut().expect("open");
            s.dest = crate::task_ui::DestChoice::New("House".to_string());
            s.notes_run = Some(crate::notes_task::Run {
                batches: vec![(0..2).collect()],
                answered: vec![0],
                next: 1,
                looks: Vec::new(),
                arranged: mdedit_core::notes_ai::read_arrange(&answer, &ids).ok(),
                ..crate::notes_task::Run::default()
            });
        }
        a.notes_plan_show();
        assert!(a.notes_plan_open(), "the plan card is open");
        a.compose();
        let (track, _) = {
            let c = a.notes_plan.as_ref().expect("the card");
            mdshared_ui::scroll::scrollbar(
                c.tree_area,
                c.tree_content,
                c.tree_area.h,
                c.tree_scroll,
            )
            .expect("a scrollbar")
        };
        let held = |a: &mut App| a.notes_plan.as_ref().unwrap().tree_bar.held().is_some();
        let deadline = |a: &mut App| a.notes_plan.as_ref().unwrap().tree_bar.deadline();
        let scroll = |a: &mut App| f64::from(a.notes_plan.as_ref().unwrap().tree_scroll);
        let max = |a: &mut App| {
            f64::from(
                a.notes_plan
                    .as_ref()
                    .unwrap()
                    .max_scroll(crate::notes_plan_ui::Bar::Tree),
            )
        };
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the plan tree",
        );
        // The page of the note the card shows, the other of the card's two bars.
        let (track, _) = {
            let c = a.notes_plan.as_ref().expect("the card");
            mdshared_ui::scroll::scrollbar(
                c.page_area,
                c.page_content,
                c.page_area.h,
                c.page_scroll,
            )
            .expect("a scrollbar")
        };
        let held = |a: &mut App| a.notes_plan.as_ref().unwrap().page_bar.held().is_some();
        let deadline = |a: &mut App| a.notes_plan.as_ref().unwrap().page_bar.deadline();
        let scroll = |a: &mut App| f64::from(a.notes_plan.as_ref().unwrap().page_scroll);
        let max = |a: &mut App| {
            f64::from(
                a.notes_plan
                    .as_ref()
                    .unwrap()
                    .max_scroll(crate::notes_plan_ui::Bar::Page),
            )
        };
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the plan page",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The filing review's rows and its comparison.
    {
        let mut a = app();
        a.size = (520, 600);
        assert!(a.parts_demo("parts-review"), "the card opens");
        a.compose();
        let (track, _) = {
            let c = a.parts_review.as_deref().expect("the card");
            c.list.bars(c.list_area).0.expect("a scrollbar")
        };
        let held = |a: &mut App| a.parts_review.as_deref().unwrap().list.held().is_some();
        let deadline = |a: &mut App| a.parts_review.as_deref().unwrap().list.deadline();
        let scroll = |a: &mut App| a.parts_review.as_deref().unwrap().list.offset().1;
        let max = |a: &mut App| a.parts_review.as_deref().unwrap().list.max().1;
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the parts rows",
        );
    }
    {
        let mut a = super::parts_review::tests::long_diff(1280, 800);
        let (track, _) = {
            let c = a.parts_review.as_deref().expect("the card");
            crate::hunks_ui::bar(c.diff.area, &c.diff).expect("a scrollbar")
        };
        let held = |a: &mut App| a.parts_review.as_deref().unwrap().diff.bar.held().is_some();
        let deadline = |a: &mut App| a.parts_review.as_deref().unwrap().diff.bar.deadline();
        let scroll = |a: &mut App| f64::from(a.parts_review.as_deref().unwrap().diff.scroll);
        let max = |a: &mut App| {
            let c = a.parts_review.as_deref().unwrap();
            f64::from(c.diff.content - c.diff.area.h)
        };
        hold_loses(
            &mut a,
            track,
            &held,
            &deadline,
            &scroll,
            &max,
            "the parts diff",
        );
    }
}

/// The top row of the tab `id`.
fn top_of(a: &App, id: DocId) -> f64 {
    let i = a.docs.index_of_id(id).expect("the tab is open");
    a.docs.tabs[i].ready().expect("read").view.top
}

/// A key with Ctrl held, as the window gets it.
fn ctrl_key(a: &mut App, key: KeyName) {
    a.mods = Mods {
        ctrl: true,
        ..Mods::default()
    };
    a.key_pressed(Key::Name(key), None);
    a.mods = Mods::default();
}

/// Review of #46, 1: a held bar kept the pane it was on, not the document, so once another
/// document was shown there (Ctrl+Tab, a tab clicked or closed, a file opened, the other pane
/// given the keyboard) the next move or repeat scrolled that one. Each route, with the thumb
/// held and dragged a little, and with the track held and its repeat waiting: after it, a move
/// and a due repeat scroll nothing, and the hold is gone.
#[test]
fn a_held_bar_never_scrolls_the_document_shown_after_it() {
    type Route = fn(&mut App, DocId);
    let routes: [(&str, Route); 5] = [
        ("Ctrl+Tab", |a, _| ctrl_key(a, KeyName::Tab)),
        // The pointer went to the tab with the bar held (which dragged the thumb, as it should),
        // and a press came with no release before it (winit lost it); the release comes last.
        ("a tab clicked", |a, _| a.left_press()),
        ("the tab closed", |a, _| ctrl_key(a, KeyName::Char('w'))),
        ("a file dropped", |a, to| {
            let i = a.docs.index_of_id(to).unwrap();
            let path = a.docs.tabs[i].path.clone().unwrap();
            a.on_window_event(WindowEvent::DroppedFile(path));
        }),
        ("the other pane given the keyboard", |a, _| {
            a.key_pressed(Key::Name(KeyName::F(8)), None)
        }),
    ];
    for (what, route) in routes {
        for thumb in [true, false] {
            let what = format!("{what}, {}", if thumb { "thumb" } else { "track" });
            let dir = scratch("bars-doc");
            let text: String = (0..6000).map(|i| format!("line {i}\n")).collect();
            for name in ["b.txt", "c.txt", "a.txt"] {
                std::fs::write(dir.join(name), &text).unwrap();
            }
            let mut a = app();
            for name in ["b.txt", "c.txt", "a.txt"] {
                open_now(&mut a, &dir.join(name));
            }
            let id = |a: &App, i: usize| a.docs.tabs[i].id;
            let (held_on, to) = (id(&a, 2), id(&a, 0));
            if what.starts_with("the other pane") {
                // Shift+F8: the tab after the active one (the first) in the second pane.
                a.mods = Mods {
                    shift: true,
                    ..Mods::default()
                };
                a.key_pressed(Key::Name(KeyName::F(8)), None);
                a.mods = Mods::default();
                assert_eq!(a.docs.other, Some(to), "{what}: split");
            }
            a.compose();
            assert_eq!(a.docs.active_doc().unwrap().id, held_on, "{what}");
            let (track, bar_thumb) = a.text_bars(0).unwrap().0.unwrap();
            let (x, y) = if thumb {
                (bar_thumb.cx(), bar_thumb.cy())
            } else {
                (track.cx(), track.bottom() - 4.0)
            };
            press_at(&mut a, x, y);
            if thumb {
                a.pointer_moved(x, y + 40.0);
            }
            assert!(
                top_of(&a, held_on) > 0.0,
                "{what}: the held bar scrolled its document"
            );
            if what.starts_with("a tab clicked") {
                let i = a.docs.index_of_id(to).unwrap();
                let r = a.hit_rect(Hit::Tab(i)).expect("the tab is drawn");
                a.pointer_moved(r.cx(), r.cy());
            }
            let held_top = top_of(&a, held_on);
            let due = a.ui.bars.deadline();
            assert_eq!(due.is_some(), !thumb, "{what}");

            route(&mut a, to);
            a.compose();
            let shown = a.docs.active_doc().unwrap().id;
            assert_ne!(shown, held_on, "{what}: another document has the pane");
            let shown_top = top_of(&a, shown);

            a.pointer_moved(x, y + 300.0);
            if let Some(due) = due {
                a.timers(due + Duration::from_millis(500));
            }
            near(
                top_of(&a, shown),
                shown_top,
                &format!("{what}: the shown one"),
            );
            if a.docs.index_of_id(held_on).is_some() {
                near(
                    top_of(&a, held_on),
                    held_top,
                    &format!("{what}: the held one"),
                );
            }
            assert!(
                a.ui.bars.held().is_none() && a.ui.bars.deadline().is_none(),
                "{what}: the hold is gone"
            );
            assert!(
                !matches!(a.ui.drag, Some(Drag::Thumb { .. })) && a.ui.bar_hold.is_none(),
                "{what}: the drag is gone"
            );
            a.left_release();
            near(
                top_of(&a, shown),
                shown_top,
                &format!("{what}: after the release"),
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Review of #46, 2: a thumb held while a resize takes its bar away (the text now fits). The
/// toolkit lets go of the thumb and waits for the release; the window must still give it that
/// release, and must not drag the thumb some other way meanwhile. Before, a move after the bar
/// came back jumped the thumb to the pointer (`thumb_to`, with the old grab), and the release
/// never reached the toolkit, which went on waiting for it.
#[test]
fn a_thumb_whose_bar_goes_away_mid_hold_neither_jumps_nor_stays_held() {
    use winit::dpi::PhysicalSize;
    let dir = scratch("bars-vanish");
    let text: String = (0..80).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("a.txt"), text).unwrap();
    let mut a = app();
    open_now(&mut a, &dir.join("a.txt"));
    a.compose();
    let (_, thumb) = a.text_bars(0).unwrap().0.expect("a bar at 800 px");
    let (x, y) = (thumb.cx(), thumb.cy());
    press_at(&mut a, x, y);
    a.pointer_moved(x, y + 20.0);
    assert!(top(&a) > 0.0, "the thumb was dragged");

    // Taller: the text fits and the bar goes.
    a.on_window_event(WindowEvent::Resized(PhysicalSize::new(1280, 2400)));
    a.compose();
    assert!(a.text_bars(0).unwrap().0.is_none(), "no bar at 2400 px");
    a.pointer_moved(x, y + 60.0);
    let gone = top(&a);

    // Back: the bar is there again, and the pointer far from where the thumb is.
    a.on_window_event(WindowEvent::Resized(PhysicalSize::new(1280, 800)));
    a.compose();
    assert!(a.text_bars(0).unwrap().0.is_some(), "the bar is back");
    let back = top(&a);
    for to in [y + 200.0, y + 400.0] {
        a.pointer_moved(x, to);
        near(top(&a), back, "a move after the bar came back");
    }
    assert!(
        a.ui.bars.held().is_none(),
        "the toolkit let go of the thumb"
    );
    let _ = gone;

    // Released away from the bar: nothing is held or waited for.
    a.pointer_moved(x - 300.0, y + 400.0);
    a.left_release();
    near(top(&a), back, "the release");
    assert!(a.ui.drag.is_none() && a.ui.bar_hold.is_none());
    let mut idle = a.ui.bars;
    idle.cancel();
    assert_eq!(
        a.ui.bars, idle,
        "the toolkit holds nothing and waits for no release"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
