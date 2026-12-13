//! The plan screen as the window hosts it: an `App` built without a window, driven by the same
//! functions the events call, and composed as the window draws it.

use super::files_tests::{app, open_now, scratch, type_text};
use super::*;
use crate::keys::{Key, KeyName};
use crate::plan_demo;
use winit::event::MouseScrollDelta;

fn press(a: &mut App, k: KeyName) {
    a.key_pressed(Key::Name(k), None);
}

fn opened(name: &str) -> App {
    let mut a = app();
    assert!(a.plan_demo(name), "{name} is a demo");
    a.compose();
    a
}

fn click(a: &mut App, x: f32, y: f32) {
    a.pointer_moved(x, y);
    a.left_press();
    a.left_release();
    a.compose();
}

#[test]
fn every_demo_opens_a_sound_plan_and_draws_in_both_themes() {
    for name in plan_demo::NAMES {
        let mut a = app();
        assert!(a.plan_demo(name), "{name}");
        // `split-ai-ask` is the split panel, with the screen behind it.
        let screen = a.plan.as_ref().or(a.plan_behind.as_ref());
        let screen = screen.expect("the screen is open");
        assert_eq!(screen.plan.check(), Ok(()), "{name}");
        assert!(!screen.edited, "{name} opens unchanged");
        for dark in [false, true] {
            a.pal = if dark { theme::DARK } else { theme::LIGHT };
            a.full = true;
            a.compose();
        }
    }
    let mut a = app();
    assert!(!a.plan_demo("no-such-demo"));
    assert!(a.plan.is_none());
}

#[test]
fn a_tick_repaints_the_card_because_the_screen_is_in_the_overlays_frame_signature() {
    let mut a = opened("split-gaps");
    let before = a.screen.pixels.clone();
    press(&mut a, KeyName::Space);
    assert!(
        !a.plan
            .as_ref()
            .expect("open")
            .plan
            .note(5)
            .expect("a note")
            .ticked()
    );
    a.compose();
    assert_ne!(
        before, a.screen.pixels,
        "the tick was made, and nothing was repainted"
    );
    // The pointer resting on a row is a change of look as well.
    let before = a.screen.pixels.clone();
    let g = a.plan.as_ref().expect("open").geo();
    let r = a.plan.as_ref().expect("open").rows().rect(g.list, 2);
    a.pointer_moved(r.x + 200.0, r.cy());
    a.compose();
    assert_ne!(before, a.screen.pixels, "the hovered row lights");
}

#[test]
fn escape_keeps_a_plan_that_was_changed_and_show_draws_the_same_plan() {
    let mut a = opened("split-gaps");
    press(&mut a, KeyName::Space);
    press(&mut a, KeyName::Down);
    press(&mut a, KeyName::Down);
    a.compose();
    let shown = a.screen.pixels.clone();
    let (sel, scroll) = {
        let p = a.plan.as_ref().expect("open");
        (p.sel, p.scroll)
    };
    press(&mut a, KeyName::Escape);
    assert!(a.plan.is_none(), "the card closes");
    assert!(a.plan_parked.is_some(), "and the plan is kept");
    a.compose();
    assert_ne!(shown, a.screen.pixels, "the card is gone");
    assert!(a.plan_show());
    a.compose();
    assert!(a.plan_parked.is_none());
    let p = a.plan.as_ref().expect("open again");
    assert_eq!((p.sel, p.scroll), (sel, scroll));
    assert!(
        !p.plan.note(5).expect("a note").ticked(),
        "the edit is still there"
    );
    assert_eq!(shown, a.screen.pixels, "the same plan, to the pixel");
    // Drop forgets it.
    press(&mut a, KeyName::Escape);
    assert!(a.plan_parked.is_some());
    a.plan_drop();
    assert!(a.plan_parked.is_none() && !a.plan_show());
}

#[test]
fn escape_on_a_plan_nobody_changed_loses_nothing_and_keeps_nothing() {
    let mut a = opened("split");
    press(&mut a, KeyName::Down);
    press(&mut a, KeyName::Escape);
    assert!(a.plan.is_none() && a.plan_parked.is_none());
}

