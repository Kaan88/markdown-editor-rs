//! Edit each asks one file ahead (D-326): while one file is asked for or reviewed, the next
//! file's request is out, and its answer is held until its turn. Run against the AI tests'
//! engine (`ai_tests`): AHEADSLOW is answered a second late, AHEADHANG never, AHEADRATE with a
//! rate limit, FAILPLEASE with a refused key.

use super::ai_tests::{engine, wait};
use super::files_tests::{app, scratch};
use super::task_tests::{apply_file_review, finish_rewrite_retries};
use super::*;
use crate::ai::Panel;
use crate::task_ui::TaskKind;
use mdedit_core::ai::Connection;
use mdedit_core::runs;

/// Edit each over `files` (name, text) in a scratch folder with a library, the AI on and the
/// instruction typed: the app, the folder and the files' paths.
fn edit_each(tag: &str, files: &[(&str, &str)]) -> (App, PathBuf, Vec<PathBuf>) {
    engine();
    let dir = scratch(tag);
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let paths: Vec<PathBuf> = files
        .iter()
        .map(|(name, text)| {
            let p = dir.join(name);
            std::fs::write(&p, text).expect("file");
            p
        })
        .collect();
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, paths.clone());
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    a.docs.prefs.ai_review_preview = false;
    let s = a.task.as_mut().expect("the window");
    assert_eq!(s.files.len(), files.len(), "every file is in the window");
    s.ai_on = true;
    s.instruction.set_text("Tidy them");
    (a, dir, paths)
}

/// The file the open review is about, by its place in the window.
fn reviewed(a: &App) -> Option<usize> {
    match a.ai.panel.as_ref() {
        Some(Panel::Review(rv)) => rv.file.as_ref().map(|f| f.index),
        _ => None,
    }
}

/// The place of the file asked for ahead, and whether its answer came.
fn ahead(a: &App) -> Option<(usize, bool)> {
    let s = a.task.as_ref()?;
    s.ahead
        .as_ref()
        .map(|h| (h.asking.index, h.answer.is_some()))
}

/// Takes the engine's events for `ms` milliseconds.
fn pump(a: &mut App, ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        a.ai_wake();
        std::thread::sleep(Duration::from_millis(5));
    }
}

const PASTA: &str = "# Pasta\n\nBoil it.\n";
const BREAD: &str = "# Bread\n\nBake it.\n";
const SOUP: &str = "# Soup\n\nStir it.\n";

#[test]
fn release_known_changing_connection_drops_ahead_while_settings_is_open() {
    for conn in [Connection::Off, Connection::OpenAi] {
        let (mut a, _dir, _) = edit_each(
            "ahead-settings-change",
            &[("a.md", PASTA), ("b.md", "AHEADHANG\n")],
        );
        a.task_run();
        wait(&mut a, |a| reviewed(a) == Some(0));
        let id = a
            .task
            .as_ref()
            .unwrap()
            .ahead
            .as_ref()
            .unwrap()
            .asking
            .request;
        a.ai_open_settings();
        let choice = Connection::ALL.iter().position(|c| *c == conn).unwrap();
        a.ai_setting(
            super::modal::AI_CONNECTION,
            mdshared_ui::settings::Value::Choice(choice),
        );
        assert!(a.ui.settings.is_some());
        assert!(ahead(&a).is_none(), "{conn:?}");
        assert!(a.ai.answered(id, false).is_none());
        assert_eq!(reviewed(&a), Some(0));
        if conn == Connection::Off {
            assert!(!a.ai.has_engine());
        }
    }
}

