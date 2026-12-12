//! Write notes in the task window (pictures plan, phase V3), with the stand-in engine of
//! `ai_tests`: the pictures measured when added, the looks four at a time, the arrange, a
//! failed look, a model that reads no pictures, Stop, and the AI off.

use super::ai_tests::{engine, wait};
use super::files_tests::{app, scratch};
use super::*;
use crate::keys::KeyName;
use crate::notes_task::Measure;
use crate::task_ui::{Hit, TaskKind};
use mdedit_core::ai::Connection;
use mdedit_core::notes_ai::HowMany;

/// `n` pictures (the engine is a stand-in: their bytes are never read), named `stem0.png`….
fn pictures(dir: &Path, stem: &str, n: usize) -> Vec<PathBuf> {
    (0..n)
        .map(|i| {
            let p = dir.join(format!("{stem}{i}.png"));
            std::fs::write(&p, b"not read").expect("picture");
            p
        })
        .collect()
}

fn window(tag: &str, on: bool, n: usize, stem: &str) -> (App, PathBuf) {
    engine();
    let dir = scratch(tag);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    if on {
        a.docs.prefs.ai_connection = Connection::ClaudeApi;
    }
    let files = pictures(&dir, stem, n);
    a.task_open(TaskKind::Notes, files);
    (a, dir)
}

fn measured(a: &App) -> bool {
    a.task.as_ref().is_some_and(|s| {
        s.files
            .iter()
            .all(|f| matches!(f.measure, Measure::Ready(_)))
            && s.prepare.is_empty()
    })
}

fn arranged(a: &App) -> Option<mdedit_core::notes_ai::Arranged> {
    a.task.as_ref()?.notes_run.as_ref()?.arranged.clone()
}

/// Pictures plan 5 and 6: each picture is measured by the engine when it is added, so its row
/// and the footer say what goes before anything is sent.
#[test]
fn pictures_are_measured_when_added_and_the_footer_says_what_goes() {
    let (mut a, _dir) = window("notes-measure", true, 2, "shot");
    assert!(!a.task.as_ref().expect("open").prepare.is_empty());
    wait(&mut a, measured);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.summary(), "2 pictures, 2 KB as sent \u{00B7} 2 requests");
    assert_eq!(s.primary_label(), "Send 2 pictures");
    assert!(s.notes_blocked().is_none());
    assert_eq!(a.task_sent.requests, 0, "measuring sends nothing");
}

/// Pictures plan 3: the looks go, each row takes what the model said of its picture, then one
/// arrange request with no picture in it, and the plan is read.
#[test]
fn a_run_looks_at_the_pictures_then_arranges_the_notes() {
    let (mut a, _dir) = window("notes-run", true, 5, "room");
    wait(&mut a, measured);
    a.task_run();
    assert!(a.task.as_ref().expect("open").busy());
    wait(&mut a, |a| arranged(a).is_some());
    let s = a.task.as_ref().expect("open");
    let run = s.notes_run.as_ref().expect("run");
    assert_eq!(run.batches.len(), 2, "four to a request");
    assert_eq!(run.looks.len(), 5);
    assert_eq!(run.look(1).map(|l| l.title.as_str()), Some("Tiles"));
    let plan = arranged(&a).expect("plan");
    assert_eq!(plan.notes[0].title, "Kitchen");
    assert_eq!(plan.notes[0].pictures(), vec![0]);
    assert_eq!(a.task_sent.requests, 3);
    assert!(a.task_sent.bytes > 0);
}

/// Pictures plan 15: a look that fails keeps what was looked at; "Go on with N" goes on without
/// it, and the arrange is asked of what was.
#[test]
fn a_failed_look_keeps_the_answers_and_goes_on_without_it() {
    let (mut a, dir) = window("notes-fail", true, 4, "ok");
    let late = dir.join("LOOKFAIL.png");
    std::fs::write(&late, b"x").expect("picture");
    a.task_add_paths(vec![late]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.looks_ended())
    });
    let run = a
        .task
        .as_ref()
        .and_then(|s| s.notes_run.clone())
        .expect("run");
    assert_eq!(run.failed.len(), 1);
    assert!(
        run.failed[0].1.contains("Try again in 30 s."),
        "{:?}",
        run.failed
    );
    assert_eq!(run.looked(), 4);
    assert!(
        arranged(&a).is_none(),
        "nothing is arranged while one failed"
    );
    a.task_act(Hit::GoOn);
    wait(&mut a, |a| arranged(a).is_some());
    assert_eq!(
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .map(|r| r.looks.len()),
        Some(4)
    );
}