#[test]
fn the_window_gives_the_screen_its_keys_its_pointer_its_wheel_and_its_typing() {
    let mut a = opened("split-gaps");
    let g = a.plan.as_ref().expect("open").geo();
    // A click on a row's tick box.
    let r = a.plan.as_ref().expect("open").rows().rect(g.list, 3);
    click(&mut a, r.x + 28.0, r.cy());
    {
        let p = a.plan.as_ref().expect("open");
        assert!(!p.plan.note(3).expect("a note").ticked());
        assert_eq!(p.sel, 3);
    }
    // The wheel scrolls the list under the pointer, and the page below does not move.
    let page = a.docs.active().map(|i| a.docs.tabs[i].id);
    a.pointer_moved(r.x + 100.0, r.cy());
    a.wheel(MouseScrollDelta::LineDelta(0.0, -3.0));
    assert!(a.plan.as_ref().expect("open").scroll > 0.0);
    assert_eq!(a.docs.active().map(|i| a.docs.tabs[i].id), page);
    // A click outside the card does nothing, and does not close it either.
    click(&mut a, 3.0, 3.0);
    assert!(a.plan.is_some());
    // F2, typing, Enter: the name changes.
    press(&mut a, KeyName::F(2));
    a.key_pressed(Key::Name(KeyName::Char('z')), Some("z"));
    a.compose();
    assert!(
        a.plan
            .as_ref()
            .expect("open")
            .edit
            .as_ref()
            .is_some_and(|e| e.field.text().ends_with('z') || e.field.text() == "z"),
        "what is typed goes to the name"
    );
    press(&mut a, KeyName::Enter);
    let title = a
        .plan
        .as_ref()
        .expect("open")
        .plan
        .note(3)
        .expect("a note")
        .title()
        .to_string();
    assert!(title.contains('z') || title == "z", "{title}");
    // The right click opens the row's menu; the menu key does too.
    a.pointer_moved(r.x + 100.0, r.cy());
    a.right_press();
    a.compose();
    assert!(a.plan.as_ref().expect("open").menu.is_some());
    press(&mut a, KeyName::Escape);
    assert!(
        a.plan.as_ref().expect("open").menu.is_none(),
        "Escape closes the menu only"
    );
    a.key_pressed(Key::Menu, None);
    assert!(a.plan.as_ref().expect("open").menu.is_some());
}

#[test]
fn an_input_method_composes_into_the_name_being_typed() {
    let mut a = opened("split-gaps");
    press(&mut a, KeyName::F(2));
    a.ime_preedit("\u{3042}".to_string(), Some((0, 0)));
    let e = a
        .plan
        .as_ref()
        .expect("open")
        .edit
        .as_ref()
        .expect("the field");
    assert!(e.field.preedit().is_some());
}