#[test]
fn release_known_turning_off_cancels_an_ahead_request_already_promoted() {
    let (mut a, _dir, _) = edit_each(
        "ahead-promoted-off",
        &[("a.md", PASTA), ("b.md", "AHEADHANG\n")],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    apply_file_review(&mut a);
    let id = a
        .task
        .as_ref()
        .unwrap()
        .promoted
        .expect("the request moved to the front");
    a.ai_open_settings();
    let off = Connection::ALL
        .iter()
        .position(|c| *c == Connection::Off)
        .unwrap();
    a.ai_setting(
        super::modal::AI_CONNECTION,
        mdshared_ui::settings::Value::Choice(off),
    );
    let task = a.task.as_ref().unwrap();
    assert!(task.asking.is_none());
    assert!(task.promoted.is_none());
    assert!(a.ai.answered(id, false).is_none());
}

#[test]
fn changing_model_or_effort_cancels_a_promoted_request() {
    for model in [true, false] {
        let (mut a, _, _) = edit_each(
            "ahead-promoted-model-effort",
            &[("a.md", PASTA), ("b.md", "AHEADHANG\n")],
        );
        let conn = a.docs.prefs.ai_connection;
        a.task_run();
        wait(&mut a, |a| reviewed(a) == Some(0));
        apply_file_review(&mut a);
        let id = a.task.as_ref().unwrap().promoted.unwrap();
        a.ai_open_settings();
        let mut prefs = a.docs.prefs.clone();
        if model {
            prefs.set_ai_model(conn, "other-model");
        } else {
            prefs.set_ai_effort(conn, "high");
        }
        a.set_prefs(prefs);
        assert!(a.task.as_ref().unwrap().promoted.is_none());
        assert!(a.ai.answered(id, false).is_none());
    }
}

#[test]
fn removing_the_active_custom_provider_cancels_a_promoted_request() {
    let (mut a, _, _) = edit_each(
        "ahead-promoted-provider-removed",
        &[("a.md", PASTA), ("b.md", "AHEADHANG\n")],
    );
    let mut prefs = a.docs.prefs.clone();
    prefs.ai_connection = Connection::OpenAi;
    prefs.ai_preset = "custom".into();
    prefs.ai_customs = [1111, 2222]
        .into_iter()
        .map(|port| mdedit_core::ai::CustomProvider {
            name: format!("Provider {port}"),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            model: "same-model".into(),
            effort: String::new(),
        })
        .collect();
    a.set_prefs(prefs);
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    apply_file_review(&mut a);
    let id = a.task.as_ref().unwrap().promoted.unwrap();
    a.ai_open_settings();
    a.ai_settings_action(super::modal::AI_CUSTOM_REMOVE);
    assert!(a.task.as_ref().unwrap().promoted.is_none());
    assert!(a.ai.answered(id, false).is_none());
    assert!(a.docs.prefs.ai_url().contains("2222"));
}

#[test]
fn the_next_file_is_asked_for_while_one_is_reviewed_and_opens_without_a_wait() {
    let (mut a, dir, paths) = edit_each(
        "ahead-next",
        &[("a.md", PASTA), ("b.md", BREAD), ("c.md", SOUP)],
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 2, "the first file and the one ahead");
    assert_eq!(ahead(&a).map(|h| h.0), Some(1), "the second file is ahead");
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    assert_eq!(
        a.task_sent.requests, 2,
        "nothing more while the first is reviewed"
    );
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), BREAD);
    apply_file_review(&mut a);
    // Its answer came while the first was reviewed: its review is open at once.
    assert_eq!(
        reviewed(&a),
        Some(1),
        "the second file's review, without a wait"
    );
    assert_eq!(
        std::fs::read_to_string(&paths[1]).expect("b"),
        BREAD,
        "reviewed before it is written"
    );
    assert_eq!(a.task_sent.requests, 3, "and the third is asked for ahead");
    assert_eq!(ahead(&a).map(|h| h.0), Some(2));
    wait(&mut a, |a| ahead(a).is_some_and(|h| h.1));
    apply_file_review(&mut a);
    assert_eq!(reviewed(&a), Some(2));
    assert_eq!(a.task_sent.requests, 3, "no file is left to ask for");
    assert!(ahead(&a).is_none());
    apply_file_review(&mut a);
    assert!(a.task.is_none(), "the run is over");
    for p in &paths {
        assert_eq!(std::fs::read_to_string(p).expect("written"), "# Done\n");
    }
    let runs = runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].record.originals.len(), 3);
    assert_eq!(runs[0].record.sent.as_ref().unwrap().requests, 3);
}

#[test]
fn never_more_than_one_file_is_asked_for_ahead() {
    let (mut a, _dir, _paths) = edit_each(
        "ahead-one",
        &[
            ("a.md", PASTA),
            ("b.md", BREAD),
            ("c.md", SOUP),
            ("d.md", "# D\n"),
        ],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    pump(&mut a, 200);
    assert_eq!(a.task_sent.requests, 2, "one ahead, not three");
    let first = a
        .task
        .as_ref()
        .and_then(|s| s.ahead.as_ref())
        .map(|h| h.asking.request);
    // Run again asks for the file in front once more; the one ahead stays as it was.
    a.task_review_again();
    wait(&mut a, |a| reviewed(a) == Some(0));
    pump(&mut a, 200);
    assert_eq!(
        a.task_sent.requests, 3,
        "the file in front again, and nothing ahead of it"
    );
    assert_eq!(
        a.task
            .as_ref()
            .and_then(|s| s.ahead.as_ref())
            .map(|h| h.asking.request),
        first,
        "the same request ahead"
    );
    apply_file_review(&mut a);
    assert_eq!(reviewed(&a), Some(1));
    assert_eq!(
        a.task_sent.requests, 4,
        "the third, now one ahead of the second"
    );
    assert_eq!(ahead(&a).map(|h| h.0), Some(2));
    assert!(a.ai.waiting() <= 1, "at most the one ahead is out");
}

#[test]
fn an_answer_that_comes_back_first_waits_for_the_files_before_it() {
    let (mut a, _dir, paths) = edit_each(
        "ahead-order",
        &[("a.md", "# Pasta\n\nAHEADSLOW\n"), ("b.md", BREAD)],
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 2);
    // The second file's answer comes first; nothing of it is shown.
    wait(&mut a, |a| ahead(a).is_some_and(|h| h.1));
    assert!(a.ai.panel.is_none(), "no review before the first file's");
    assert!(
        a.task
            .as_ref()
            .is_some_and(|s| s.asking.as_ref().is_some_and(|q| q.index == 0))
    );
    wait(&mut a, |a| reviewed(a) == Some(0));
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("a review");
    };
    assert_eq!(rv.result, "# Slow\n", "the first file's own answer");
    apply_file_review(&mut a);
    assert_eq!(reviewed(&a), Some(1), "then the second's, at once");
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("a review");
    };
    assert_eq!(rv.result, "# Done\n");
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), BREAD);
}