/// Pictures plan 15: a model that reads no pictures stops the run with the settings button,
/// and nothing is arranged.
#[test]
fn a_model_that_reads_no_pictures_stops_the_run() {
    let (mut a, _dir) = window("notes-novision", true, 2, "p");
    wait(&mut a, measured);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("NOVISION");
    a.task_run();
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.fault.is_some())
    });
    let s = a.task.as_ref().expect("open");
    assert!(!s.busy());
    assert!(arranged(&a).is_none());
    assert!(
        s.notes_run
            .as_ref()
            .and_then(|r| r.fault.as_deref())
            .is_some_and(|f| f.starts_with("This model does not read pictures"))
    );
}

/// Esc while the pictures are looked at stops every request out; the window stays, and its
/// button comes back.
#[test]
fn escape_stops_the_looks_and_keeps_the_window() {
    let (mut a, _dir) = window("notes-stop", true, 2, "p");
    wait(&mut a, measured);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("LOOKSLOW");
    a.task_run();
    assert!(a.task.as_ref().expect("open").busy());
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().expect("the window stays");
    assert!(!s.busy());
    assert!(a.ai.waiting() == 0, "nothing is waited for");
}

/// Pictures plan 3: with the AI off nothing is measured or sent, and the notes are made here,
/// one per picture.
#[test]
fn with_the_ai_off_the_notes_are_made_here_and_nothing_is_sent() {
    let (mut a, _dir) = window("notes-off", false, 3, "Kitchen sink ");
    let s = a.task.as_ref().expect("open");
    assert!(s.prepare.is_empty(), "nothing is measured");
    assert_eq!(s.primary_label(), "Make the notes");
    if let Some(s) = a.task.as_mut() {
        s.notes.how_many = HowMany::PerPicture;
    }
    a.task_run();
    let plan = arranged(&a).expect("made here");
    assert_eq!(plan.notes.len(), 3);
    assert_eq!(plan.notes[0].title, "Kitchen sink 0");
    assert_eq!(a.task_sent.requests, 0);
    assert!(a.ai.waiting() == 0);
}

/// D-221: Codex is offered no pictures; the reason is where the button is.
#[test]
fn codex_is_offered_no_pictures() {
    let (mut a, _dir) = window("notes-codex", false, 1, "p");
    a.docs.prefs.ai_connection = Connection::Codex;
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
    }
    a.notes_prepare(false);
    let s = a.task.as_ref().expect("open");
    assert!(s.prepare.is_empty(), "nothing is measured for it");
    assert!(
        s.notes_blocked()
            .is_some_and(|w| w.starts_with("Codex cannot"))
    );
}

/// Pictures plan 12: an option is kept in the settings, and one that changes what is sent has
/// the pictures measured again.
#[test]
fn an_option_is_kept_and_a_change_of_what_is_sent_measures_again() {
    let (mut a, _dir) = window("notes-options", true, 1, "p");
    wait(&mut a, measured);
    a.task_act(Hit::Options);
    assert!(a.task.as_ref().expect("open").options_open);
    a.task_act(Hit::Tick(crate::notes_task::Tick::Larger));
    assert!(a.docs.prefs.ai_notes.larger);
    let s = a.task.as_ref().expect("open");
    assert!(s.options_open, "a tick keeps the popover open");
    assert!(!s.prepare.is_empty(), "measured again at 2576 px");
    wait(&mut a, measured);
    a.task_act(Hit::HowMany(HowMany::One));
    assert_eq!(a.docs.prefs.ai_notes.how_many, HowMany::One);
    assert!(
        a.task.as_ref().expect("open").prepare.is_empty(),
        "nothing to measure again"
    );
    a.task_act(Hit::Body);
    assert!(!a.task.as_ref().expect("open").options_open);
}

fn run_of(a: &App) -> crate::notes_task::Run {
    a.task
        .as_ref()
        .and_then(|s| s.notes_run.clone())
        .expect("run")
}

fn looks_ended(a: &App) -> bool {
    a.task
        .as_ref()
        .and_then(|s| s.notes_run.as_ref())
        .is_some_and(|r| r.looks_ended() && !r.looking())
}