#[test]
fn split_into_notes_needs_the_file_on_disk_to_be_what_is_in_the_tab() {
    let dir = scratch("plan-open");
    let path = dir.join("Trip.md");
    std::fs::write(&path, "# One\n\ntext\n\n# Two\n\nmore\n").expect("a file");
    let mut a = app();
    // The window needs a settings folder, as a build does (rule 9): no session, no library.
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &path);
    assert!(a.plan_open_active(), "a saved document opens a plan");
    {
        let p = a.plan.as_ref().expect("open");
        assert_eq!(p.source.name, "Trip.md");
        assert_eq!(p.plan.notes().len(), 2);
        assert!(p.dest.is_new, "a new group, named after the file");
        assert_eq!(p.dest.name, "Trip");
        assert_eq!(p.plan.check(), Ok(()));
    }
    a.plan = None;
    // With a change not saved, it says so and opens nothing.
    type_text(&mut a, "x");
    assert!(
        a.docs.active_doc().is_some_and(|d| d.modified()),
        "the tab was changed"
    );
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    let toast = a.docs.toast(Instant::now()).unwrap_or_default().to_string();
    assert_eq!(
        toast,
        "Save Trip.md first: the notes are made from the file on disk."
    );
    // Nothing was written anywhere.
    assert_eq!(
        std::fs::read_dir(&dir).expect("the folder").count(),
        1,
        "only the file that was there"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, A F1: a tab that has not read its file again since another program saved it opens
/// no plan, so no note is cut from the old text and step 8 can never bin the newer file. The
/// file is changed twice: once with its size changed, once with the same size and time.
#[test]
fn a_tab_that_has_not_read_its_newer_file_opens_no_plan() {
    let dir = scratch("plan-stale");
    let path = dir.join("Trip.md");
    let old = "## One\n\nalpha\n\n## Two\n\nbeta\n";
    std::fs::write(&path, old).expect("a file");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &path);
    // Another program saves the file; the watcher has not been heard yet.
    std::fs::write(
        &path,
        "## One\n\nALPHA REWRITTEN\n\n## Two\n\nbeta\n\n## Three\n\nx\n",
    )
    .expect("the newer text");
    assert!(!a.docs.active_doc().expect("a tab").modified());
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    let toast = a.docs.toast(Instant::now()).unwrap_or_default().to_string();
    assert_eq!(toast, crate::commands::strings::split_stale("Trip.md"));
    // The same size and the same time: the text is compared too.
    let stamp = a
        .docs
        .active_doc()
        .and_then(|d| d.ready())
        .map(|r| r.info.stamp)
        .expect("a stamp");
    std::fs::write(&path, old.replace("alpha", "ALPHA")).expect("same size");
    if let mdshared_app::files::FileStamp::Present {
        modified: Some(t), ..
    } = stamp
    {
        let f = std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open");
        f.set_modified(t).expect("the old time");
    }
    assert_eq!(
        mdshared_app::files::stamp(&path),
        stamp,
        "the stamp is the same"
    );
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, T1: for a tab that is not UTF-8 the text is not compared, so
/// the stamp is the one guard, and it alone refuses the plan. A UTF-16 file that holds its text
/// opens a plan; saved by another program and not read again, it opens none.
#[test]
fn a_utf16_tab_that_has_not_read_its_newer_file_opens_no_plan() {
    let dir = scratch("plan-stale-utf16");
    let path = dir.join("Trip.md");
    let utf16 = |text: &str| {
        let mut bytes = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes
    };
    std::fs::write(&path, utf16("## One\n\nalpha\n\n## Two\n\nbeta\n")).expect("a file");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &path);
    assert!(
        a.plan_open_active(),
        "a UTF-16 tab that holds its file opens a plan"
    );
    a.plan = None;
    std::fs::write(
        &path,
        utf16("## One\n\nALPHA REWRITTEN\n\n## Two\n\nbeta\n\n## Three\n\nx\n"),
    )
    .expect("the newer text");
    assert!(!a.docs.active_doc().expect("a tab").modified());
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    let toast = a.docs.toast(Instant::now()).unwrap_or_default().to_string();
    assert_eq!(toast, crate::commands::strings::split_stale("Trip.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T1, the watcher's word: a tab told its file changed on disk, and not read again, opens no
/// plan, even while the file's stamp and text still look like the tab's.
#[test]
fn a_tab_told_its_file_changed_opens_no_plan() {
    let dir = scratch("plan-stale-told");
    let path = dir.join("Trip.md");
    std::fs::write(&path, "## One\n\nalpha\n\n## Two\n\nbeta\n").expect("a file");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &path);
    a.docs.active_doc_mut().expect("a tab").changed_on_disk = true;
    assert!(!a.plan_open_active());
    assert!(a.plan.is_none());
    let toast = a.docs.toast(Instant::now()).unwrap_or_default().to_string();
    assert_eq!(toast, crate::commands::strings::split_stale("Trip.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The check does not refuse a tab that does hold its file: CRLF line ends and a byte order
/// mark are the tab's as they are the file's.
#[test]
fn a_tab_that_holds_its_file_with_crlf_and_a_bom_opens_a_plan() {
    let dir = scratch("plan-crlf");
    let path = dir.join("Trip.md");
    std::fs::write(
        &path,
        "\u{FEFF}# One\r\n\r\ntext\r\n\r\n# Two\r\n\r\nmore\r\n",
    )
    .expect("a file");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &path);
    assert!(
        a.plan_open_active(),
        "{:?}",
        a.docs.toast(Instant::now()).map(str::to_string)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_checks_the_open_descriptor_after_the_source_stamp() {
    let dir = scratch("split-source-after-stamp");
    let source = dir.join("Trip.md");
    std::fs::write(&source, "# One\n\ntext\n\n# Two\n\nmore\n").unwrap();
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    open_now(&mut a, &source);
    let replace = source.clone();
    super::plan::BEFORE_SOURCE_READ.set(Some(Box::new(move || {
        #[cfg(windows)]
        crate::library_pane::test_read::refuse_next(replace);
        #[cfg(unix)]
        {
            std::fs::remove_file(&replace).unwrap();
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(replace)
                    .status()
                    .unwrap()
                    .success()
            );
        }
    })));
    #[cfg(windows)]
    assert!(!a.plan_open_active());
    #[cfg(unix)]
    crate::library_pane::test_read::while_fifo(&source, || assert!(!a.plan_open_active()));
    assert!(a.plan.is_none());
}