#[test]
fn stop_cancels_the_request_ahead_and_its_answer_is_never_read() {
    let (mut a, dir, paths) = edit_each(
        "ahead-stop",
        &[
            ("a.md", "# Pasta\n\nAHEADHANG\n"),
            ("b.md", "# Bread\n\nAHEADSLOW\n"),
        ],
    );
    a.task_run();
    assert_eq!(
        a.ai.waiting(),
        2,
        "the first file and the one ahead are out"
    );
    a.task_cancel_request();
    assert_eq!(a.ai.waiting(), 0, "both are cancelled through the engine");
    let s = a.task.as_ref().expect("the window");
    assert!(s.asking.is_none() && s.ahead.is_none());
    assert_eq!(
        s.notice.as_deref(),
        Some("Stopped. b.md was asked for ahead: nothing was written to it.")
    );
    // The second file's answer still comes from the engine; it is dropped.
    pump(&mut a, 1500);
    assert!(a.ai.panel.is_none(), "never shown");
    assert!(
        a.task
            .as_ref()
            .is_some_and(|s| s.ahead.is_none() && s.asking.is_none())
    );
    assert_eq!(
        std::fs::read_to_string(&paths[1]).expect("b"),
        "# Bread\n\nAHEADSLOW\n",
        "never written"
    );
    a.task_close();
    assert!(runs::list(&dir.join("library")).is_empty(), "no record");
}

#[test]
fn closing_the_window_cancels_the_request_ahead_and_the_record_holds_only_what_was_written() {
    let (mut a, dir, paths) = edit_each(
        "ahead-close",
        &[
            ("a.md", PASTA),
            ("b.md", BREAD),
            ("c.md", "# Soup\n\nAHEADSLOW\n"),
        ],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    apply_file_review(&mut a);
    assert_eq!(reviewed(&a), Some(1));
    assert_eq!(ahead(&a), Some((2, false)), "the third is out");
    a.task_close();
    assert_eq!(a.ai.waiting(), 0, "cancelled through the engine");
    pump(&mut a, 1500);
    assert_eq!(
        std::fs::read_to_string(&paths[2]).expect("c"),
        "# Soup\n\nAHEADSLOW\n",
        "never written"
    );
    let runs = runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1);
    let originals: Vec<&str> = runs[0]
        .record
        .originals
        .iter()
        .map(|o| o.text.as_str())
        .collect();
    assert_eq!(originals, [PASTA], "only the file written");
}

#[test]
fn the_ai_turned_off_or_another_connection_in_settings_cancels_the_request_ahead() {
    for (tag, conn) in [
        ("ahead-off", Connection::Off),
        ("ahead-conn", Connection::OpenAi),
    ] {
        let (mut a, _dir, _paths) =
            edit_each(tag, &[("a.md", PASTA), ("b.md", "# Bread\n\nAHEADSLOW\n")]);
        a.task_run();
        wait(&mut a, |a| reviewed(a) == Some(0));
        assert_eq!(ahead(&a), Some((1, false)));
        let id = a
            .task
            .as_ref()
            .and_then(|s| s.ahead.as_ref())
            .map(|h| h.asking.request)
            .expect("out");
        a.ai_open_settings();
        a.docs.prefs.ai_connection = conn;
        a.close_settings();
        assert!(ahead(&a).is_none(), "{tag}: dropped");
        // Settings asks the engine things of its own; the request ahead is no longer waited for.
        assert!(
            a.ai.answered(id, false).is_none(),
            "{tag}: cancelled through the engine"
        );
        assert_eq!(reviewed(&a), Some(0), "{tag}: the review is kept");
    }
    // Settings closed with nothing changed keeps it.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-same",
        &[("a.md", PASTA), ("b.md", "# Bread\n\nAHEADSLOW\n")],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    a.ai_open_settings();
    a.close_settings();
    assert_eq!(ahead(&a), Some((1, false)), "kept");
}

#[test]
fn a_file_changed_after_its_request_ahead_is_refused_at_its_review() {
    let (mut a, _dir, paths) = edit_each("ahead-changed", &[("a.md", PASTA), ("b.md", BREAD)]);
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    let edited = "# Bread\n\nSomeone else edited this.\n";
    std::fs::write(&paths[1], edited).expect("edit");
    apply_file_review(&mut a);
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("the second file's review");
    };
    assert_eq!(rv.original, BREAD, "the review is of what was sent");
    assert_eq!(
        rv.blocked.as_deref(),
        Some(mdedit_core::ai::BLOCKED_CHANGED),
        "and refuses the file as it is now"
    );
    a.task_review_apply();
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), edited);
    // Run again asks for it as it is now.
    let sent = a.task_sent.requests;
    a.task_review_again();
    assert_eq!(a.task_sent.requests, sent + 1);
    wait(&mut a, |a| reviewed(a) == Some(1));
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("a review");
    };
    assert_eq!(rv.original, edited);
    assert!(rv.blocked.is_none());
}