/// Fable's review of V3, 1: a second Send keeps the looks and the arrange still places the
/// pictures they were of, though no look goes this time.
#[test]
fn a_second_send_arranges_the_pictures_looked_at_before() {
    let (mut a, _dir) = window("notes-again-send", true, 5, "room");
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    let before = a.task_sent.requests;
    if let Some(run) = a.task.as_mut().and_then(|s| s.notes_run.as_mut()) {
        run.arranged = None;
    }
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    assert_eq!(a.task_sent.requests, before + 1, "only the arrange goes");
    assert_eq!(arranged(&a).expect("plan").notes[0].pictures(), vec![0]);
}

/// Fable's review of V3, 12: a failed arrange keeps the looks and offers "Try it again" (the
/// arrange asked again) and "One note per picture instead" (made here, nothing sent).
#[test]
fn a_failed_arrange_is_tried_again_or_made_one_per_picture() {
    let (mut a, _dir) = window("notes-arrange-fail", true, 3, "room");
    wait(&mut a, measured);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("ARRANGEFAIL");
    a.task_run();
    let failed = |a: &App| {
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.arrange_failed.is_some())
    };
    wait(&mut a, failed);
    assert!(arranged(&a).is_none());
    let sent = a.task_sent.requests;
    a.task_act(Hit::TryAgain);
    assert_eq!(a.task_sent.requests, sent + 1, "the arrange is asked again");
    wait(&mut a, failed);
    a.task_act(Hit::GoOn);
    let plan = arranged(&a).expect("made here");
    assert_eq!(plan.notes.len(), 3);
    assert_eq!(plan.notes[1].title, "Tiles");
    assert_eq!(a.task_sent.requests, sent + 1, "nothing more is sent");
    assert_ne!(
        a.docs.prefs.ai_notes.how_many,
        HowMany::PerPicture,
        "a way out of one failure is not a setting"
    );
}

/// Fable's review of V3, 10: a picture the look's answer says nothing of is not looked at: it
/// is a failure of its own, and "Go on with N" counts the others.
#[test]
fn a_picture_the_answer_leaves_out_is_not_counted_as_looked_at() {
    // The stand-in answers for pictures 0 to 4: the sixth is left out.
    let (mut a, _dir) = window("notes-missed", true, 6, "room");
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    assert_eq!(run.looked(), 5);
    assert_eq!(run.failed.len(), 1);
    assert!(run.failed[0].1.contains("room5.png"), "{:?}", run.failed);
    assert!(run.failed_at(5) && !run.failed_at(4));
    assert_eq!(run.going_on_with(), 5);
    assert!(arranged(&a).is_none());
}

/// Fable's review of V3, 4: a picture changed since it was measured is measured again, so
/// "Try it again" sends what it is now.
#[test]
fn a_picture_changed_since_it_was_measured_is_measured_again() {
    let (mut a, _dir) = window("notes-changed", true, 1, "p");
    wait(&mut a, measured);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("CHANGED");
    a.task_run();
    wait(&mut a, looks_ended);
    let s = a.task.as_ref().expect("open");
    assert!(!s.prepare.is_empty(), "measured again");
    assert_eq!(s.files[0].measure, Measure::Waiting);
    assert!(
        s.notes_run.as_ref().expect("run").failed[0]
            .1
            .contains("measured again")
    );
    wait(&mut a, measured);
}

/// Fable's review of V3, 5: a look asked without the text written out is not kept once it is
/// asked for, nor one asked another instruction: those pictures are looked at again.
#[test]
fn looks_are_asked_again_when_what_is_asked_changes() {
    let (mut a, _dir) = window("notes-asked", true, 2, "p");
    wait(&mut a, measured);
    if let Some(s) = a.task.as_mut() {
        s.notes.text_out = false;
    }
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    let before = a.task_sent.requests;
    // Ticking the option drops the plan, as any change of option does.
    a.notes_option(Some(crate::notes_task::Tick::TextOut), None);
    assert_eq!(
        a.task.as_ref().expect("open").primary_label(),
        "Send 2 pictures"
    );
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    assert_eq!(a.task_sent.requests, before + 2, "a look and the arrange");
}

/// Fable's review of V3, 13: after a stop the button counts only the pictures still to go.
#[test]
fn the_button_counts_only_the_pictures_still_to_look_at() {
    let (mut a, _dir) = window("notes-count", true, 5, "room");
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    // The plan is thrown away; the looks stay, but one.
    a.notes_plan_discard();
    let s = a.task.as_mut().expect("open");
    if let Some(run) = s.notes_run.as_mut() {
        run.looks.retain(|l| l.id != 4);
    }
    assert_eq!(s.primary_label(), "Send 1 picture");
}

