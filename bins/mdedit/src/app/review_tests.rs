//! The AI review with a tick per change (`docs/ai-library-plan.md` 5.5, D-077), driven through
//! the whole app: Apply puts in what is ticked as one undo step, Space and F7 move through the
//! changes, the scrollbar and F7 reach the last change of a long list, a long line is drawn whole,
//! an unticked change draws dimmed, Copy result copies what Apply would put in, and the preview's
//! page is made again 150 ms after a tick. The text of every case is a file and its rewrite
//! `<name>-after.md` beside it, which `--ai-demo review-hunks` reads.

use super::ai_events::COPIED;
use super::files_tests::{app, open_now, scratch};
use super::*;
use crate::ai::{Hit as AiHit, Panel};
use crate::commands::CommandId as C;
use crate::hunks_ui::{Hit as ListHit, Item, Kind};
use crate::keys::{self, KeyName};
use mdedit_core::hunks::Hunks;

/// Twelve one-letter lines; the rewrite changes four of them, apart from each other.
const OLD: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";
const NEW: &str = "a\nB\nc\nd\nE\nf\ng\nH\ni\nj\nK\nl\n";

/// A review of `old` → `new` on a document of its own, drawn once.
fn reviewing(tag: &str, old: &str, new: &str, kind: &str) -> (App, PathBuf) {
    let dir = scratch(tag);
    std::fs::write(dir.join("a.md"), old).unwrap();
    std::fs::write(dir.join("a-after.md"), new).unwrap();
    let mut a = app();
    open_now(&mut a, &dir.join("a.md"));
    a.ai_demo(kind);
    assert!(matches!(a.ai.panel, Some(Panel::Review(_))), "a review");
    a.compose();
    (a, dir)
}

fn rv(a: &mut App) -> &mut crate::ai::Review {
    a.ai.review().expect("a review")
}

fn text(a: &App) -> String {
    a.docs.active_ready().unwrap().buffer.rope().to_string()
}

fn tick(a: &mut App, i: usize) {
    a.ai_review_action(AiHit::List(ListHit::Tick(i)));
}

fn key(a: &mut App, name: KeyName, shift: bool) {
    a.mods.shift = shift;
    a.key_pressed(keys::Key::Name(name), None);
    a.mods.shift = false;
    a.compose();
}