#[test]
fn a_file_edited_before_its_request_ahead_is_reviewed_as_it_was_sent() {
    let (mut a, _dir, paths) = edit_each("ahead-fresh", &[("a.md", PASTA), ("b.md", BREAD)]);
    // Edited after it was added to the window, before the run: the request ahead reads it
    // again, as the file in front is (audit 4, B12).
    let edited = "# Bread\n\nKnead it first.\n";
    std::fs::write(&paths[1], edited).expect("edit");
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    apply_file_review(&mut a);
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("the second file's review");
    };
    assert_eq!(rv.original, edited);
    assert!(rv.blocked.is_none(), "{:?}", rv.blocked);
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), "# Done\n");
}

#[test]
fn an_error_on_the_request_ahead_is_said_at_its_turn_not_before() {
    let (mut a, _dir, paths) = edit_each(
        "ahead-error",
        &[("a.md", PASTA), ("b.md", "# Bread\n\nFAILPLEASE\n")],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    let s = a.task.as_ref().expect("the window");
    assert!(s.blocked.is_none(), "nothing said yet: {:?}", s.blocked);
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("the first file's review");
    };
    assert!(rv.blocked.is_none());
    apply_file_review(&mut a);
    assert!(a.ai.panel.is_none());
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.blocked.as_deref(),
        Some("Claude API refused the key (401). Check Settings \u{203A} AI.")
    );
    assert!(s.asking.is_none() && s.ahead.is_none());
    assert_eq!(a.task_sent.requests, 2, "not asked again");
    assert_eq!(
        std::fs::read_to_string(&paths[1]).expect("b"),
        "# Bread\n\nFAILPLEASE\n"
    );
}

#[test]
fn a_rate_limited_request_ahead_is_asked_again_at_its_turn_one_file_at_a_time() {
    let (mut a, _dir, _paths) = edit_each(
        "ahead-rate",
        &[
            ("a.md", PASTA),
            ("b.md", "# Bread\n\nAHEADRATE\n"),
            ("c.md", SOUP),
        ],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    apply_file_review(&mut a);
    // Its turn asks again, and nothing is asked ahead of it: a rate-limited key is asked one
    // file at a time from then on.
    assert_eq!(a.task_sent.requests, 3, "asked again");
    let s = a.task.as_ref().expect("the window");
    assert!(s.ahead_off && s.ahead.is_none());
    wait(&mut a, |a| {
        a.task.as_ref().is_some_and(|s| s.blocked.is_some())
    });
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.blocked.as_deref(), Some("Too many requests."));
    assert_eq!(a.task_sent.requests, 3);
}

// ---- the review of #54 ------------------------------------------------------------------------

#[test]
fn a_file_added_during_a_run_waits_for_the_next_run() {
    // Review of #54, 1: a file dropped into the window while the run goes on is not sent ahead,
    // nor at the run's end; the next press of the button sends it.
    let (mut a, dir, paths) = edit_each("ahead-added", &[("a.md", PASTA)]);
    let added = dir.join("b.md");
    std::fs::write(&added, BREAD).expect("b");
    a.task_run();
    assert_eq!(a.task_sent.requests, 1);
    a.dropped(added.clone());
    assert_eq!(
        a.task.as_ref().map(|s| s.files.len()),
        Some(2),
        "in the window"
    );
    wait(&mut a, |a| reviewed(a) == Some(0));
    pump(&mut a, 100);
    assert!(ahead(&a).is_none(), "not asked for ahead");
    assert_eq!(a.task_sent.requests, 1, "only the run's own file");
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("a"), "# Done\n");
    assert!(a.ai.panel.is_none(), "no review of it");
    let s = a.task.as_ref().expect("the window stays for it");
    assert!(s.asking.is_none());
    assert_eq!(a.task_sent.requests, 1, "nothing sent for it");
    assert_eq!(
        s.notice,
        Some(super::task::added_wait(1, "b.md", &s.primary_label())),
        "the window says why it stopped"
    );
    assert_eq!(std::fs::read_to_string(&added).expect("b"), BREAD);
    // The next press sends it.
    a.task_run();
    assert_eq!(a.task_sent.requests, 2);
    wait(&mut a, |a| reviewed(a) == Some(1));
}

/// The id of the request asked ahead.
fn ahead_id(a: &App) -> Option<u64> {
    a.task
        .as_ref()
        .and_then(|s| s.ahead.as_ref())
        .map(|h| h.asking.request)
}