/// Fable's review of V3, 9: a text file no request reads says so on its row, and the button
/// does not count it.
#[test]
fn a_text_file_no_request_reads_takes_no_part() {
    let (mut a, dir) = window("notes-texts", true, 2, "p");
    let text = dir.join("list.md");
    std::fs::write(&text, "# List\n\nA tap.\n").expect("text");
    a.task_add_paths(vec![text]);
    wait(&mut a, |a| {
        a.task.as_ref().is_some_and(|s| s.prepare.is_empty())
    });
    let s = a.task.as_mut().expect("open");
    assert_eq!(s.primary_label(), "Send 2 pictures and 1 file");
    s.notes.how_many = HowMany::PerPicture;
    assert_eq!(s.primary_label(), "Send 2 pictures");
    assert!(
        s.reason_of(2)
            .is_some_and(|r| r.starts_with("not used with One per picture"))
    );
    s.ai_on = false;
    assert!(
        s.reason_of(2)
            .is_some_and(|r| r.starts_with("not used with the AI off"))
    );
    for f in s.files.iter_mut().take(2) {
        f.ticked = false;
    }
    assert!(
        s.notes_blocked()
            .is_some_and(|w| w.starts_with("With the AI off only pictures"))
    );
}

/// Fable's review of V1 round 2, 7: a `sent` for a request the window no longer waits for is
/// not counted.
#[test]
fn a_sent_for_a_request_not_out_is_not_counted() {
    let (mut a, _dir) = window("notes-late-sent", true, 1, "p");
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, |a| arranged(a).is_some());
    let bytes = a.task_sent.bytes;
    a.notes_sent(9999, 1000, 50);
    assert_eq!(a.task_sent.bytes, bytes);
}

/// Fable's review of V3, 7 and 14: a picture pasted into the window goes when the window
/// closes, and closing says nothing of a stop.
#[test]
fn a_pasted_picture_goes_with_the_window() {
    let (mut a, _dir) = window("notes-pasted", true, 1, "p");
    let dir = crate::notes_task::pasted_dir();
    std::fs::create_dir_all(&dir).expect("dir");
    let pasted = dir.join(format!("Screenshot test-{}.png", std::process::id()));
    std::fs::write(&pasted, b"x").expect("pasted");
    assert!(crate::notes_task::is_pasted(&pasted));
    a.task_add_paths(vec![pasted.clone()]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("LOOKSLOW");
    wait(&mut a, measured);
    a.task_run();
    a.docs.clear_toast();
    a.task_close();
    assert!(!pasted.exists(), "the pasted picture is removed");
    assert!(
        a.docs
            .toast(std::time::Instant::now())
            .is_none_or(|t| !t.contains("Stopped"))
    );
}

/// Fable's review of V3, 8: "Show what is sent" shows the group's sections, which the arrange
/// request is given.
#[test]
fn what_is_sent_shows_the_sections_the_arrange_is_given() {
    use mdshared_app::files::FileStamp;
    use mdshared_app::library::Group;
    let (mut a, dir) = window("notes-sections", true, 1, "p");
    let file = dir.join("library").join("house.md");
    a.docs.library.groups = vec![Group {
        name: "House".to_string(),
        home: Some("House".into()),
        file: file.clone(),
        stamp: FileStamp::Missing,
        sections: vec![
            vec!["Rooms".to_string()],
            vec!["Rooms".to_string(), "Kitchen".to_string()],
        ],
        entries: Vec::new(),
    }];
    if let Some(s) = a.task.as_mut() {
        s.groups = vec![crate::task_ui::Group {
            name: "House".to_string(),
            file,
            home: dir.join("library").join("House"),
        }];
        s.dest = crate::task_ui::DestChoice::Group(0);
        s.notes.how_many = HowMany::AsNeeded;
    }
    let text = a.task_request_text().expect("text");
    assert!(text.contains("Rooms \u{203A} Kitchen"), "{text}");
}

/// Fable's review of V3 round 2, 1: an answer that says nothing of any picture fails the batch
/// whole, and trying again sends no request without a picture.
#[test]
fn an_answer_that_names_no_picture_fails_its_batch_whole() {
    let (mut a, _dir) = window("notes-nothing", true, 2, "p");
    wait(&mut a, measured);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("NOTHINGSAID");
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    assert_eq!(run.failed.len(), 1);
    assert!(
        run.batches.iter().all(|b| !b.is_empty()),
        "{:?}",
        run.batches
    );
    assert_eq!(run.looked(), 0);
    let sent = a.task_sent.requests;
    a.task_act(Hit::TryAgain);
    assert_eq!(
        a.task_sent.requests,
        sent + 1,
        "one look, with its pictures"
    );
}

/// Fable's review of V3 round 2, 2: with text files only, a failed arrange offers no note per
/// picture, for there is none.
#[test]
fn a_failed_arrange_of_text_alone_offers_no_note_per_picture() {
    let (mut a, dir) = window("notes-text-fail", true, 0, "p");
    let text = dir.join("list.md");
    std::fs::write(&text, "# List").expect("text");
    a.task_add_paths(vec![text]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("ARRANGEFAIL");
    a.task_run();
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.arrange_failed.is_some())
    });
    a.task_act(Hit::GoOn);
    assert!(arranged(&a).is_none(), "no empty plan");
    assert!(
        run_of(&a).arrange_failed.is_some(),
        "the failure is still said"
    );
}