#[test]
fn apply_puts_in_what_is_ticked_as_one_undo_step() {
    let (mut a, dir) = reviewing("rv-apply", OLD, NEW, "review-hunks");
    assert_eq!(rv(&mut a).hunks.len(), 4);
    tick(&mut a, 1);
    tick(&mut a, 3);
    assert_eq!(rv(&mut a).hunks.ticked(), 2);
    a.compose();
    key(&mut a, KeyName::Enter, false);
    assert!(a.ai.panel.is_none(), "applied");
    assert_eq!(text(&a), "a\nB\nc\nd\ne\nf\ng\nH\ni\nj\nk\nl\n");
    a.command(C::Undo);
    assert_eq!(text(&a), OLD, "one Ctrl+Z brings everything back");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_every_change_ticked_apply_is_the_result_to_the_byte() {
    let (mut a, dir) = reviewing("rv-all", OLD, NEW, "review-hunks");
    key(&mut a, KeyName::Enter, false);
    assert_eq!(text(&a), NEW);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn focus_loss_cancels_a_press_on_apply() {
    let (mut a, dir) = reviewing("rv-focus-apply", OLD, NEW, "review-hunks");
    let (_, button) = a.ai.hits.iter().find(|(h, _)| *h == AiHit::Apply).unwrap();
    a.ui.mouse = (button.cx(), button.cy());
    a.left_press();
    assert_eq!(a.ai.pressed, Some(AiHit::Apply));
    a.on_window_event(WindowEvent::Focused(false));
    a.left_release();
    assert!(a.ai.review().is_some());
    assert_eq!(text(&a), OLD);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_nothing_ticked_apply_cannot_be_pressed_and_changes_nothing() {
    let (mut a, dir) = reviewing("rv-none", OLD, NEW, "review-hunks");
    a.ai_review_action(AiHit::UntickAll);
    a.compose();
    assert!(
        !a.ai.hits.iter().any(|(h, _)| *h == AiHit::Apply),
        "no Apply to press"
    );
    key(&mut a, KeyName::Enter, false);
    assert!(a.ai.review().is_some(), "the review stays");
    assert_eq!(text(&a), OLD);
    a.ai_review_action(AiHit::TickAll);
    a.compose();
    assert!(a.ai.hits.iter().any(|(h, _)| *h == AiHit::Apply));
    assert_eq!(rv(&mut a).hunks.ticked(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn f7_moves_between_changes_and_space_ticks_the_current_one() {
    let (mut a, dir) = reviewing("rv-keys", OLD, NEW, "review-hunks");
    // The demo starts on the third change.
    assert_eq!(rv(&mut a).list.current, 2);
    key(&mut a, KeyName::F(7), false);
    assert_eq!(rv(&mut a).list.current, 3);
    key(&mut a, KeyName::F(7), false);
    assert_eq!(rv(&mut a).list.current, 3, "stops at the last");
    key(&mut a, KeyName::F(7), true);
    key(&mut a, KeyName::F(7), true);
    assert_eq!(rv(&mut a).list.current, 1);
    key(&mut a, KeyName::Space, false);
    assert!(!rv(&mut a).hunks.is_ticked(1));
    assert!(rv(&mut a).hunks.is_ticked(0) && rv(&mut a).hunks.is_ticked(2));
    key(&mut a, KeyName::Space, false);
    assert!(rv(&mut a).hunks.is_ticked(1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 400 lines with a change every 20 lines: 20 changes, far longer than the list is high.
fn long() -> (String, String) {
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
    (old, new)
}

#[test]
fn the_last_change_of_a_400_line_file_is_reached_by_f7() {
    let (old, new) = long();
    let (mut a, dir) = reviewing("rv-f7", &old, &new, "review-long");
    let n = rv(&mut a).hunks.len();
    assert_eq!(n, 20);
    let last = n - 1;
    // The demo starts far down; back to the first change.
    a.ai_review_action(AiHit::Mark(0));
    a.compose();
    assert_eq!(rv(&mut a).list.current, 0);
    assert!(!rv(&mut a).list.visible(last), "not in view to begin with");
    for _ in 0..n {
        key(&mut a, KeyName::F(7), false);
    }
    assert_eq!(rv(&mut a).list.current, last);
    assert!(rv(&mut a).list.visible(last), "scrolled to it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_change_is_reached_by_dragging_the_scrollbar() {
    let (old, new) = long();
    let (mut a, dir) = reviewing("rv-drag", &old, &new, "review-long");
    // From the first change, so that it is the drag that moves it, not where the demo left it.
    a.ai_review_action(AiHit::Mark(0));
    a.compose();
    let before = rv(&mut a).list.scroll;
    assert!(
        before < rv(&mut a).list.max_scroll(),
        "room to scroll before the drag"
    );
    let (track, thumb) = {
        let r = rv(&mut a);
        crate::hunks_ui::bar(r.list.area, &r.list).expect("a scrollbar: the list is long")
    };
    let (x, y) = (thumb.cx(), thumb.cy());
    a.ui.mouse = (x, y);
    a.ai_press();
    assert!(rv(&mut a).list.bar.held().is_some(), "the thumb is taken");
    a.ui.mouse = (x, track.bottom());
    a.ai_pointer(x, track.bottom());
    a.ai_release();
    a.compose();
    let r = rv(&mut a);
    assert_eq!(r.list.scroll, r.list.max_scroll(), "at the end");
    assert!(r.list.visible(r.hunks.len() - 1));
    assert!(r.list.bar.held().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// How far a check may be from its number.
fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-3, "{what}: {got} is not {want}");
}

#[test]
fn a_press_on_the_track_pages_towards_it_and_holds() {
    let (old, new) = long();
    let (mut a, dir) = reviewing("rv-track", &old, &new, "review-long");
    let (track, thumb) = {
        let r = rv(&mut a);
        crate::hunks_ui::bar(r.list.area, &r.list).unwrap()
    };
    // The demo starts far down the list; a press near the top of the track pages up.
    let before = f64::from(rv(&mut a).list.scroll);
    let view = f64::from(rv(&mut a).list.area.h);
    assert!(before > view, "{before} is past one page down");
    assert!(thumb.y >= track.y + 8.0, "the thumb is not at the very top");
    a.ui.mouse = (track.cx(), track.y + 4.0);
    a.ai_press();
    let after = f64::from(rv(&mut a).list.scroll);
    near(
        after,
        before - view * 0.9,
        "one page up, a tenth of the view kept",
    );
    assert!(
        rv(&mut a).list.bar.held().is_some() && rv(&mut a).list.bar.deadline().is_some(),
        "the track is held and its repeat is waiting"
    );
    a.ai_release();
    assert!(rv(&mut a).list.bar.held().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A held track pages once at the press, again 200 ms later and then every 50 ms, and the
/// release stops it. Time is the `now` the timers are given, as `bars_tests.rs` does.
#[test]
fn the_review_track_pages_again_while_held_and_stops_at_release() {
    let (old, new) = long();
    let (mut a, dir) = reviewing("rv-hold", &old, &new, "review-long");
    // From the first change, so the list starts near the top and a page is a page.
    a.ai_review_action(AiHit::Mark(0));
    a.compose();
    let start = f64::from(rv(&mut a).list.scroll);
    let (track, thumb) = {
        let r = rv(&mut a);
        crate::hunks_ui::bar(r.list.area, &r.list).expect("a scrollbar: the list is long")
    };
    let view = f64::from(rv(&mut a).list.area.h);
    let page = view * 0.9;
    assert!(start < page, "{start} is within a page of the top");
    assert!(thumb.y >= track.y + 8.0, "the thumb is not at the very top");
    // Press near the bottom of the track, far below the thumb.
    a.ui.mouse = (track.cx(), track.bottom() - 4.0);
    a.ai_press();
    near(
        f64::from(rv(&mut a).list.scroll),
        start + page,
        "one page at the press",
    );
    let due = rv(&mut a).list.bar.deadline().expect("a repeat is waiting");
    let pressed_at = due - std::time::Duration::from_millis(200);
    a.timers(pressed_at + std::time::Duration::from_millis(199));
    near(
        f64::from(rv(&mut a).list.scroll),
        start + page,
        "nothing at 199 ms",
    );
    a.timers(due);
    near(
        f64::from(rv(&mut a).list.scroll),
        start + 2.0 * page,
        "a page at 200 ms",
    );
    assert_eq!(
        rv(&mut a).list.bar.deadline(),
        Some(due + std::time::Duration::from_millis(50))
    );
    a.timers(due + std::time::Duration::from_millis(50));
    near(
        f64::from(rv(&mut a).list.scroll),
        start + 3.0 * page,
        "then one every 50 ms",
    );
    // Let go: the repeat ends and no wake is asked for.
    a.ai_release();
    assert!(
        rv(&mut a).list.bar.deadline().is_none() && rv(&mut a).list.bar.held().is_none(),
        "nothing held after the release"
    );
    a.timers(due + std::time::Duration::from_millis(500));
    near(
        f64::from(rv(&mut a).list.scroll),
        start + 3.0 * page,
        "nothing after the release",
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_300_character_line_is_drawn_whole() {
    let words: String = (0..60).map(|i| format!("word{i} ")).collect();
    let long_line = words.trim_end().to_string();
    assert!(long_line.len() > 300);
    let old = "short\nkeep\n".to_string();
    let new = format!("{long_line}\nkeep\n");
    let (mut a, dir) = reviewing("rv-wrap", &old, &new, "review-hunks");
    let lay = rv(&mut a).list.layout().expect("drawn").clone();
    let added = lay
        .items
        .iter()
        .find_map(|p| match &p.item {
            Item::Line {
                kind: Kind::Added,
                text,
                rows,
                ..
            } => Some((p.h, text.clone(), rows.clone())),
            _ => None,
        })
        .expect("the long line");
    assert!(added.2.len() >= 2, "it wraps: {:?}", added.2);
    assert!(
        added.0 >= 2.0 * crate::hunks_ui::LINE_H,
        "its row is taller"
    );
    let joined: String = added.2.iter().map(|r| &added.1[r.clone()]).collect();
    assert_eq!(joined, long_line, "every character is in some row");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The colour at the middle of the first added line of change `i`, as the window drew it.
fn added_pixel(a: &mut App, i: usize) -> [u8; 3] {
    let r = rv(a);
    let (area, scroll) = (r.list.area, r.list.scroll);
    let lay = r.list.layout().expect("drawn");
    let y = lay
        .items
        .iter()
        .find_map(|p| match &p.item {
            Item::Line {
                change: Some(c),
                kind: Kind::Added,
                ..
            } if *c == i => Some(p.y),
            _ => None,
        })
        .expect("an added line");
    // Far to the right of the text, on the tint alone.
    let (x, y) = (area.right() - 60.0, area.y + y - scroll + 10.0);
    let scale = a.scale;
    let (px, py) = ((x * scale) as u32, (y * scale) as u32);
    let o = ((py * a.screen.width + px) * 4) as usize;
    a.screen.pixels[o..o + 3].try_into().unwrap()
}

#[test]
fn a_change_that_is_not_ticked_is_drawn_dimmed_and_says_so() {
    let (mut a, dir) = reviewing("rv-dim", OLD, NEW, "review-hunks");
    // Change 2 (the third) is in view and ticked.
    let on = added_pixel(&mut a, 2);
    tick(&mut a, 2);
    a.compose();
    let off = added_pixel(&mut a, 2);
    assert_ne!(on, off, "the tint fades when the change is not taken");
    assert_eq!(
        crate::hunks_ui::header_note_drawn(2),
        Some(Some("not taken · the old text stays")),
        "and its header says the old text stays"
    );
    tick(&mut a, 2);
    a.compose();
    assert_eq!(added_pixel(&mut a, 2), on, "and comes back");
    assert_eq!(
        crate::hunks_ui::header_note_drawn(2),
        Some(Some("Space ticks or unticks")),
        "a taken, current change says how to untick it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn copy_result_copies_what_apply_would_put_in() {
    let (mut a, dir) = reviewing("rv-copy", OLD, NEW, "review-hunks");
    tick(&mut a, 0);
    tick(&mut a, 2);
    a.ai_review_action(AiHit::Copy);
    let copied = COPIED.with(|c| c.borrow().clone());
    // Changes 0 and 2 (B, H) are not taken; 1 and 3 (E, K) are.
    assert_eq!(copied, "a\nb\nc\nd\nE\nf\ng\nh\ni\nj\nK\nl\n");
    assert!(a.ai.panel.is_none(), "closed once copied, as before");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_review_of_a_closed_document_copies_what_is_ticked() {
    let (mut a, dir) = reviewing("rv-blocked", OLD, NEW, "review-hunks");
    tick(&mut a, 0);
    tick(&mut a, 2);
    let i = a.docs.active().unwrap();
    a.docs.close(i, None);
    a.compose();
    // It keeps its list and its ticks, and refuses to apply.
    assert!(rv(&mut a).blocked.is_some());
    assert_eq!(rv(&mut a).hunks.ticked(), 2);
    assert!(!a.ai.hits.iter().any(|(h, _)| *h == AiHit::Apply));
    a.ai_review_action(AiHit::Copy);
    assert_eq!(
        COPIED.with(|c| c.borrow().clone()),
        "a\nb\nc\nd\nE\nf\ng\nh\ni\nj\nK\nl\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_on_the_strip_goes_to_its_change_and_the_arrows_step() {
    let (old, new) = long();
    let (mut a, dir) = reviewing("rv-strip", &old, &new, "review-long");
    a.ai_review_action(AiHit::Mark(5));
    a.compose();
    assert_eq!(rv(&mut a).list.current, 5);
    assert!(rv(&mut a).list.visible(5));
    a.ai_review_action(AiHit::Next);
    a.compose();
    assert_eq!(rv(&mut a).list.current, 6);
    a.ai_review_action(AiHit::Prev);
    a.ai_review_action(AiHit::Prev);
    assert_eq!(rv(&mut a).list.current, 4);
    // Every change has a mark that takes the pointer.
    let marks =
        a.ai.hits
            .iter()
            .filter(|(h, _)| matches!(h, AiHit::Mark(_)))
            .count();
    assert_eq!(marks, 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_preview_page_is_made_again_150_ms_after_a_tick() {
    let (mut a, dir) = reviewing("rv-preview", OLD, NEW, "review-preview-partial");
    assert!(rv(&mut a).preview);
    // The demo left four of them unticked, so the page was first made with those.
    let sent = rv(&mut a).sent;
    let before = Instant::now();
    tick(&mut a, 0);
    let due = rv(&mut a).due.expect("a tick not yet shown");
    assert!(
        due >= before + crate::compare::DEBOUNCE,
        "150 ms after the tick, not at once"
    );
    assert_eq!(rv(&mut a).sent, sent, "not at once");
    // Not yet.
    assert!(a.ai_review_due(due - Duration::from_millis(100)).is_some());
    assert_eq!(rv(&mut a).sent, sent);
    // Several ticks in a row make one page.
    tick(&mut a, 2);
    let due = rv(&mut a).due.unwrap();
    assert!(a.ai_review_due(due + Duration::from_millis(1)).is_none());
    assert_eq!(rv(&mut a).sent, sent + 1, "once");
    assert!(rv(&mut a).due.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The viewer gives no block rows (D-108), so in Preview there is nothing to scroll to: the
/// arrows are off and F7 moves nothing. In Changes they still step.
#[test]
fn preview_has_no_arrows_and_f7_does_not_step() {
    let (mut a, dir) = reviewing("rv-preview-keys", OLD, NEW, "review-preview-partial");
    let cur = rv(&mut a).list.current;
    a.compose();
    assert!(
        !a.ai
            .hits
            .iter()
            .any(|(h, _)| matches!(h, AiHit::Prev | AiHit::Next)),
        "no arrow to press in Preview"
    );
    key(&mut a, KeyName::F(7), false);
    assert_eq!(rv(&mut a).list.current, cur, "F7 moves nothing in Preview");
    key(&mut a, KeyName::F(7), true);
    assert_eq!(rv(&mut a).list.current, cur);
    // In Changes the arrows are back and F7 steps.
    a.ai_review_action(AiHit::Changes);
    a.compose();
    assert!(a.ai.hits.iter().any(|(h, _)| matches!(h, AiHit::Next)));
    key(&mut a, KeyName::F(7), false);
    assert_eq!(rv(&mut a).list.current, cur + 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tick whose page is still drawing is held, and sent when the page answers: otherwise the
/// AFTER page keeps the text from before that tick.
#[test]
fn a_tick_held_while_the_page_draws_is_sent_when_the_answer_comes() {
    let (mut a, dir) = reviewing("rv-held", OLD, NEW, "review-preview-partial");
    let before = rv(&mut a).sent;
    tick(&mut a, 0);
    let due = rv(&mut a).due.expect("a tick not yet shown");
    {
        let panes = rv(&mut a).panes.as_mut().expect("the preview panes");
        panes.1.waiting = 1; // the page is still drawing
    }
    assert!(a.ai_review_due(due + Duration::from_millis(1)).is_none());
    {
        let rv = rv(&mut a);
        assert_eq!(rv.sent, before + 1, "the page is due");
        let p = &rv.panes.as_ref().unwrap().1;
        assert!(p.held, "the newer text is held");
        assert_eq!(
            p.sent.version,
            Some((0, before)),
            "not sent over the page still drawing"
        );
    }
    // The page answers: the held text goes now.
    rv(&mut a).panes.as_mut().unwrap().1.waiting = 0;
    a.ai_poll_panes();
    let rv = rv(&mut a);
    let p = &rv.panes.as_ref().unwrap().1;
    assert!(!p.held, "nothing held now");
    assert_eq!(
        p.sent.version,
        Some((0, before + 1)),
        "the held text was sent"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Another `Hunks` in the same list and width must be laid out again: the cached layout's tops
/// and ends are indexed by the comparison's changes, and a shorter one would panic.
#[test]
fn a_replaced_comparison_is_laid_out_again_in_the_same_width() {
    let (mut a, dir) = reviewing("rv-relayout", OLD, NEW, "review-hunks");
    assert_eq!(rv(&mut a).hunks.len(), 4);
    {
        let r = rv(&mut a);
        r.hunks = Hunks::new(OLD, "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n");
        r.list.current = 0;
    }
    a.ai.tick += 1;
    a.compose();
    assert_eq!(rv(&mut a).list.layout().unwrap().tops.len(), 1);
    {
        let r = rv(&mut a);
        r.hunks = Hunks::new(OLD, NEW);
        r.list.current = 3;
    }
    a.ai.tick += 1;
    a.compose();
    assert_eq!(
        rv(&mut a).list.layout().unwrap().tops.len(),
        4,
        "the four changes are laid out, not the one"
    );
    assert_eq!(rv(&mut a).list.current, 3);
    let _ = std::fs::remove_dir_all(&dir);
}