#[test]
fn an_answer_that_comes_while_settings_is_open_asks_nothing_ahead() {
    // Review of #54, 2: Settings applies each change at once; an answer that comes meanwhile
    // sends nothing to the connection chosen at that moment. Closed on another connection, the
    // request ahead is dropped, and its file is asked for at its turn.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-settings-open",
        &[
            ("a.md", "# Pasta\n\nAHEADSLOW\n"),
            ("b.md", "# Bread\n\nAHEADHANG\n"),
        ],
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 2);
    let first = ahead_id(&a).expect("asked ahead");
    a.ai_open_settings();
    a.docs.prefs.ai_connection = Connection::OpenAi;
    wait(&mut a, |a| reviewed(a) == Some(0));
    pump(&mut a, 100);
    assert_eq!(
        a.task_sent.requests, 2,
        "nothing sent while Settings is open"
    );
    assert_eq!(ahead_id(&a), Some(first), "the request ahead is as it was");
    a.close_settings();
    assert!(
        ahead(&a).is_none(),
        "dropped: it was asked of another connection"
    );
    assert_eq!(
        a.task_sent.requests, 2,
        "and not asked again until its turn"
    );
    apply_file_review(&mut a);
    assert_eq!(a.task_sent.requests, 3, "its turn asks for it");
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.asking.as_ref().map(|q| q.index), Some(1));
}

#[test]
fn a_held_enter_does_not_apply_the_next_review_unseen() {
    // Review of #54, 7: Enter applies the review; the next file's review, its answer asked
    // ahead, opens at once under the same key. Its auto-repeat while the key is held applies
    // nothing.
    use crate::keys::{Key, KeyName};
    let (mut a, _dir, paths) = edit_each(
        "ahead-held-enter",
        &[("a.md", PASTA), ("b.md", BREAD), ("c.md", SOUP)],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    a.key_event(Key::Name(KeyName::Enter), None, false);
    finish_rewrite_retries(&mut a);
    assert_eq!(reviewed(&a), Some(1), "the first applied, the second shown");
    for _ in 0..3 {
        a.key_event(Key::Name(KeyName::Enter), None, true);
    }
    finish_rewrite_retries(&mut a);
    assert_eq!(reviewed(&a), Some(1), "still shown, not applied");
    // Copy result leaves the file and goes on: held, it does not either.
    a.mods.ctrl = true;
    a.key_event(Key::Name(KeyName::Char('c')), None, true);
    a.mods.ctrl = false;
    assert_eq!(reviewed(&a), Some(1), "still shown, not left");
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), BREAD);
    a.key_event(Key::Name(KeyName::Enter), None, false);
    finish_rewrite_retries(&mut a);
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), "# Done\n");
}

#[test]
fn a_kept_review_applied_after_a_switch_of_task_sends_nothing() {
    // Review of #54, 6: a review kept by Escape, shown again after the window switched to
    // File them, writes its own file; the run of Edit each does not go on, so no other file is
    // sent whole for a rewrite.
    use crate::keys::{Key, KeyName};
    let (mut a, _dir, paths) = edit_each("ahead-kept-switch", &[("a.md", PASTA), ("b.md", BREAD)]);
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    a.key_event(Key::Name(KeyName::Escape), None, false);
    assert!(a.ai.panel.is_none() && a.ai.kept.is_some(), "kept");
    a.task_act(crate::task_ui::Hit::Kind(TaskKind::File));
    assert_eq!(a.task.as_ref().map(|s| s.task), Some(TaskKind::File));
    a.task_run();
    assert_eq!(reviewed(&a), Some(0), "the kept review, shown again");
    let sent = a.task_sent.requests;
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("a"), "# Done\n");
    assert_eq!(a.task_sent.requests, sent, "no rewrite of the next file");
    let s = a.task.as_ref().expect("the window");
    assert!(s.asking.is_none(), "nothing asked");
    assert!(a.ai.panel.is_none());
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), BREAD);
}

#[test]
fn an_unchanged_answer_for_a_file_changed_since_it_was_sent_is_not_passed_over() {
    // Review of #54, 3: the AI changed nothing in what was sent, but the file changed on disk
    // after its request ahead. It is not marked done: the run stops at it and says so, and the
    // next press asks for it as it is now.
    let (mut a, _dir, paths) = edit_each(
        "ahead-same-changed",
        &[("a.md", PASTA), ("b.md", "# Done\n"), ("c.md", SOUP)],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    let edited = "# Done\n\nEdited meanwhile.\n";
    std::fs::write(&paths[1], edited).expect("edit");
    apply_file_review(&mut a);
    assert!(
        a.ai.panel.is_none(),
        "no review: the answer changed nothing"
    );
    let s = a.task.as_ref().expect("the window: the run stops at it");
    assert!(!s.files[1].done, "not passed over");
    assert!(s.asking.is_none() && s.ahead.is_none(), "nothing out");
    assert_eq!(
        s.notice,
        Some(super::task::changed_since_sent("b.md", &s.primary_label()))
    );
    assert_eq!(std::fs::read_to_string(&paths[1]).expect("b"), edited);
    // The next press asks for it as it is now.
    a.task_run();
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.asking.as_ref().map(|q| q.index),
        Some(1),
        "asked for again"
    );
    assert_eq!(ahead(&a).map(|h| h.0), Some(2), "and the next ahead of it");
    wait(&mut a, |a| reviewed(a) == Some(1));
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!("its review");
    };
    assert_eq!(rv.original, edited);
}