/// Fable's review of V3 round 2, 4: "Try it again" after the instruction changed asks every
/// picture anew, not only the failed ones.
#[test]
fn trying_again_with_another_instruction_asks_every_picture_anew() {
    let (mut a, dir) = window("notes-retry-asked", true, 4, "ok");
    let late = dir.join("LOOKFAIL.png");
    std::fs::write(&late, b"x").expect("picture");
    a.task_add_paths(vec![late]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    assert_eq!(run_of(&a).failed.len(), 1);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("Rooms, and what to buy");
    if let Some(s) = a.task.as_mut() {
        let lookfail = s.files.iter().position(|f| f.name == "LOOKFAIL.png");
        if let Some(i) = lookfail {
            s.files[i].ticked = false;
        }
    }
    let sent = a.task_sent.requests;
    a.task_act(Hit::TryAgain);
    wait(&mut a, |a| arranged(a).is_some());
    assert_eq!(
        a.task_sent.requests,
        sent + 2,
        "the four again, and the arrange"
    );
    assert_eq!(run_of(&a).instruction, "Rooms, and what to buy");
}

/// The hand-driven run, finding 3: after the only look failed, "Go on with 0" sent an arrange of
/// nothing, which failed, and "Try it again" then asked only the arrange again. Going on with
/// nothing is refused and sends nothing; "Try it again" sends the look again.
#[test]
fn going_on_with_no_picture_sends_nothing_and_trying_again_looks_again() {
    let (mut a, dir) = window("notes-go-on-none", true, 0, "p");
    let only = dir.join("LOOKFAIL.png");
    std::fs::write(&only, b"x").expect("picture");
    a.task_add_paths(vec![only]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    assert_eq!(run.failed.len(), 1);
    assert_eq!(run.going_on_with(), 0);
    assert!(!run.can_go_on());
    let sent = a.task_sent.requests;
    a.compose();
    assert!(
        !a.task
            .as_ref()
            .expect("open")
            .hits
            .iter()
            .any(|(h, _)| *h == Hit::GoOn),
        "no Go on with 0 is drawn"
    );
    a.task_act(Hit::GoOn);
    assert_eq!(a.task_sent.requests, sent, "no arrange of nothing is sent");
    assert!(run_of(&a).arrange.is_none() && run_of(&a).arrange_failed.is_none());
    a.task_act(Hit::TryAgain);
    let run = run_of(&a);
    assert_eq!(a.task_sent.requests, sent + 1, "the look goes again");
    assert!(run.arrange.is_none(), "not the arrange");
    assert_eq!(run.in_flight.len(), 1);
}

/// The hand-driven run, finding 9: "One note per picture instead" after a failed arrange makes
/// that plan one note per picture and changes nothing else: the window's How many stays, so a
/// text file keeps its tick and takes part again.
#[test]
fn one_note_per_picture_instead_leaves_how_many_and_the_text_file() {
    let (mut a, dir) = window("notes-per-picture-once", true, 2, "room");
    wait(&mut a, measured);
    let text = dir.join("list.md");
    std::fs::write(&text, "# List\n\nPaint.\n").expect("text");
    a.task_add_paths(vec![text]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("ARRANGEFAIL");
    a.task_run();
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.arrange_failed.is_some())
    });
    let before = a.task.as_ref().expect("open").notes.how_many;
    assert_ne!(before, HowMany::PerPicture);
    a.task_act(Hit::GoOn);
    assert_eq!(arranged(&a).expect("made here").notes.len(), 2);
    let s = a.task.as_ref().expect("open");
    assert_eq!(
        s.notes.how_many, before,
        "the window's How many is unchanged"
    );
    assert!(
        s.files[2].ticked && s.reason_of(2).is_none(),
        "the text file takes part"
    );
}