#[test]
fn a_rate_limit_that_comes_after_its_turn_is_asked_again_one_file_at_a_time() {
    // Review of #54, 8: the file's turn came while its request ahead was still out, and the
    // rate limit came after. It is asked for again, and nothing more is asked ahead, as for a
    // rate limit that came before its turn.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-late-rate",
        &[
            ("a.md", PASTA),
            ("b.md", "# Bread\n\nAHEADLATERATE\n"),
            ("c.md", SOUP),
        ],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    assert_eq!(ahead(&a), Some((1, false)), "still out");
    apply_file_review(&mut a);
    let s = a.task.as_ref().expect("the window");
    let b = s.asking.as_ref().map(|q| (q.index, q.request));
    assert_eq!(b.map(|b| b.0), Some(1), "its turn waits for it");
    assert_eq!(ahead(&a).map(|h| h.0), Some(2), "the third is asked ahead");
    assert_eq!(a.task_sent.requests, 3);
    // The rate limit comes.
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .is_some_and(|s| s.asking.as_ref().map(|q| (q.index, q.request)) != b)
    });
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.asking.as_ref().map(|q| q.index),
        Some(1),
        "asked for again: {:?}",
        s.blocked
    );
    assert!(s.ahead_off, "one file at a time from now on");
    assert!(s.ahead.is_none(), "the third is no longer asked ahead");
    assert_eq!(a.task_sent.requests, 4);
}

#[test]
fn an_answer_ahead_read_with_the_engines_end_is_kept() {
    // Review of #54, 10: the answer to the request ahead and the engine's end are read in one
    // look. The answer came first, so it is kept; the end touches nothing it answered.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-exit",
        &[("a.md", PASTA), ("b.md", "# Bread\n\nAHEADEXIT\n")],
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 2);
    // The reader queues both answers before it sees EOF and queues the end.
    a.ai.wait_for_engine_end();
    a.ai_wake();
    assert!(!a.ai.has_engine(), "the same wake handled the engine's end");
    assert_eq!(reviewed(&a), Some(0));
    let kept = a
        .task
        .as_ref()
        .and_then(|s| s.ahead.as_ref())
        .is_some_and(|h| matches!(&h.answer, Some(Ok(t)) if t == "# Done\n"));
    assert!(kept, "the answer ahead is kept, not the engine's end");
    apply_file_review(&mut a);
    let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
        panic!(
            "the second file's review: {:?}",
            a.task.as_ref().and_then(|s| s.blocked.clone())
        );
    };
    assert_eq!(rv.result, "# Done\n");
}

#[test]
fn a_request_that_cannot_be_sent_ahead_strands_nothing() {
    // Review of #54, 11: the engine's input is gone when the next file is asked ahead. That
    // request is not sent, and the one out before it is still heard from: its answer, or the
    // engine's end, comes.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-broken-input",
        &[
            ("a.md", PASTA),
            ("b.md", "# Bread\n\nAHEADSLOW\n"),
            ("c.md", SOUP),
        ],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    assert_eq!(ahead(&a), Some((1, false)), "still out");
    a.ai.break_input();
    apply_file_review(&mut a);
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.asking.as_ref().map(|q| q.index),
        Some(1),
        "its turn waits"
    );
    assert!(s.ahead.is_none(), "the third could not be sent");
    wait(&mut a, |a| {
        a.task.as_ref().is_some_and(|s| s.asking.is_none())
    });
    let s = a.task.as_ref().expect("the window");
    assert!(
        reviewed(&a) == Some(1) || s.blocked.is_some(),
        "the second file's answer or the engine's end was heard"
    );
}

#[test]
fn a_window_parked_behind_what_is_sent_takes_the_settings_changed_meanwhile() {
    // Review of #54, 5: the window waits behind "Show what is sent" while Settings turns the AI
    // off or changes the connection. Brought back, it says the connection as it is now, and the
    // request it asked ahead of the old one is dropped.
    for (tag, conn) in [
        ("ahead-parked-off", Connection::Off),
        ("ahead-parked-conn", Connection::OpenAi),
    ] {
        let (mut a, _dir, _paths) =
            edit_each(tag, &[("a.md", PASTA), ("b.md", "# Bread\n\nAHEADHANG\n")]);
        a.task_run();
        wait(&mut a, |a| reviewed(a) == Some(0));
        a.task_review_back();
        assert_eq!(ahead(&a), Some((1, false)), "{tag}: Back keeps it");
        let id = ahead_id(&a).expect("out");
        a.task_show_sent();
        assert!(a.task.is_none() && a.task_parked.is_some(), "{tag}: parked");
        a.ai_open_settings();
        a.docs.prefs.ai_connection = conn;
        a.close_settings();
        a.task_open(TaskKind::Rewrite, Vec::new());
        let via = a.ai_via();
        let s = a.task.as_ref().expect("brought back");
        assert_eq!(s.via, via, "{tag}: the connection as it is now");
        assert_eq!(s.ai_on, conn != Connection::Off, "{tag}");
        assert!(s.ahead.is_none(), "{tag}: dropped");
        assert!(a.ai.answered(id, false).is_none(), "{tag}: cancelled");
    }
}

#[test]
fn with_the_ai_turned_off_during_a_review_the_run_sends_nothing_more() {
    // Review of #54, 13: the AI is turned off in Settings while a file is reviewed. Apply
    // writes it; the run asks the engine for nothing more, and the window says the AI is off.
    let (mut a, _dir, paths) = edit_each(
        "ahead-off-review",
        &[("a.md", PASTA), ("b.md", BREAD), ("c.md", SOUP)],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    a.ai_open_settings();
    a.docs.prefs.ai_connection = Connection::Off;
    a.close_settings();
    let sent = a.task_sent.requests;
    let waiting = a.ai.waiting();
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("a"), "# Done\n");
    assert_eq!(a.task_sent.requests, sent, "nothing sent");
    assert!(a.ai.waiting() <= waiting, "nothing asked of the engine");
    let s = a.task.as_ref().expect("the window");
    assert!(s.asking.is_none() && s.ahead.is_none());
    assert!(!s.ai_on, "it says the AI is off");
    assert!(!s.files[1].done, "the next file waits");
}

#[test]
fn what_is_sent_shows_the_request_ahead_as_it_was_sent() {
    // Review of #54, 14: the file was edited after it was added and before its request went
    // ahead. "Show what is sent" shows that request as it went, not the text read when the file
    // was added.
    let (mut a, _dir, paths) = edit_each("ahead-shown", &[("a.md", PASTA), ("b.md", BREAD)]);
    let edited = "# Bread\n\nKnead it first.\n";
    std::fs::write(&paths[1], edited).expect("edit");
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    a.task_review_back();
    let text = a.task_request_text().expect("the text");
    assert!(text.contains("Knead it first."), "{text}");
    assert!(!text.contains("Bake it."), "{text}");
}

#[test]
fn a_file_gone_or_no_longer_text_after_its_request_ahead_is_refused_at_its_review() {
    // Review of #54, 4: a file that cannot be read, or is no longer UTF-8, when its review
    // opens is not taken for unchanged: the review refuses it, as a changed file.
    for (tag, gone) in [("ahead-gone", true), ("ahead-not-text", false)] {
        let (mut a, _dir, paths) = edit_each(tag, &[("a.md", PASTA), ("b.md", BREAD)]);
        a.task_run();
        wait(&mut a, |a| {
            reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
        });
        if gone {
            std::fs::remove_file(&paths[1]).expect("remove");
        } else {
            std::fs::write(&paths[1], b"# Bread\n\n\xff\xfe Bake it.\n").expect("bytes");
        }
        apply_file_review(&mut a);
        let Some(Panel::Review(rv)) = a.ai.panel.as_ref() else {
            panic!("{tag}: the second file's review");
        };
        assert_eq!(
            rv.blocked.as_deref(),
            Some(mdedit_core::ai::BLOCKED_CHANGED),
            "{tag}"
        );
    }
}

#[test]
fn a_rate_limit_ahead_whose_wait_has_not_passed_is_said_at_its_turn_not_asked_again() {
    // Review of #54, 9: the provider said how long to wait. At the file's turn the wait has not
    // passed, so the file is not asked again into the same limit: the limit is said, as for the
    // file in front, and the window asks one file at a time from then on.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-rate-wait",
        &[
            ("a.md", PASTA),
            ("b.md", "# Bread\n\nAHEADRATEWAIT\n"),
            ("c.md", SOUP),
        ],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    apply_file_review(&mut a);
    assert_eq!(a.task_sent.requests, 2, "not asked again");
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.blocked.as_deref(), Some("Too many requests."));
    assert!(s.ahead_off && s.ahead.is_none() && s.asking.is_none());
}