/// The hand-driven run, finding 19: the plan card counts the requests answered apart from
/// those that failed.
#[test]
fn the_requests_answered_and_failed_are_counted_apart() {
    let (mut a, dir) = window("notes-answered", true, 4, "ok");
    let late = dir.join("LOOKFAIL.png");
    std::fs::write(&late, b"x").expect("picture");
    a.task_add_paths(vec![late]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    assert_eq!((run.answers, run.failures), (1, 1));
    assert_eq!(run.requests, 2);
}

/// Review of the task fixes, 3: after a failed look the footer offers going on only when there
/// is something to go on with, and numbers the request out of the run's requests as the summary
/// counts them (the look and the arrange).
#[test]
fn a_failed_look_with_nothing_to_go_on_with_offers_only_trying_again() {
    let (mut a, dir) = window("notes-failed-note", true, 0, "p");
    let only = dir.join("LOOKFAIL.png");
    std::fs::write(&only, b"x").expect("picture");
    a.task_add_paths(vec![only]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.notes_run_requests(&run), 2, "one look and the arrange");
    assert_eq!(
        s.notes_failed_note(&run),
        "Request 1 of 2 failed. Try it again."
    );
}

/// The same with a picture looked at: going on is offered.
#[test]
fn a_failed_look_beside_one_answered_offers_going_on() {
    let (mut a, dir) = window("notes-failed-note-go", true, 4, "ok");
    let late = dir.join("LOOKFAIL.png");
    std::fs::write(&late, b"x").expect("picture");
    a.task_add_paths(vec![late]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let run = run_of(&a);
    let s = a.task.as_ref().expect("open");
    assert!(run.can_go_on());
    assert_eq!(
        s.notes_failed_note(&run),
        "Request 2 of 3 failed. Try it again, or go on without it."
    );
}

/// A picture arriving from the clipboard is an event of its own: it says so as a toast that
/// stacks under the ones showing (D-257), and the picture joins the task with an inline notice
/// (D-244).
#[test]
fn a_picture_added_from_the_clipboard_stacks_its_toast() {
    engine();
    let dir = scratch("notes-pasted-toast");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Notes, Vec::new());
    let before = a.task.as_ref().expect("open").files.len();
    assert!(
        a.notes_add_picture(b"\x89PNG\r\n\x1a\n".to_vec()),
        "the picture is kept"
    );
    let line = a.docs.toast_line().expect("a toast for the picture");
    assert!(line.text.contains("clipboard"), "{}", line.text);
    assert!(line.stack, "the picture's toast stacks: {}", line.text);
    assert_eq!(
        a.task.as_ref().expect("open").files.len(),
        before + 1,
        "and the picture is in the task"
    );
    assert_eq!(
        a.task.as_ref().expect("open").notice.as_deref(),
        Some("The picture on the clipboard is added."),
        "the task still reports the paste inline"
    );
    if let Some(s) = a.task.as_ref() {
        for f in &s.files {
            if crate::notes_task::is_pasted(&f.path) {
                let _ = std::fs::remove_file(&f.path);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Release review 1.8.0, High 1: "Try it again" after a failed look, with the AI turned off
/// meanwhile, sends nothing: no request is waited for and the look is said to have failed.
#[test]
fn trying_a_look_again_with_the_ai_turned_off_sends_nothing() {
    let (mut a, dir) = window("notes-again-off", true, 0, "p");
    let only = dir.join("LOOKFAIL.png");
    std::fs::write(&only, b"x").expect("picture");
    a.task_add_paths(vec![only]);
    wait(&mut a, measured);
    a.task_run();
    wait(&mut a, looks_ended);
    let sent = a.task_sent.requests;
    let waiting = a.ai.waiting();
    a.docs.prefs.ai_connection = Connection::Off;
    a.task_act(Hit::TryAgain);
    assert_eq!(
        a.task_sent.requests, sent,
        "nothing is sent with the AI off"
    );
    assert_eq!(a.ai.waiting(), waiting, "and nothing is waited for");
    let run = run_of(&a);
    assert!(run.in_flight.is_empty());
    assert!(
        run.failed.iter().any(|(_, why)| why == crate::ai::AI_OFF),
        "{:?}",
        run.failed
    );
}