#[test]
fn the_record_counts_the_request_ahead_at_close() {
    // Review of #54, 15: the record's Sent counts every request the run made, the one asked
    // ahead after the last file written included.
    let (mut a, dir, _paths) = edit_each(
        "ahead-record-count",
        &[
            ("a.md", PASTA),
            ("b.md", BREAD),
            ("c.md", "# Soup\n\nAHEADHANG\n"),
        ],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    apply_file_review(&mut a);
    assert_eq!(reviewed(&a), Some(1));
    assert_eq!(ahead(&a), Some((2, false)), "the third is out");
    assert_eq!(a.task_sent.requests, 3);
    a.task_close();
    let runs = runs::list(&dir.join("library"));
    let sent = runs[0].record.sent.clone().expect("sent");
    assert_eq!(sent.requests, 3, "the one asked ahead at close is counted");
}

#[test]
fn the_record_names_the_connection_the_requests_went_to() {
    // Review of #54, 15: the record names the connection the requests went to, not the one
    // chosen when a file was written.
    let (mut a, dir, _paths) = edit_each(
        "ahead-record-conn",
        &[("a.md", PASTA), ("b.md", BREAD), ("c.md", SOUP)],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    // Settings changes the connection over the review; the first two went to Claude API.
    a.ai_open_settings();
    a.docs.prefs.ai_connection = Connection::OpenAi;
    a.close_settings();
    apply_file_review(&mut a);
    let runs = runs::list(&dir.join("library"));
    let sent = runs[0].record.sent.clone().expect("sent");
    assert_eq!(
        sent.connection,
        Connection::ClaudeApi.key(),
        "where they went"
    );
    assert_eq!(sent.requests, 2);
    // The second is asked anew of the connection chosen now.
    wait(&mut a, |a| reviewed(a) == Some(1));
    let made = a.task_sent.requests;
    a.task_close();
    let runs = runs::list(&dir.join("library"));
    let sent = runs[0].record.sent.clone().expect("sent");
    assert_eq!(sent.requests, made);
    assert_eq!(
        sent.connection,
        Connection::OpenAi.key(),
        "where the last went"
    );
}

#[test]
fn a_request_ahead_dropped_is_the_only_one_a_press_spends_for_nothing() {
    // Review of #54, 16: Back, another instruction, and the button again. The request asked
    // ahead with the old instruction is dropped; nothing more is asked ahead until the button
    // is pressed again, so Stop spends nothing more. At most one request asked ahead is spent
    // for nothing per press of the button.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-bound",
        &[("a.md", PASTA), ("b.md", BREAD), ("c.md", SOUP)],
    );
    a.task_run();
    wait(&mut a, |a| {
        reviewed(a) == Some(0) && ahead(a).is_some_and(|h| h.1)
    });
    assert_eq!(a.task_sent.requests, 2, "the first and the one ahead");
    a.task_review_back();
    a.task
        .as_mut()
        .expect("the window")
        .instruction
        .set_text("Tidy them more");
    a.task_run();
    // The first again; the one ahead, asked with the instruction before, is dropped and not
    // asked again.
    assert_eq!(a.task_sent.requests, 3, "the first again, nothing ahead");
    assert!(ahead(&a).is_none(), "nothing more ahead in this press");
    a.task_cancel_request();
    assert_eq!(a.task_sent.requests, 3, "Stop spends nothing more");
    // The next press asks ahead again.
    a.task_run();
    assert_eq!(a.task_sent.requests, 5);
    assert_eq!(ahead(&a).map(|h| h.0), Some(1));
}

#[test]
fn an_unchanged_answer_while_settings_is_open_sends_the_next_file_once_it_closes() {
    // Review of #54, 2, its second half: an answer that changed nothing goes on to the next
    // file. With Settings open, that sends nothing to the connection chosen at that moment;
    // closed, the run goes on with the connection settled on.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-settings-unchanged",
        &[("a.md", "# Done\n"), ("b.md", "# Bread\n\nAHEADHANG\n")],
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 2, "the first file and the one ahead");
    a.ai_open_settings();
    a.docs.prefs.ai_connection = Connection::OpenAi;
    wait(&mut a, |a| a.task.as_ref().is_some_and(|s| s.files[0].done));
    pump(&mut a, 100);
    assert_eq!(
        a.task_sent.requests, 2,
        "nothing sent while Settings is open"
    );
    a.close_settings();
    let s = a.task.as_ref().expect("the window");
    assert_eq!(s.asking.as_ref().map(|q| q.index), Some(1), "the next file");
    assert_eq!(
        a.task_sent.requests, 3,
        "asked anew: the one ahead was another's"
    );
    assert_eq!(a.task_sent.connection, Connection::OpenAi.key());
}

#[test]
fn a_rate_limit_after_promotion_while_settings_is_open_asks_again_once_it_closes() {
    // Review of #54, 2 with 8: a rate limit on a request promoted to its turn asks for the file
    // again. With Settings open, that waits for it to close, and goes to the connection
    // settled on.
    let (mut a, _dir, _paths) = edit_each(
        "ahead-settings-rate",
        &[
            ("a.md", PASTA),
            ("b.md", "# Bread\n\nAHEADLATERATE\n"),
            ("c.md", SOUP),
        ],
    );
    a.task_run();
    wait(&mut a, |a| reviewed(a) == Some(0));
    apply_file_review(&mut a);
    let s = a.task.as_ref().expect("the window");
    let b = s.asking.as_ref().map(|q| (q.index, q.request));
    assert_eq!(b.map(|b| b.0), Some(1), "its turn waits for it");
    assert_eq!(a.task_sent.requests, 3);
    a.ai_open_settings();
    a.docs.prefs.ai_connection = Connection::OpenAi;
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .is_some_and(|s| s.asking.as_ref().map(|q| (q.index, q.request)) != b)
    });
    pump(&mut a, 100);
    assert_eq!(
        a.task_sent.requests, 3,
        "nothing sent while Settings is open"
    );
    a.close_settings();
    let s = a.task.as_ref().expect("the window");
    assert_eq!(
        s.asking.as_ref().map(|q| q.index),
        Some(1),
        "asked for again"
    );
    assert_eq!(a.task_sent.requests, 4);
    assert_eq!(a.task_sent.connection, Connection::OpenAi.key());
}
