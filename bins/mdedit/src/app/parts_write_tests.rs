use super::*;
use crate::{
    app::files_tests::{app, open_now, scratch},
    keys::{Key, KeyName},
    parts_ui::{Files, Hit},
    replace_ui::OutRow,
};
use mdshared_app::parts::Check;
use mdshared_app::update::sha256_hex;
use std::fs;

const SOURCE: &str =
    "\u{feff}# Loose\r\n\r\nA tomato sauce.\r\n\r\nKeep this.\r\n\r\nA sourdough loaf.\r\n";
const PASTA: &str = "\u{feff}# Pasta\r\n\r\nBoil gently.\r\n";
const BREAD: &str = "# Bread\n\nRest the dough.\n";
const ANSWER: &str = r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":1},{"from":7,"to":7,"note":1,"heading":"Starter care","confidence":1}]}"#;

#[test]
fn release_gate_parts_checks_the_opened_note_before_writing_it() {
    let c = Case::new("parts-descriptor");
    let file = snapshot(&c.pasta, PASTA);
    #[cfg(windows)]
    {
        let path = c.pasta.clone();
        descriptor_tests::AFTER_METADATA.set(Some(Box::new(move || {
            crate::library_pane::test_read::refuse_next(path);
        })));
        assert!(checked_write(&file, "# Updated\n").is_err());
    }
    #[cfg(unix)]
    {
        let path = c.pasta.clone();
        descriptor_tests::AFTER_METADATA.set(Some(Box::new(move || {
            fs::remove_file(&path).unwrap();
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(path)
                    .status()
                    .unwrap()
                    .success()
            );
        })));
        crate::library_pane::test_read::while_fifo(&c.pasta, || {
            assert!(checked_write(&file, "# Updated\n").is_err());
        });
    }
    #[cfg(windows)]
    assert_eq!(text(&c.pasta), PASTA);
}

struct Case {
    a: App,
    dir: PathBuf,
    library: PathBuf,
    src: PathBuf,
    pasta: PathBuf,
    bread: PathBuf,
}

impl Case {
    fn new(tag: &str) -> Self {
        let dir = scratch(tag);
        let library = dir.join("library");
        fs::create_dir(&library).unwrap();
        let mut a = app();
        a.args.no_session = true;
        a.args.behind = true;
        // The no-session entry point copies the explicit MDEDIT_SETTINGS to this field.
        // Inject it per app, rather than setting a process-global env var in parallel tests.
        let settings = dir.join("settings.ini");
        fs::write(&settings, "").unwrap();
        a.settings_override = Some(settings);
        assert_eq!(a.library_dir().as_deref(), Some(library.as_path()));
        let src = dir.join("uncategorized.md");
        let pasta = dir.join("pasta.md");
        let bread = dir.join("bread.md");
        Self {
            a,
            dir,
            library,
            src,
            pasta,
            bread,
        }
    }

    fn review(&mut self, take: bool, bread: &str) {
        let files = Files {
            source: snapshot(&self.src, SOURCE),
            notes: vec![snapshot(&self.pasta, PASTA), snapshot(&self.bread, bread)],
            take,
            instruction: "File the recipes.".into(),
        };
        self.open(files, ANSWER);
    }

    fn open(&mut self, files: Files, answer: &str) {
        let plan = files.parse(answer).unwrap();
        self.a.parts_open_review(plan, files);
        self.a.parts_review.as_mut().unwrap().sent = Some(runs::Sent {
            connection: "fake".into(),
            model: "fixture".into(),
            bytes: 247,
            requests: 1,
        });
    }

    fn report(&self) -> &Report {
        self.a
            .parts_review
            .as_ref()
            .unwrap()
            .report
            .as_ref()
            .unwrap()
    }

    fn refused(&self, why: &str) {
        let card = self.a.parts_review.as_ref().unwrap();
        assert!(self.a.parts_review_open());
        assert!(
            card.report.is_none() && card.apply_label().is_some(),
            "the ticks stay"
        );
        assert!(
            card.write_error
                .as_ref()
                .is_some_and(|s| s.contains(why) && s.contains("Nothing was written")),
            "{:?}",
            card.write_error
        );
        assert!(runs::list(&self.library).is_empty());
    }

    fn all_original(&self) {
        assert_eq!(text(&self.src), SOURCE);
        assert_eq!(text(&self.pasta), PASTA);
        assert_eq!(text(&self.bread), BREAD);
    }

    fn click_report(&mut self, hit: Hit) {
        self.a.compose();
        let (_, rect) = self
            .a
            .parts_review
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find(|(h, _)| *h == hit)
            .unwrap();
        self.a.pointer_moved(rect.cx(), rect.cy());
        self.a.left_press();
        self.a.left_release();
    }

    fn undo_enter(&mut self) {
        self.a.compose();
        self.a.key_event(Key::Name(KeyName::Enter), None, false);
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn snapshot(path: &Path, before: &str) -> File {
    fs::write(path, before).unwrap();
    File::new(
        path.to_path_buf(),
        path.file_name().unwrap().to_string_lossy().into_owned(),
        before.into(),
    )
}

fn record(library: &Path) -> runs::Run {
    let mut list = runs::list(library);
    assert_eq!(list.len(), 1);
    list.pop().unwrap()
}

#[test]
fn notes_are_checked_and_written_in_order_then_the_source_and_all_originals_are_recorded() {
    let mut c = Case::new("parts-run-order");
    c.review(true, BREAD);
    let review = c.a.parts_review.as_mut().unwrap();
    review.pick(crate::parts_ui::RowId::File(
        crate::parts_ui::FileId::Source,
    ));
    let preview = review.comparison().unwrap().0.result().to_owned();
    let mut steps = Vec::new();
    c.a.parts_apply_with(|step| {
        steps.push(step);
        match step {
            Step::Note(0) => {
                let rec = record(&c.library).record;
                assert_eq!(rec.state, runs::State::Writing);
                assert!(
                    rec.originals[0].written.is_empty(),
                    "the source digest is not sealed yet"
                );
                assert_eq!(
                    rec.originals
                        .iter()
                        .map(|o| o.text.as_str())
                        .collect::<Vec<_>>(),
                    [body(SOURCE), body(PASTA), BREAD]
                );
                assert!(rec.originals[0].bom && rec.originals[1].bom);
                assert_eq!(rec.notes[0].ranges, [(3, 3)]);
                assert_eq!(rec.notes[1].ranges, [(7, 7)]);
                assert_eq!(rec.instruction, "File the recipes.");
                assert_eq!(rec.sent.unwrap().requests, 1);
                assert_eq!(text(&c.pasta), PASTA);
                assert_eq!(text(&c.bread), BREAD);
            }
            Step::Note(1) => {
                assert!(text(&c.pasta).contains("A tomato sauce."));
                assert_eq!(text(&c.bread), BREAD);
            }
            Step::Source => {
                assert!(text(&c.pasta).contains("\u{feff}# Pasta\r\n"));
                assert!(text(&c.pasta).contains("\r\nA tomato sauce."));
                assert!(text(&c.bread).contains("## Starter care\n\nA sourdough loaf."));
                let rec = record(&c.library).record;
                assert_eq!(rec.state, runs::State::Writing);
                assert!(
                    rec.originals[0].written.is_empty(),
                    "the locked commit has not started"
                );
            }
            _ => {}
        }
        assert_eq!(text(&c.src), SOURCE);
        Ok(())
    });
    assert_eq!(
        steps,
        [
            Step::Start,
            Step::Note(0),
            Step::Note(1),
            Step::SaveOutcome,
            Step::Source
        ]
    );
    // The final composer trims the blank line at the newly exposed end.
    assert_eq!(text(&c.src), "\u{feff}# Loose\r\n\r\nKeep this.\r\n");
    assert_eq!(text(&c.src), preview);
    let rec = record(&c.library).record;
    assert_eq!(rec.state, runs::State::Done);
    assert_eq!(
        rec.originals[0].written,
        sha256_hex(text(&c.src).as_bytes())
    );
    assert_eq!(c.report().rows.len(), 3);
    assert!(
        c.report()
            .rows
            .iter()
            .all(|row| row.status == Status::Written)
    );
}

#[test]
fn a_note_failure_keeps_its_part_and_the_report_names_each_file_and_the_reason() {
    let mut c = Case::new("parts-run-note-fails");
    c.review(true, BREAD);
    let writable = fs::metadata(&c.pasta).unwrap().permissions();
    c.a.parts_apply_with(|step| {
        if step == Step::Note(0) {
            let mut perms = fs::metadata(&c.pasta).unwrap().permissions();
            perms.set_readonly(true);
            fs::set_permissions(&c.pasta, perms).unwrap();
        }
        Ok(())
    });
    let rec = record(&c.library).record;
    assert_eq!(
        rec.notes.len(),
        1,
        "the locked commit saved only the successful note"
    );
    assert_eq!(rec.originals.len(), 2);
    assert_eq!(
        rec.originals[0].written,
        sha256_hex(text(&c.src).as_bytes())
    );
    fs::set_permissions(&c.pasta, writable).unwrap();
    assert_eq!(text(&c.pasta), PASTA);
    assert!(text(&c.bread).contains("A sourdough loaf."));
    assert!(text(&c.src).contains("A tomato sauce."));
    assert!(!text(&c.src).contains("A sourdough loaf."));
    let report = c.report();
    assert_eq!(
        report
            .rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["pasta.md", "bread.md", "uncategorized.md"]
    );
    assert!(report.rows[0].status == Status::Failed);
    assert_eq!(
        report.rows[0].detail,
        "Not written: pasta.md is read-only. 1 part kept in uncategorized.md."
    );
    assert!(report.rows[1].status == Status::Written && report.rows[2].status == Status::Written);
}

#[test]
fn even_a_same_length_edit_refuses_every_write_and_leaves_no_record() {
    let mut c = Case::new("parts-run-stale");
    c.review(true, BREAD);
    let changed = BREAD.replace("dough", "bread");
    assert_eq!(BREAD.len(), changed.len());
    fs::write(&c.bread, &changed).unwrap();
    c.a.parts_apply();
    c.refused("bread.md changed since it was read");
    assert_eq!(text(&c.bread), changed);
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(text(&c.pasta), PASTA);
    assert!(!c.library.join(".runs").exists());
}

#[test]
fn an_unsaved_tab_refuses_the_entire_run() {
    let mut c = Case::new("parts-run-dirty");
    c.review(true, BREAD);
    let tab = open_now(&mut c.a, &c.bread);
    assert!(
        c.a.docs
            .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None)
    );
    c.a.parts_apply();
    c.refused("changes that are not saved");
    c.all_original();
}

#[test]
fn the_actual_record_size_cap_refuses_before_the_first_write() {
    let mut c = Case::new("parts-run-cap");
    let mut source = String::from("# Loose\n");
    let mut answers = Vec::new();
    let big = "Long notes still leave their originals in one record.\n".repeat(3600);
    let notes: Vec<_> = (0..25)
        .map(|i| {
            source.push_str(&format!("\nRecipe {i}.\n"));
            let line = 3 + i * 2;
            answers.push(format!(
                r#"{{"note":{i},"from":{line},"to":{line},"confidence":1}}"#
            ));
            snapshot(&c.dir.join(format!("note-{i}.md")), &big)
        })
        .collect();
    let paths: Vec<_> = notes.iter().map(|n| n.path.clone()).collect();
    let input = Files {
        source: snapshot(&c.src, &source),
        notes,
        take: true,
        instruction: String::new(),
    };
    assert!(
        input.request("").is_ok(),
        "outlines fit the request, but originals don't fit the record"
    );
    c.open(input, &format!(r#"{{"parts":[{}]}}"#, answers.join(",")));
    c.a.parts_apply();
    c.refused("a record holds 4194304 bytes");
    assert_eq!(text(&c.src), source);
    assert!(paths.iter().all(|p| text(p) == big));
    assert!(!c.library.join(".runs").exists());
}

#[test]
fn a_written_tab_is_reloaded_even_without_a_watcher_event() {
    let mut c = Case::new("parts-run-tabs");
    c.review(true, BREAD);
    let source = open_now(&mut c.a, &c.src);
    let note = open_now(&mut c.a, &c.pasta);
    c.a.parts_apply();
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while c.a.docs.tabs.iter().any(|t| t.is_loading()) && Instant::now() < deadline {
        c.a.docs.wait_load(deadline, None, false);
    }
    let tab_text = |i: usize| c.a.docs.tabs[i].ready().unwrap().buffer.rope().to_string();
    assert!(tab_text(note).contains("A tomato sauce."));
    assert!(!tab_text(source).contains("A tomato sauce."));
}

#[test]
fn undo_from_the_report_restores_every_byte_and_the_cancel_returns_to_it() {
    let mut c = Case::new("parts-run-undo-card");
    c.review(true, BREAD);
    c.undo_enter(); // Enter on the review applies.
    let run = c.report().run.clone();
    c.click_report(Hit::Undo);
    assert!(!c.a.parts_review_open(), "the dialog takes the input");
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .is_some_and(|(asked, words, can)| *asked == run
                && *can
                && [&c.src, &c.pasta, &c.bread]
                    .iter()
                    .all(|p| words.contains(&p.display().to_string())))
    );
    c.a.key_pressed(Key::Name(KeyName::Escape), None);
    assert!(c.a.parts_review_open(), "cancelling returns to the report");
    assert_ne!(text(&c.src), SOURCE);
    c.click_report(Hit::Undo);
    c.undo_enter();
    c.all_original();
    assert!(c.a.parts_review.is_none());
    assert_eq!(record(&c.library).record.state, runs::State::Undone);
}

#[test]
fn undo_from_ai_runs_restores_every_byte() {
    let mut c = Case::new("parts-run-undo-list");
    c.review(true, BREAD);
    c.a.parts_apply();
    c.click_report(Hit::CloseReport);
    assert!(!c.a.parts_review_open());
    c.a.open_runs();
    let rec = &c.a.ui.runs.list[0].record;
    assert_eq!(
        rec.parts_sentence().as_deref(),
        Some("Parts filed · uncategorized.md → 2 notes · 2 parts")
    );
    assert!(!crate::overlays::offers_finish(rec));
    c.a.activate(crate::ui::Hit::DlgRunUndo);
    c.a.compose();
    c.a.activate(crate::ui::Hit::DlgButton(0));
    c.all_original();
    assert!(c.a.ui.dialog.is_none(), "the undo result is visible");
}

#[test]
fn a_note_changed_since_is_kept_and_named_but_a_changed_source_blocks_undo() {
    let mut c = Case::new("parts-run-undo-changed");
    c.review(true, BREAD);
    c.a.parts_apply();
    let run = c.report().run.clone();
    let filed_source = text(&c.src);
    let edited_note = format!("{}\nEdited later.", text(&c.pasta));
    fs::write(&c.pasta, &edited_note).unwrap();
    fs::write(&c.src, "A later source.").unwrap();
    c.a.run_undo_ask(run.clone());
    let (_, why, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(!can && why.contains("nothing is put back") && why.contains("uncategorized.md"));
    c.a.run_undo_for_test(run.clone());
    assert_eq!(text(&c.src), "A later source.");
    assert!(text(&c.bread).contains("A sourdough loaf."));
    fs::write(&c.src, filed_source).unwrap();
    c.a.run_undo_ask(run);
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(
        *can && words.contains("kept with any lines filed into them") && words.contains("pasta.md")
    );
    c.undo_enter();
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(text(&c.bread), BREAD);
    assert_eq!(text(&c.pasta), edited_note);
    let result = c.a.ui.results.replace.outcome.as_ref().unwrap();
    assert!(result.rows.iter().any(|row| matches!(row, OutRow::Skipped { name, why } if name.contains("pasta.md") && why.contains("left any lines filed"))));
}

#[test]
fn the_start_record_must_succeed_before_touching_any_file() {
    let mut c = Case::new("parts-run-start-fails");
    c.review(true, BREAD);
    fs::write(c.library.join(".runs"), "not a directory").unwrap();
    c.a.parts_apply();
    c.refused("Could not start the run");
    c.all_original();
}

#[test]
fn refused_read_only_or_missing_library_never_starts_a_run() {
    let mut c = Case::new("parts-run-readonly");
    c.review(true, BREAD);
    let original = fs::metadata(&c.pasta).unwrap().permissions();
    let mut perms = original.clone();
    perms.set_readonly(true);
    fs::set_permissions(&c.pasta, perms).unwrap();
    c.a.parts_apply();
    fs::set_permissions(&c.pasta, original).unwrap();
    c.refused("pasta.md is read-only");
    c.all_original();
    c.a.settings_override = None;
    c.a.parts_apply();
    c.refused(strings::LIBRARY_NO_FOLDER);
}

#[test]
fn a_failed_outcome_save_leaves_the_full_writing_record_and_source_whole() {
    let mut c = Case::new("parts-run-outcome-fails");
    c.review(true, BREAD);
    c.a.parts_apply_with(|step| match step {
        Step::Note(1) => Err("note is busy".into()),
        Step::SaveOutcome => Err("record is busy".into()),
        Step::Source => panic!("no source commit after a record failure"),
        _ => Ok(()),
    });
    let run = record(&c.library);
    assert_eq!(run.record.state, runs::State::Writing);
    assert_eq!(
        run.record.originals.len(),
        3,
        "the unwritten note's original is safe for recovery"
    );
    assert_eq!(text(&c.src), SOURCE);
    assert!(text(&c.pasta).contains("A tomato sauce."));
    assert_eq!(text(&c.bread), BREAD);
    assert!(c.report().warning.contains("record is busy"));
    c.a.run_undo_for_test(run.path);
    c.all_original();
}

#[test]
fn a_source_write_failure_keeps_both_copies_and_the_run_is_still_undoable() {
    let mut c = Case::new("parts-run-source-fails");
    c.review(true, BREAD);
    c.a.parts_apply_with(|step| {
        if step == Step::Source {
            Err("file is busy".into())
        } else {
            Ok(())
        }
    });
    let run = record(&c.library);
    assert_eq!(run.record.state, runs::State::Done);
    assert_eq!(text(&c.src), SOURCE);
    assert!(
        text(&c.pasta).contains("A tomato sauce.") && text(&c.bread).contains("A sourdough loaf.")
    );
    assert!(
        c.report()
            .rows
            .last()
            .unwrap()
            .detail
            .contains("file is busy")
    );
    c.a.run_undo_ask(run.path);
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("still holds its original text")
    );
    c.undo_enter();
    c.all_original();
}

#[cfg(windows)]
#[test]
fn pin_final_an_undo_during_the_parts_commit_is_refused_and_a_failed_close_keeps_digests() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

    let mut c = Case::new("parts-run-locked-commit");
    // Keep the source replacement and the record's close busy long enough to observe
    // the atomic outcome replacement without relying on a hook inside the toolkit.
    let source = format!(
        "{SOURCE}{}",
        "A kept line below the filed parts.\n".repeat(92_000)
    );
    c.open(
        Files {
            source: snapshot(&c.src, &source),
            notes: vec![snapshot(&c.pasta, PASTA), snapshot(&c.bread, BREAD)],
            take: true,
            instruction: "File the recipes.".into(),
        },
        ANSWER,
    );
    let mut watch = None;
    c.a.parts_apply_with(|step| {
        if step == Step::Source {
            let run = record(&c.library);
            let original_len = fs::metadata(&run.path).unwrap().len();
            let started = std::sync::Arc::new(std::sync::Barrier::new(2));
            let watcher_started = started.clone();
            watch = Some(std::thread::spawn(move || {
                let mut a = app();
                let mut gate = crate::app::plan_write::PlanGate::new(&mut a, run.library.clone());
                watcher_started.wait();
                let until = Instant::now() + Duration::from_secs(5);
                // A rename can publish the new length before Windows lets another
                // handle open the file. Share reads and writes, but keep the new record
                // open without delete sharing so the final replacement must fail.
                let mut options = fs::OpenOptions::new();
                options.read(true).share_mode(1 | 2);
                let held = loop {
                    if fs::metadata(&run.path).is_ok_and(|m| m.len() != original_len) {
                        match options.open(&run.path) {
                            Ok(held) => break held,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::NotFound
                                    || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                            }
                            Err(e) => panic!("open the published outcome: {e}"),
                        }
                    }
                    assert!(Instant::now() < until, "the commit publishes an outcome");
                    std::thread::yield_now();
                };
                let undo = runs::undo(&run.path, &run.record, &run.library, &mut gate);
                (held, undo)
            }));
            started.wait();
        }
        Ok(())
    });

    let (held, undo) = watch.expect("source commit started").join().unwrap();
    assert_eq!(
        undo.refusal.as_deref(),
        Some(
            std::io::Error::from(fs::TryLockError::WouldBlock)
                .to_string()
                .as_str()
        ),
        "undo must encounter the writer's lock: {undo:?}"
    );
    drop(held);
    let run = record(&c.library);
    assert_eq!(run.record.state, runs::State::Writing);
    assert_eq!(
        run.record.originals[0].written,
        sha256_hex(text(&c.src).as_bytes())
    );
    assert_ne!(text(&c.src), source);
    assert!(c.report().warning.contains("could not be marked done"));
    c.a.run_undo_for_test(run.path);
    assert_eq!(text(&c.src), source);
    assert_eq!(text(&c.pasta), PASTA);
    assert_eq!(text(&c.bread), BREAD);
}

#[test]
fn leave_it_whole_does_not_write_the_source_even_after_note_success() {
    let mut c = Case::new("parts-run-leave");
    c.review(false, BREAD);
    let old = fs::metadata(&c.src).unwrap().permissions();
    let mut read_only = old.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&c.src, read_only).unwrap();
    c.a.parts_apply_with(|step| {
        assert_ne!(step, Step::Source);
        Ok(())
    });
    assert!(fs::metadata(&c.src).unwrap().permissions().readonly());
    fs::set_permissions(&c.src, old).unwrap();
    assert_eq!(text(&c.src), SOURCE);
    assert!(text(&c.bread).contains("A sourdough loaf."));
    assert!(c.report().rows.last().unwrap().status == Status::Kept);
    let rec = record(&c.library).record;
    assert_eq!(rec.originals[0].sha256, rec.originals[0].written);
}

#[test]
fn a_verified_duplicate_can_leave_the_source_without_rewriting_its_note() {
    let mut c = Case::new("parts-run-duplicate");
    let bread = "# Bread\n\nA sourdough loaf.\n";
    c.review(true, bread);
    c.a.parts_apply();
    assert_eq!(text(&c.bread), bread);
    assert!(!text(&c.src).contains("A sourdough loaf."));
    assert!(c.report().rows[1].detail.contains("Already held"));
}

#[test]
fn undo_recognizes_a_leading_content_character_exposed_by_a_cut() {
    let mut c = Case::new("parts-run-content-bom");
    let before = "```text\nA tomato sauce.\n```\n\u{feff}Keep this.\n";
    let after = "\u{feff}Keep this.\n";
    let input = Files {
        source: snapshot(&c.src, before),
        notes: vec![snapshot(&c.pasta, PASTA)],
        take: true,
        instruction: String::new(),
    };
    c.open(
        input,
        r#"{"parts":[{"from":1,"to":3,"note":0,"confidence":1}]}"#,
    );
    c.a.parts_apply();
    assert_eq!(text(&c.src), after);
    let run = record(&c.library);
    assert!(!run.record.originals[0].bom);
    assert_eq!(
        run.record.originals[0].written,
        sha256_hex(after.as_bytes())
    );
    c.a.run_undo_ask(run.path);
    assert!(c.a.ui.runs.undo.as_ref().unwrap().2);
    c.undo_enter();
    assert_eq!(text(&c.src), before);
    assert_eq!(text(&c.pasta), PASTA);
}

#[test]
fn undo_rechecks_a_dirty_tab_after_the_question() {
    let mut c = Case::new("parts-run-undo-unsaved");
    c.review(true, BREAD);
    c.a.parts_apply();
    let run = c.report().run.clone();
    let filed_source = text(&c.src);
    let tab = open_now(&mut c.a, &c.bread);
    c.a.run_undo_ask(run);
    assert!(c.a.ui.runs.undo.as_ref().unwrap().2);
    assert!(
        c.a.docs
            .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None)
    );
    c.undo_enter();
    assert!(
        c.a.parts_review_open(),
        "a refused undo returns to its report"
    );
    assert!(
        c.report()
            .undo_refusal
            .as_deref()
            .unwrap()
            .contains("changes that are not saved")
    );
    assert_eq!(text(&c.src), filed_source);
    assert!(text(&c.bread).contains("A sourdough loaf."));
    assert!(
        c.a.ui
            .results
            .replace
            .outcome
            .as_ref()
            .unwrap()
            .title
            .contains("changes that are not saved")
    );
}

#[test]
fn a_late_edit_to_a_duplicate_note_cannot_take_its_line_out_of_the_source() {
    let mut c = Case::new("parts-run-late-duplicate");
    c.review(true, "# Bread\n\nA sourdough loaf.\n");
    c.a.parts_apply_with(|step| {
        if step == Step::Note(1) {
            assert_eq!(record(&c.library).record.state, runs::State::Writing);
            fs::write(&c.bread, BREAD).unwrap();
        }
        Ok(())
    });
    assert_eq!(text(&c.bread), BREAD);
    assert!(text(&c.src).contains("A sourdough loaf."));
    assert!(!text(&c.src).contains("A tomato sauce."));
    assert_eq!(c.report().title, "1 part filed into 1 note");
    assert_eq!(
        c.report().rows[1].detail,
        "Not written: bread.md changed since it was read. 1 part kept in uncategorized.md."
    );
    assert_eq!(record(&c.library).record.notes.len(), 1);
}

#[test]
fn leaving_the_source_whole_does_not_count_a_duplicate_note_as_filed() {
    let mut c = Case::new("parts-run-leave-duplicate");
    let bread = "# Bread\n\nA sourdough loaf.\n";
    c.review(false, bread);
    c.a.parts_apply();
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(text(&c.bread), bread);
    assert!(text(&c.pasta).contains("A tomato sauce."));
    assert_eq!(c.report().title, "1 part filed into 1 note");
    assert!(c.report().rows[1].status == Status::Kept);
}

#[test]
fn undo_in_runs_never_drops_an_unrelated_parked_review() {
    let mut c = Case::new("parts-run-unrelated-review");
    c.review(true, BREAD);
    c.a.parts_apply();
    let run = c.report().run.clone();
    let filed = text(&c.src);
    assert!(c.a.parts_demo("parts-review"));
    c.a.parts_back();
    let tick = c.a.parts_review.as_ref().unwrap().tick;
    fs::write(&c.src, "Edited later.").unwrap();
    c.a.run_undo_for_test(run.clone());
    assert_eq!(c.a.parts_review.as_ref().unwrap().tick, tick);
    fs::write(&c.src, filed).unwrap();
    c.a.run_undo_for_test(run);
    c.all_original();
    assert_eq!(c.a.parts_review.as_ref().unwrap().tick, tick);
    assert!(!c.a.parts_review_open());
}

#[test]
fn middle_press_does_not_reach_a_parts_rename_under_split_or_ai() {
    let mut c = Case::new("parts-middle-modal");
    fs::write(&c.src, "# One\n\ntext\n\n# Two\n\nmore\n").unwrap();
    open_now(&mut c.a, &c.src);
    let open = |a: &App| {
        a.parts_review
            .as_ref()
            .unwrap()
            .rename
            .as_ref()
            .unwrap()
            .input
            .menu_open()
    };
    assert!(c.a.parts_demo("parts-review-rename-menu"));
    assert!(c.a.plan_open_active());
    assert!(open(&c.a));
    c.a.middle_press();
    assert!(open(&c.a), "Split owns the press");
    c.a.plan = None;
    c.a.ai_demo("review");
    assert!(c.a.ai_panel_open());
    c.a.middle_press();
    assert!(open(&c.a), "the AI panel owns the press");
    c.a.ai.panel = None;
    c.a.middle_press();
    assert!(!open(&c.a), "the visible rename menu closes");
}

#[test]
fn a_stale_record_refuses_sealing_before_any_source_write() {
    let mut c = Case::new("parts-run-stale-record");
    c.review(true, BREAD);
    c.a.parts_apply_with(|step| {
        if step == Step::SaveOutcome {
            let mut disk = record(&c.library);
            disk.record
                .instruction
                .push_str(" Changed by another writer.");
            disk.record.close(&disk.path, &c.library).unwrap();
        }
        Ok(())
    });
    let disk = record(&c.library).record;
    assert_eq!(disk.state, runs::State::Writing);
    assert!(disk.originals[0].written.is_empty());
    assert!(disk.instruction.ends_with(" Changed by another writer."));
    assert_eq!(text(&c.src), SOURCE);
    assert!(text(&c.bread).contains("A sourdough loaf."));
    assert!(
        c.report()
            .warning
            .contains("The record could not be updated: The parts record on disk")
    );
}

#[test]
fn a_copy_run_cannot_close_done_when_the_source_changed_during_the_writes() {
    let mut c = Case::new("parts-copy-source-changed");
    c.review(false, BREAD);
    c.a.parts_apply_with(|step| {
        if step == Step::SaveOutcome {
            fs::write(&c.src, "# Revised while filing\n").unwrap();
        }
        Ok(())
    });
    let disk = record(&c.library).record;
    assert_eq!(disk.state, runs::State::Writing);
    assert!(disk.originals[0].written.is_empty());
    assert_eq!(text(&c.src), "# Revised while filing\n");
    assert!(c.report().warning.contains("changed since it was read"));
}

#[test]
fn a_whitespace_insensitive_duplicate_cannot_cut_a_hard_break() {
    let mut c = Case::new("parts-hard-break-duplicate");
    let with_break = "# Loose\n\nFirst line  \nSecond line.\n";
    let without_break = "# Destination\n\nFirst line\nSecond line.\n";
    c.open(
        Files {
            source: snapshot(&c.src, with_break),
            notes: vec![snapshot(&c.pasta, without_break)],
            take: true,
            instruction: "File this.".into(),
        },
        r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#,
    );
    let part = &c.a.parts_review.as_ref().unwrap().plan.parts()[0];
    assert!(part.ticked && !part.checks.contains(&Check::AlreadyThere));
    c.a.parts_apply();
    assert!(!text(&c.src).contains("First line"));
    let actual = text(&c.pasta);
    assert!(actual.contains(without_break));
    assert!(actual.contains("First line  \nSecond line."));
}

#[test]
fn extra_trailing_space_in_the_visible_destination_cannot_prove_a_cut() {
    let mut c = Case::new("parts-destination-whitespace");
    let source = "# Loose\n\nFirst line\nSecond line.\n";
    // The exact copy is inside a fence. Only the whitespace-folded copy is visible to the proof.
    let destination =
        "# Destination\n\n```\nFirst line\nSecond line.\n```\n\nFirst line  \nSecond line.\n";
    c.open(
        Files {
            source: snapshot(&c.src, source),
            notes: vec![snapshot(&c.pasta, destination)],
            take: true,
            instruction: "File this.".into(),
        },
        r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#,
    );
    assert!(
        !c.a.parts_review.as_ref().unwrap().plan.parts()[0]
            .checks
            .contains(&Check::AlreadyThere)
    );
    c.a.parts_apply();
    assert!(!text(&c.src).contains("First line"));
    let actual = text(&c.pasta);
    assert!(actual.contains(destination));
    assert_eq!(actual.matches("First line\nSecond line.").count(), 2);
}

#[test]
fn an_exact_duplicate_with_trailing_space_can_be_cut() {
    let mut c = Case::new("parts-exact-whitespace");
    let source = "# Loose\n\nFirst line  \nSecond line.\n";
    let destination = "# Destination\r\n\r\nFirst line  \r\nSecond line.\r\n";
    c.open(
        Files {
            source: snapshot(&c.src, source),
            notes: vec![snapshot(&c.pasta, destination)],
            take: true,
            instruction: "File this.".into(),
        },
        r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":1}]}"#,
    );
    c.a.parts_apply();
    assert!(c.a.parts_review.as_ref().unwrap().report.is_some());
    assert!(!text(&c.src).contains("First line"));
    assert_eq!(text(&c.pasta), destination);
}

#[test]
fn a_failed_note_with_the_run_text_keeps_its_original_and_prevents_the_source_write() {
    let mut c = Case::new("parts-run-failed-note-with-output");
    c.review(true, BREAD);
    let replacement =
        c.a.parts_review
            .as_ref()
            .unwrap()
            .plan
            .compose_note(1)
            .unwrap()
            .unwrap()
            .text;
    c.a.parts_apply_with(|step| {
        if step == Step::Note(1) {
            fs::write(&c.bread, &replacement).unwrap();
        }
        Ok(())
    });
    assert_eq!(text(&c.src), SOURCE);
    let disk = record(&c.library);
    assert_eq!(disk.record.state, runs::State::Writing);
    assert!(disk.record.originals[0].written.is_empty());
    assert_eq!(disk.record.originals.len(), 3);
    assert!(
        c.report()
            .warning
            .contains("The record could not be updated: bread.md holds the text")
    );
    assert!(!c.report().warning.contains(c.bread.to_str().unwrap()));
    c.a.run_undo_for_test(disk.path);
    c.all_original();
}

#[test]
fn the_undo_question_names_a_gone_note_separately_from_already_original_files() {
    let mut c = Case::new("parts-run-undo-gone");
    c.review(false, BREAD);
    c.a.parts_apply();
    let run = c.report().run.clone();
    fs::write(&c.pasta, PASTA).unwrap();
    fs::remove_file(&c.bread).unwrap();
    c.a.run_undo_ask(run);
    let (_, sentence, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(!can);
    assert!(sentence.contains("still holds its original text"));
    assert!(sentence.contains("1 other file already holds its original text"));
    assert!(sentence.contains(&format!("Gone or unreadable: {}.", c.bread.display())));
}

/// A part filed into pasta.md and one given a new note's title (ai-tasks-next-plan 3.2).
const NEW_ANSWER: &str = r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":1},{"from":7,"to":7,"new":"Bread baking","confidence":1}]}"#;
/// The new note: the title line, a blank line and the source's own line, with its breaks.
const NEW_NOTE: &str = "# Bread baking\r\n\r\nA sourdough loaf.\r\n";

impl Case {
    /// The review of [`NEW_ANSWER`]: pasta.md sent, bread-baking.md proposed.
    fn review_new(&mut self) {
        let files = Files {
            source: snapshot(&self.src, SOURCE),
            notes: vec![snapshot(&self.pasta, PASTA)],
            take: true,
            instruction: "File the recipes.".into(),
        };
        self.open(files, NEW_ANSWER);
    }

    fn new_note(&self) -> PathBuf {
        self.dir.join("bread-baking.md")
    }

    /// A group of the library that lists the source, read into the window.
    fn list_source(&mut self) -> PathBuf {
        let group = self.library.join("Recipes.md");
        let line = mdshared_app::library::link_line("Loose", &self.src);
        fs::write(&group, format!("# Recipes\n\n{line}\n")).unwrap();
        self.a.library_rows();
        group
    }
}

#[test]
fn a_new_note_is_made_beside_the_source_and_listed_with_it_before_anything_else_is_written() {
    let mut c = Case::new("parts-new-made");
    let group = c.list_source();
    c.review_new();
    let mut steps = Vec::new();
    let note = c.new_note();
    c.a.parts_apply_with(|step| {
        steps.push(step);
        match step {
            Step::NewNote(_) => {
                assert!(!note.exists());
                let rec = record(&c.library).record;
                assert_eq!(rec.version, runs::RECORD_VERSION_NEW_NOTES);
                assert!(rec.notes.iter().any(|n| n.path == note && !n.created));
            }
            Step::Links => {
                assert_eq!(text(&note), NEW_NOTE);
                let rec = record(&c.library).record;
                assert!(rec.notes.iter().any(|n| n.path == note && n.created));
                assert_eq!(text(&c.pasta), PASTA, "the new note comes first");
            }
            Step::LinksWritten => {
                assert!(text(&group).contains("bread-baking.md)"));
                let rec = record(&c.library).record;
                assert!(
                    rec.notes
                        .iter()
                        .any(|n| n.path == note && n.created && n.line.is_empty())
                );
                assert_eq!(text(&c.pasta), PASTA, "the destination still waits");
                assert_eq!(text(&c.src), SOURCE, "the source still waits");
            }
            _ => {}
        }
        Ok(())
    });
    assert!(matches!(
        steps.as_slice(),
        [
            Step::Start,
            Step::NewNote(_),
            Step::Links,
            Step::LinksWritten,
            Step::Note(0),
            Step::SaveOutcome,
            Step::Source
        ]
    ));
    assert_eq!(text(&note), NEW_NOTE);
    assert!(text(&c.pasta).contains("A tomato sauce."));
    assert_eq!(text(&c.src), "\u{feff}# Loose\r\n\r\nKeep this.\r\n");
    let listed = text(&group);
    assert!(listed.contains("[Bread baking]("), "{listed}");
    assert!(listed.contains("bread-baking.md)"), "{listed}");
    let report = c.report();
    assert_eq!(report.title, "2 parts filed into 2 notes (1 new)");
    let row = report
        .rows
        .iter()
        .find(|r| r.name == "bread-baking.md")
        .unwrap();
    assert!(row.status == Status::Written && row.detail.starts_with("New note · 3 lines"));
    assert_eq!(record(&c.library).record.state, runs::State::Done);
}

#[test]
fn a_new_note_beside_a_source_the_library_does_not_list_touches_no_library_file() {
    let mut c = Case::new("parts-new-unlisted");
    c.review_new();
    c.a.parts_apply();
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    assert_eq!(
        fs::read_dir(&c.library)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .count(),
        0
    );
    assert!(c.report().warning.is_empty(), "{}", c.report().warning);
}

#[test]
fn a_file_put_there_after_the_plan_refuses_that_note_and_keeps_its_lines() {
    let mut c = Case::new("parts-new-raced");
    c.review_new();
    let note = c.new_note();
    c.a.parts_apply_with(|step| {
        if let Step::NewNote(_) = step {
            fs::write(&note, "# Someone else's\n").unwrap();
        }
        Ok(())
    });
    assert_eq!(text(&note), "# Someone else's\n", "never over a file");
    assert!(text(&c.src).contains("A sourdough loaf."));
    assert!(!text(&c.src).contains("A tomato sauce."));
    let row = c
        .report()
        .rows
        .iter()
        .find(|r| r.name == "bread-baking.md")
        .unwrap();
    assert!(row.status == Status::Failed);
    assert_eq!(
        row.detail,
        "Not made: there is now a bread-baking.md in the folder. 1 part kept in uncategorized.md."
    );
    let rec = record(&c.library).record;
    assert!(
        !rec.notes.iter().any(|n| n.path == note),
        "the record drops it"
    );
}

#[test]
fn an_unticked_new_note_is_not_made_and_its_lines_stay_in_the_source() {
    let mut c = Case::new("parts-new-unticked");
    c.review_new();
    let card = c.a.parts_review.as_mut().unwrap();
    card.untick_new_notes();
    assert_eq!(card.apply_label().as_deref(), Some("File 1 part"));
    c.a.parts_apply();
    assert!(!c.new_note().exists());
    assert!(text(&c.src).contains("A sourdough loaf."));
    assert!(!text(&c.src).contains("A tomato sauce."));
    assert!(!c.report().rows.iter().any(|r| r.name == "bread-baking.md"));
}

#[test]
fn undo_names_the_made_note_and_takes_it_and_its_line_away_with_the_source_back() {
    let mut c = Case::new("parts-new-undo");
    let group = c.list_source();
    let listed = text(&group);
    c.review_new();
    c.a.parts_apply();
    let run = c.report().run.clone();
    c.click_report(Hit::Undo);
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(*can);
    assert!(
        words.contains(&format!(
            "Removes the new note this run made: {}.",
            c.new_note().display()
        )),
        "{words}"
    );
    assert!(
        words.contains("Takes 1 link line out of Recipes."),
        "{words}"
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
    assert_eq!(text(&group), listed);
    c.all_source_and_pasta();
    assert_eq!(record(&c.library).record.state, runs::State::Undone);
    let _ = run;
}

#[test]
fn undo_keeps_a_made_note_changed_since_and_says_so() {
    let mut c = Case::new("parts-new-undo-kept");
    c.review_new();
    c.a.parts_apply();
    let run = c.report().run.clone();
    let edited = format!("{NEW_NOTE}My own line.\r\n");
    fs::write(c.new_note(), &edited).unwrap();
    c.a.run_undo_ask(run.clone());
    let (_, words, _) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(
        words.contains(&format!(
            "New notes changed since, kept with their lines: {}.",
            c.new_note().display()
        )),
        "{words}"
    );
    c.a.run_undo_for_test(run);
    assert_eq!(text(&c.new_note()), edited);
    c.all_source_and_pasta();
}

impl Case {
    fn all_source_and_pasta(&self) {
        assert_eq!(text(&self.src), SOURCE);
        assert_eq!(text(&self.pasta), PASTA);
    }
}

impl Case {
    /// A right press on part `part`'s row, then the lines named, each clicked in turn.
    fn put_by_mouse(&mut self, part: usize, lines: &[&str]) {
        self.a.size = (1280, 800);
        self.a.compose();
        let (_, row) = *self
            .a
            .parts_review
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .find(|(h, _)| *h == Hit::Row(crate::parts_ui::RowId::Part(part)))
            .expect("the part's row");
        self.a.pointer_moved(row.x + 200.0, row.cy());
        self.a.right_press();
        for label in lines {
            self.a.compose();
            let m = &self
                .a
                .parts_review
                .as_ref()
                .unwrap()
                .menu
                .as_ref()
                .unwrap()
                .menu;
            let i = m.items.iter().position(|it| it.label == *label).unwrap();
            let r = m.row_rect(i);
            self.a.pointer_moved(r.cx(), r.cy());
            self.a.left_press();
            self.a.left_release();
        }
        self.a.compose();
    }
}

/// "Put in…" before the write: a part moved by hand to another sent note and one to a new note
/// named on the card are written, recorded and undone as the AI's placements are.
#[test]
fn parts_put_in_by_hand_are_written_and_undone_with_the_run_as_the_ais() {
    let mut c = Case::new("parts-put-undo");
    c.review(true, BREAD);
    // Line 3 from pasta.md to bread.md; line 7 from bread.md to a new note, "Loaves".
    c.put_by_mouse(0, &["Put in\u{2026}", "bread.md"]);
    c.put_by_mouse(1, &["Put in\u{2026}", "New note\u{2026}"]);
    crate::app::files_tests::type_text(&mut c.a, "Loaves");
    c.a.key_pressed(Key::Name(KeyName::Enter), None);
    let card = c.a.parts_review.as_ref().unwrap();
    assert!(card.rename.is_none());
    assert_eq!(card.apply_label().as_deref(), Some("File 2 parts"));
    let loaves = c.dir.join("loaves.md");
    c.undo_enter(); // Enter on the review applies.
    assert_eq!(text(&c.pasta), PASTA, "pasta.md gets nothing now");
    assert_eq!(
        text(&c.bread),
        "# Bread\n\nRest the dough.\n\nA tomato sauce.\n"
    );
    assert_eq!(text(&loaves), "# Loaves\r\n\r\nA sourdough loaf.\r\n");
    assert_eq!(text(&c.src), "\u{feff}# Loose\r\n\r\nKeep this.\r\n");
    assert_eq!(c.report().title, "2 parts filed into 2 notes (1 new)");
    let rec = record(&c.library).record;
    assert!(rec.notes.iter().any(|n| n.path == loaves && n.created));
    c.click_report(Hit::Undo);
    c.undo_enter();
    c.all_original();
    assert!(!loaves.exists(), "the note named on the card is taken away");
    assert_eq!(record(&c.library).record.state, runs::State::Undone);
}

#[test]
fn held_enter_cannot_write_the_put_in_plan() {
    use crate::parts_ui::RowId;

    let mut c = Case::new("parts-put-held-enter");
    c.review(true, BREAD);
    c.a.parts_review.as_mut().unwrap().pick(RowId::Part(0));
    c.a.compose();
    c.a.key_event(Key::Menu, None, false);
    let enter = Key::Name(KeyName::Enter);
    c.a.key_event(enter.clone(), None, false);
    c.a.compose();
    for _ in 0..4 {
        c.a.key_event(enter.clone(), None, true);
        c.a.compose();
    }
    c.all_original();
    assert!(runs::list(&c.library).is_empty());

    c.a.key_event(enter.clone(), None, false);
    c.a.compose();
    c.all_original();
    c.a.key_event(enter.clone(), None, false);
    assert!(text(&c.bread).contains("A tomato sauce."));
    assert_eq!(
        c.report().title,
        "2 parts filed into 1 note, with 1 new heading"
    );
    c.a.key_event(enter, None, true);
    assert!(c.a.parts_review_open());
    assert!(c.a.parts_review.as_ref().unwrap().report.is_some());
}

/// D-341, the owner's word of 2026-12-11 (toolkit #367): items that were one tight list in the
/// source stay one tight list in the new note they are filed into, with no blank line put
/// between them, whether they were next to each other in the source or not.
#[test]
fn a_tight_source_list_stays_tight_in_the_new_note() {
    let mut c = Case::new("parts-new-tight");
    let source = "# Loose\n\n- Flour\n- Water\n- Salt\n- Pepper\n\nKeep this.\n";
    // Flour and Water side by side, then Pepper after Salt, which stays.
    let answer = r#"{"parts":[{"from":3,"to":3,"new":"Baking","confidence":1},{"from":4,"to":4,"new":"Baking","confidence":1},{"from":6,"to":6,"new":"Baking","confidence":1}]}"#;
    let files = Files {
        source: snapshot(&c.src, source),
        notes: Vec::new(),
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(files, answer);
    c.a.parts_apply();
    let note = c.dir.join("baking.md");
    assert_eq!(text(&note), "# Baking\n\n- Flour\n- Water\n- Pepper\n");
    assert_eq!(text(&c.src), "# Loose\n\n- Salt\n\nKeep this.\n");
}

// ---- The review of #51: mdedit's items ----

impl Case {
    /// A group file `name` in the library that lists the source, with `extra` lines after it.
    fn group_listing_source(&self, name: &str, extra: &str) -> PathBuf {
        let group = self.library.join(name);
        let line = mdshared_app::library::link_line("Loose", &self.src);
        let title = name.trim_end_matches(".md");
        fs::write(&group, format!("# {title}\n\n{line}\n{extra}")).unwrap();
        group
    }

    /// The line the window writes for the new note of [`NEW_ANSWER`].
    fn new_note_line(&self) -> String {
        let link = crate::library_pane::link_path(&self.library, &self.new_note());
        mdshared_app::library::link_line("Bread baking", &link)
    }

    fn undo_now(&mut self) {
        let run = self.report().run.clone();
        self.a.run_undo_ask(run.clone());
        self.a.run_undo_for_test(run);
    }
}

/// Review of #51, 6: a note this run made that changed after it was marked (a sync client put
/// another copy there) leaves the source whole: its lines are not cut out to be in no file.
#[test]
fn a_made_note_changed_before_the_source_write_leaves_the_source_whole() {
    let mut c = Case::new("parts-new-receipt");
    c.review_new();
    let note = c.new_note();
    c.a.parts_apply_with(|step| {
        if step == Step::Source {
            fs::write(&note, "# Bread baking\r\n\r\nSomeone else's copy.\r\n").unwrap();
        }
        Ok(())
    });
    assert!(
        text(&c.src).contains("A sourdough loaf."),
        "the source stays whole"
    );
    assert!(text(&c.src).contains("A tomato sauce."));
    let row = c.report().rows.last().unwrap();
    assert!(row.status == Status::Failed, "{:?}", row.detail);
    assert!(
        row.detail.contains("bread-baking.md changed after"),
        "{}",
        row.detail
    );
}

/// Review of #51, 7: when the gate refuses the made notes' lines, the record forgets them, so
/// undo takes out no line of the owner's that reads the same.
#[test]
fn a_refused_link_leaves_the_owners_line_that_reads_the_same_at_undo() {
    let mut c = Case::new("parts-new-refused-link");
    let owners = c.new_note_line();
    let group = c.group_listing_source("Recipes.md", &format!("{owners}\n"));
    c.a.library_rows();
    let listed = text(&group);
    c.review_new();
    crate::app::plan_write::REFUSE_LINKS.with(|r| r.set(true));
    c.a.parts_apply();
    crate::app::plan_write::REFUSE_LINKS.with(|r| r.set(false));
    // Since toolkit #371 the line the library holds already is not the run's at all: it is not
    // added again, and the refusal is never reached.
    assert_eq!(text(&group), listed);
    c.undo_now();
    assert_eq!(text(&group), listed, "the owner's line stays");
}

/// Review of #51, 11: a made note a tab holds with changes not saved refuses the undo before
/// anything changes: its line is not taken out of the library to leave it listed nowhere.
#[test]
fn undo_refuses_while_a_made_note_has_changes_not_saved_and_changes_nothing() {
    let mut c = Case::new("parts-new-undo-dirty");
    let group = c.list_source();
    c.review_new();
    c.a.parts_apply();
    let listed = text(&group);
    let filed = text(&c.src);
    let note = c.new_note();
    let tab = open_now(&mut c.a, &note);
    assert!(
        c.a.docs
            .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None)
    );
    let run = c.report().run.clone();
    c.a.run_undo_ask(run.clone());
    assert!(!c.a.ui.runs.undo.as_ref().unwrap().2, "refused");
    c.a.run_undo_for_test(run);
    assert_eq!(text(&group), listed, "its line stays");
    assert_eq!(text(&c.src), filed);
    assert_eq!(text(&note), NEW_NOTE);
}

/// Review of #51, 12: the first approval cannot remove a note the dialog said would stay.
#[test]
fn pin_final_undo_refuses_when_a_listing_disappears_after_approval() {
    let mut c = Case::new("parts-run-approved-hold");
    let filed_group = c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let note = c.new_note();
    let other = c.library.join("Other.md");
    let link = mdshared_app::library::link_line("Also listed here", &note);
    fs::write(&other, format!("# Other\n\n{link}\n")).unwrap();
    let filed_source = text(&c.src);
    let group = text(&filed_group);
    c.click_report(Hit::Undo);
    let approval = c.a.ui.runs.asked.as_ref().unwrap();
    assert!(approval.plan.held.iter().any(|p| same_path(p, &note)));
    assert!(!approval.plan.notes.iter().any(|p| same_path(p, &note)));
    fs::remove_file(other).unwrap();

    c.undo_enter();

    let out = c.a.ui.results.replace.outcome.as_ref().unwrap();
    assert!(out.title.contains("undo plan changed"), "{}", out.title);
    assert_eq!(text(&c.src), filed_source);
    assert_eq!(text(&filed_group), group);
    assert!(note.is_file());
    c.a.run_undo_ask(c.report().run.clone());
    let (_, again, can) = c.a.ui.runs.undo.as_ref().expect("a fresh question");
    assert!(*can && again.contains("Removes the new note"), "{again}");
}

/// Review of #51, 13: a source reached through `..` gets its new notes beside it, not refused
/// after the request was paid for.
#[test]
fn a_source_reached_through_dot_dot_gets_its_new_notes() {
    let mut c = Case::new("parts-new-dotdot");
    let through = c.library.join("..").join("uncategorized.md");
    let files = Files {
        source: snapshot(&through, SOURCE),
        notes: vec![snapshot(&c.pasta, PASTA)],
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(files, NEW_ANSWER);
    c.a.parts_apply();
    assert!(c.a.parts_review.as_ref().unwrap().write_error.is_none());
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    assert!(!text(&c.src).contains("A sourdough loaf."));
}

/// Review of #51, 14: a source listed in two groups lists its new notes in the group the window
/// was opened from; opened from neither, in none, and the report says so.
#[test]
fn a_source_in_two_groups_lists_its_notes_where_the_window_was_opened_from() {
    for from in [Some("Recipes.md"), None] {
        let mut c = Case::new(&format!("parts-new-two-groups-{}", from.is_some()));
        let baking = c.group_listing_source("Baking.md", "");
        let recipes = c.group_listing_source("Recipes.md", "");
        c.a.library_rows();
        c.review_new();
        c.a.parts_review.as_mut().unwrap().group = from.map(|f| c.library.join(f));
        c.a.parts_apply();
        assert_eq!(text(&c.new_note()), NEW_NOTE);
        assert!(!text(&baking).contains("bread-baking.md"), "{from:?}");
        assert_eq!(
            text(&recipes).contains("bread-baking.md"),
            from.is_some(),
            "{from:?}"
        );
        assert_eq!(
            c.report().warning.contains("listed in more than one place"),
            from.is_none(),
            "{}",
            c.report().warning
        );
    }
}

/// Review of #51, 15: the library file that lists the source is also a note the run files
/// into: the link step does not write it, so the note's own write is not refused for it.
#[test]
fn a_library_file_that_is_a_sent_note_is_not_written_by_the_link_step() {
    let mut c = Case::new("parts-new-group-is-note");
    let group = c.group_listing_source("Recipes.md", "");
    c.a.library_rows();
    let listed = text(&group);
    let files = Files {
        source: snapshot(&c.src, SOURCE),
        notes: vec![snapshot(&group, &listed)],
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(files, NEW_ANSWER);
    c.a.parts_apply();
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    let written = text(&group);
    assert!(written.contains("A tomato sauce."), "{written}");
    assert!(!written.contains("bread-baking.md"), "{written}");
    assert!(!text(&c.src).contains("A tomato sauce."));
    assert!(
        c.report().warning.contains("not listed"),
        "{}",
        c.report().warning
    );
}

/// Review of #51, 16: a group file the made notes' lines would push past what the library's
/// reader takes is not written: it would read as empty next time. The library's writer holds it
/// for every write since the review of #53 (F18); this holds it for the link step.
#[test]
fn the_link_step_refuses_a_group_past_what_the_reader_takes() {
    let mut c = Case::new("parts-new-group-full");
    let line = "Words the owner keeps under the notes, a long line of them.\n";
    let group = c.group_listing_source("Recipes.md", "\n");
    // Filled to 20 bytes short of the limit: the note's line is longer than that.
    let head = text(&group);
    let room = mdshared_app::library::MAX_FILE_BYTES - 20 - head.len();
    let mut pad = line.repeat((room - 1) / line.len());
    pad.push_str(&"x".repeat(room - 1 - pad.len()));
    pad.push('\n');
    fs::write(&group, format!("{head}{pad}")).unwrap();
    c.a.library_rows();
    let listed = text(&group);
    assert_eq!(listed.len(), mdshared_app::library::MAX_FILE_BYTES - 20);
    assert!(c.new_note_line().len() > 20);
    c.review_new();
    c.a.parts_apply();
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    assert_eq!(text(&group), listed, "not written past the limit");
    assert!(c.report().warning.contains("KB"), "{}", c.report().warning);
}

/// Review of #51, 18: Apply says the number the report will: under "Leave it whole" a note
/// that already holds its lines is not written and its part is not counted.
#[test]
fn apply_counts_what_the_report_counts_under_leave_it_whole() {
    let mut c = Case::new("parts-run-leave-count");
    c.review(false, "# Bread\n\nA sourdough loaf.\n");
    assert_eq!(
        c.a.parts_review.as_ref().unwrap().apply_label().as_deref(),
        Some("File 1 part")
    );
    c.a.parts_apply();
    assert_eq!(c.report().title, "1 part filed into 1 note");
}

/// Review of #51, 18: with every new note unticked, the footer says the ticked lines stay in
/// the source, not that they are already filed.
#[test]
fn unticked_new_notes_say_their_lines_stay_in_the_source() {
    let mut c = Case::new("parts-new-footer");
    let answer = r#"{"parts":[{"from":7,"to":7,"new":"Bread baking","confidence":1}]}"#;
    let files = Files {
        source: snapshot(&c.src, SOURCE),
        notes: Vec::new(),
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(files, answer);
    let card = c.a.parts_review.as_mut().unwrap();
    card.untick_new_notes();
    assert_eq!(card.apply_label(), None);
    let (said, _) = card.footer_note();
    assert!(said.contains("stay in the source"), "{said}");
    assert!(!said.contains("already filed"), "{said}");
}

// ---- Toolkit #371, the review of toolkit #369: what mdedit does on it ----

/// #371 (a): a library file whose last line has no line break is given back byte for byte by
/// undo: the gate says what its add read and wrote (`add_links_read`).
#[test]
fn a_group_file_with_no_last_line_break_is_given_back_byte_for_byte() {
    let mut c = Case::new("parts-new-unended-group");
    let group = c.library.join("Recipes.md");
    let line = mdshared_app::library::link_line("Loose", &c.src);
    let listed = format!("# Recipes\r\n\r\n{line}");
    fs::write(&group, &listed).unwrap();
    c.a.library_rows();
    c.review_new();
    c.a.parts_apply();
    assert!(text(&group).contains("bread-baking.md"), "{}", text(&group));
    c.undo_now();
    assert!(!c.new_note().exists());
    assert_eq!(text(&group), listed);
}

/// #371 (b, c): when the made notes' lines cannot be added, the run stops there: no other note
/// is written, the source is left whole, and the report says so.
#[test]
fn a_refused_link_stops_the_run_and_leaves_the_notes_and_source_whole() {
    let mut c = Case::new("parts-new-link-stops");
    let group = c.list_source();
    let listed = text(&group);
    c.review_new();
    crate::app::plan_write::REFUSE_LINKS.with(|r| r.set(true));
    c.a.parts_apply();
    crate::app::plan_write::REFUSE_LINKS.with(|r| r.set(false));
    assert_eq!(text(&c.new_note()), NEW_NOTE, "the note made stays");
    assert_eq!(text(&group), listed);
    assert_eq!(text(&c.pasta), PASTA, "no other note is written");
    assert_eq!(text(&c.src), SOURCE, "the source is left whole");
    assert!(
        c.report().warning.contains("stopped"),
        "{}",
        c.report().warning
    );
    let pasta = c
        .report()
        .rows
        .iter()
        .find(|r| r.name == "pasta.md")
        .unwrap();
    assert!(pasta.status == Status::Failed, "{}", pasta.detail);
    // Undo takes the made note away and leaves the rest as it is.
    c.undo_now();
    assert!(!c.new_note().exists());
    c.all_source_and_pasta();
}

/// #371 (d): a drive that cannot make a file without the risk of writing over one is said so in
/// the report's words.
#[test]
fn a_drive_that_cannot_make_a_note_safely_says_so() {
    let unsupported = std::io::Error::new(std::io::ErrorKind::Unsupported, "no way");
    let said = why_not_made("bread-baking.md", &unsupported);
    assert!(
        said.contains("this drive cannot make bread-baking.md"),
        "{said}"
    );
    let taken = std::io::Error::new(std::io::ErrorKind::AlreadyExists, "taken");
    assert_eq!(
        why_not_made("bread-baking.md", &taken),
        "there is now a bread-baking.md in the folder"
    );
}

/// #371 (e): a record named as started in the same second or later that cannot be read may own
/// what the run made: the question names it, and what it may own stays.
#[test]
fn review63_the_undo_question_names_a_record_that_may_belong_to_a_later_run() {
    let mut c = Case::new("parts-new-unread-later");
    c.list_source();
    c.review_new();
    c.a.parts_apply();
    let run = c.report().run.clone();
    let stem = run.file_stem().unwrap().to_string_lossy().into_owned();
    let later = run.with_file_name(format!("{stem}-2.json"));
    fs::write(&later, "{ not a record").unwrap();
    c.a.run_undo_ask(run);
    let (_, words, _) = c.a.ui.runs.undo.clone().unwrap();
    assert!(words.contains("cannot be read"), "{words}");
    assert!(words.contains("may belong to later runs"), "{words}");
    assert!(words.contains("may claim"), "{words}");
    assert!(
        words.contains(&later.file_name().unwrap().to_string_lossy().into_owned()),
        "{words}"
    );
}

#[test]
fn review63_a_held_made_note_with_unsaved_text_blocks_the_undo() {
    let mut c = Case::new("review63-held-dirty-note");
    let group = c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let other = c.library.join("Other.md");
    fs::write(&other, format!("# Other\n\n{}\n", c.new_note_line())).unwrap();
    let listed = text(&group);
    let filed = text(&c.src);
    let note = c.new_note();
    let tab = open_now(&mut c.a, &note);
    assert!(
        c.a.docs
            .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None)
    );
    c.click_report(Hit::Undo);
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(!can && words.contains("not saved"), "{words}");
    c.undo_enter();
    assert_eq!(text(&c.src), filed);
    assert_eq!(text(&group), listed);
    assert_eq!(text(&note), NEW_NOTE);
}

#[test]
fn review63_the_report_keeps_credit_for_links_written_before_the_record_failed() {
    let mut c = Case::new("review63-link-record-failed");
    let group = c.list_source();
    c.review_new();
    let records = c.library.join(".runs");
    let parked = c.library.join("parked-runs");
    crate::app::plan_write::AFTER_LINKS.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            fs::rename(&records, &parked).unwrap();
            fs::write(&records, "a file took the folder's place").unwrap();
        }));
    });
    c.click_report(Hit::Apply);
    assert!(text(&group).contains("bread-baking.md"));
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(text(&c.pasta), PASTA);
    let warning = &c.report().warning;
    assert!(
        warning.contains("Added 1 link to Recipes")
            && warning.contains("the run record could not track those links")
            && warning.contains("stopped before filing into existing notes"),
        "{warning}"
    );
}

#[test]
fn review63_second_mixed_filing_report_counts_only_the_links_actually_written() {
    let mut c = Case::new("review63-second-mixed-filing");
    let group = c.list_source();
    c.open(
        Files {
            source: snapshot(&c.src, SOURCE),
            notes: vec![],
            take: true,
            instruction: "File the recipes.".into(),
        },
        r#"{"parts":[{"from":3,"to":3,"new":"Tomatoes","confidence":1},{"from":7,"to":7,"new":"Bread baking","confidence":1}]}"#,
    );
    let mut made = 0;
    c.a.parts_apply_with(|step| {
        if matches!(step, Step::NewNote(_)) {
            made += 1;
            if made == 2 {
                return Err("the second note could not be written".into());
            }
        }
        if step == Step::LinksWritten {
            return Err("the record could not be written".into());
        }
        Ok(())
    });
    assert_eq!(
        mdshared_app::library::parse(&text(&group), &c.library)
            .entries
            .len(),
        2
    );
    let warning = &c.report().warning;
    assert!(warning.contains("Added 1 link to Recipes"), "{warning}");
    assert!(warning.contains("1 new note not made"), "{warning}");
}

#[test]
fn review63_parts_undo_names_a_note_it_will_remove_permanently() {
    let mut c = Case::new("review63-undo-no-bin");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    c.a.recycle = Box::new(crate::recycle::NoBin);
    c.click_report(Hit::Undo);
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(
        *can && words.starts_with("Permanently removes bread-baking.md"),
        "{words}"
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
}

#[test]
fn review63_second_undo_asks_again_when_the_bin_becomes_permanent() {
    let mut c = Case::new("review63-second-undo-no-bin");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    c.a.recycle = Box::new(crate::recycle::FolderBin::new(&c.dir.join("bin")));
    c.click_report(Hit::Undo);
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("go to the Recycle Bin")
    );
    let filed = text(&c.src);
    c.a.recycle = Box::new(crate::recycle::NoBin);

    c.undo_enter();

    assert_eq!(text(&c.src), filed);
    assert!(c.new_note().exists());
    let (_, words, can) = c.a.ui.runs.undo.as_ref().expect("a new question");
    assert!(
        *can && words.starts_with("Permanently removes bread-baking.md"),
        "{words}"
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
}

fn recycling_question(tag: &str) -> Case {
    let mut c = Case::new(tag);
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    c.a.recycle = Box::new(crate::recycle::FolderBin::new(&c.dir.join("bin")));
    c.click_report(Hit::Undo);
    c.a.compose();
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("go to the Recycle Bin")
    );
    c
}

#[test]
fn review63_third_a_held_enter_cannot_accept_the_renewed_question() {
    let mut c = recycling_question("review63-third-repeated-enter");
    c.a.recycle = Box::new(crate::recycle::NoBin);
    c.undo_enter();
    c.a.compose();
    c.a.key_event(Key::Name(KeyName::Enter), None, true);
    assert!(
        c.new_note().exists(),
        "auto-repeat did not confirm permanent removal"
    );
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .starts_with("Permanently removes")
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
}

#[test]
fn review63_third_a_fresh_key_before_presentation_cannot_accept_the_renewed_question() {
    let mut c = recycling_question("review63-third-early-enter");
    c.a.recycle = Box::new(crate::recycle::NoBin);
    c.undo_enter();
    c.a.key_event(Key::Name(KeyName::Enter), None, false);
    assert!(
        c.new_note().exists(),
        "the new question has yet to be shown"
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
}

#[test]
fn review63_third_a_held_button_cannot_accept_the_renewed_question() {
    let mut c = recycling_question("review63-third-held-button");
    let undo = c.a.hit_rect(crate::ui::Hit::DlgButton(0)).unwrap();
    c.a.pointer_moved(undo.cx(), undo.cy());
    c.a.left_press();
    assert_eq!(c.a.ui.pressed, Some(crate::ui::Hit::DlgButton(0)));
    c.a.recycle = Box::new(crate::recycle::NoBin);
    c.a.key_event(Key::Name(KeyName::Enter), None, false);
    c.a.compose();
    c.a.left_release();
    assert!(
        c.new_note().exists(),
        "the release belonged to the earlier question"
    );
    let undo = c.a.hit_rect(crate::ui::Hit::DlgButton(0)).unwrap();
    c.a.pointer_moved(undo.cx(), undo.cy());
    c.a.left_press();
    c.a.left_release();
    assert!(!c.new_note().exists());
}

#[test]
fn review63_third_a_mouse_press_before_the_renewed_question_is_shown_does_not_arm_it() {
    let mut c = recycling_question("review63-third-early-button");
    let undo = c.a.hit_rect(crate::ui::Hit::DlgButton(0)).unwrap();
    c.a.recycle = Box::new(crate::recycle::NoBin);
    c.a.key_event(Key::Name(KeyName::Enter), None, false);
    c.a.pointer_moved(undo.cx(), undo.cy());
    c.a.left_press();
    c.a.compose();
    c.a.left_release();
    assert!(
        c.new_note().exists(),
        "the press preceded the renewed question"
    );
    c.undo_enter();
    assert!(!c.new_note().exists());
}

#[test]
fn review63_third_failed_reread_disables_the_question_and_keeps_the_error() {
    struct BinThatObscuresRecord(PathBuf);
    impl crate::recycle::RecycleBin for BinThatObscuresRecord {
        fn bin_refusal(&self, _: &Path) -> Option<crate::platform::BinRefusal> {
            fs::write(&self.0, "unreadable").unwrap();
            Some(crate::platform::BinRefusal::NoBin)
        }
        fn recycle(&mut self, _: &Path) -> Result<(), String> {
            panic!("the bin cannot be reached")
        }
        fn open(&self) -> bool {
            false
        }
        fn can_open(&self) -> bool {
            false
        }
    }

    let mut c = recycling_question("review63-third-reread");
    let run = c.report().run.clone();
    let record = fs::read(&run).unwrap();
    c.a.recycle = Box::new(BinThatObscuresRecord(run.clone()));
    c.undo_enter();
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(!can && words.contains("cannot be read"), "{words}");
    assert!(
        c.a.docs
            .toast_line()
            .unwrap()
            .text
            .contains("cannot be read")
    );
    fs::write(&run, record).unwrap();
    c.a.recycle = Box::new(crate::recycle::NoBin);
    assert!(!c.a.run_undo(run));
    assert!(c.new_note().exists());
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("cannot be read")
    );
}

#[test]
fn review63_third_undo_without_an_approval_refuses_permanent_removal() {
    let mut c = Case::new("review63-third-missing-approval");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let run = c.report().run.clone();
    let filed = text(&c.src);
    c.a.recycle = Box::new(crate::recycle::NoBin);

    assert!(!c.a.run_undo(run));
    assert!(c.new_note().exists());
    assert_eq!(text(&c.src), filed);
    let (_, words, can) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(!can && words.contains("question again"), "{words}");
}

#[test]
fn review63_second_undo_cannot_delete_permanently_if_the_bin_changes_during_execution() {
    use crate::platform::BinRefusal;
    use crate::recycle::RecycleBin;
    use std::cell::Cell;
    use std::rc::Rc;

    struct VanishingBin(Rc<Cell<bool>>);
    impl RecycleBin for VanishingBin {
        fn bin_refusal(&self, _: &Path) -> Option<BinRefusal> {
            self.0.get().then_some(BinRefusal::NoBin)
        }
        fn recycle(&mut self, _: &Path) -> Result<(), String> {
            Err("the bin went away".into())
        }
        fn open(&self) -> bool {
            false
        }
        fn can_open(&self) -> bool {
            false
        }
    }

    let mut c = Case::new("review63-second-bin-race");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let no_bin = Rc::new(Cell::new(false));
    c.a.recycle = Box::new(VanishingBin(no_bin.clone()));
    c.click_report(Hit::Undo);
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("go to the Recycle Bin")
    );

    // The library write is inside toolkit undo, after preflight and before disposal.
    let vanishes = no_bin.clone();
    crate::app::library_write::between::set(move || vanishes.set(true));
    c.undo_enter();

    assert!(no_bin.get(), "the bin disappeared during toolkit undo");
    assert!(
        c.new_note().exists(),
        "the question approved recycling only"
    );
    let rows = &c.a.ui.results.replace.outcome.as_ref().unwrap().rows;
    assert!(
        rows.iter().any(|r| matches!(r, OutRow::Failed { .. })),
        "{rows:?}"
    );
}

#[test]
fn review63_parts_undo_shows_a_record_error_even_when_the_bin_refuses() {
    let mut c = Case::new("review63-undo-mark-error");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    c.a.recycle = Box::new(BinThatLosesTheRecord(c.report().run.clone()));
    c.click_report(Hit::Undo);
    c.undo_enter();
    let rows = &c.a.ui.results.replace.outcome.as_ref().unwrap().rows;
    assert!(
        rows.iter().any(
            |row| matches!(row, OutRow::Failed { why, .. } if why.contains("the bin is busy"))
        ),
        "{rows:?}"
    );
    assert!(
        matches!(rows.first(), Some(OutRow::Failed { why, .. }) if why.contains("The record could not be updated")),
        "{rows:?}"
    );
}

#[test]
fn review63_a_record_that_becomes_unreadable_while_asking_reports_the_failure() {
    let mut c = Case::new("review63-undo-missing-record");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let filed = text(&c.src);
    c.click_report(Hit::Undo);
    fs::write(&c.report().run, "unreadable").unwrap();
    c.undo_enter();
    let (_, said, can) =
        c.a.ui
            .runs
            .undo
            .as_ref()
            .expect("the refusal stays visible");
    assert!(
        !can && said.contains("record of that run cannot be read"),
        "{said}"
    );
    assert_eq!(
        c.a.ui.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::RunUndo)
    );
    assert!(c.new_note().exists());
    assert_eq!(text(&c.src), filed);
}

#[test]
fn pin_final_unverified_lines_and_their_notes_stay_and_the_report_gives_the_way_out() {
    let mut c = Case::new("parts-run-unverified-link");
    let group = c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let run = c.report().run.clone();
    c.click_report(Hit::Undo);
    let edited = format!("{}\n## Added later\n", text(&group));
    fs::write(&group, &edited).unwrap();

    c.undo_enter();

    assert!(c.new_note().is_file());
    assert_eq!(text(&group), edited);
    c.all_source_and_pasta();
    assert_eq!(
        runs::load(&run, &c.library).unwrap().state,
        runs::State::UndoPending
    );
    let out = c.a.ui.results.replace.outcome.as_ref().unwrap();
    assert!(out.title.contains("Undo incomplete"), "{}", out.title);
    assert!(out.rows.iter().any(|row| matches!(row,
        OutRow::Failed { name, why } if name == "Recipes.md" && why.contains("cannot be verified")
    )), "{:?}", out.rows);
    assert!(
        out.rows.iter().any(|row| matches!(row,
            OutRow::Skipped { name, why } if name == "To finish undo" && why.contains("by hand")
        )),
        "{:?}",
        out.rows
    );
    let kept = out.rows.iter().position(|row| {
        matches!(row,
            OutRow::Skipped { why, .. } if why == "a line in the library still lists it"
        )
    });
    let restored = out
        .rows
        .iter()
        .position(|row| matches!(row, OutRow::Changed { .. }));
    assert!(matches!((kept, restored), (Some(kept), Some(restored)) if kept < restored));
}

#[test]
fn pin_final_interrupted_undo_requires_confirmation_and_only_clears_the_marker() {
    let mut c = Case::new("parts-run-recovery");
    let group = c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let run = c.report().run.clone();
    let marker = run.with_extension("undo-intent");
    let filed = text(&c.src);
    let listed = text(&group);
    let record_bytes = fs::read(&run).unwrap();
    c.click_report(Hit::Undo);
    fs::write(&marker, "Interrupted undo").unwrap();

    c.undo_enter();

    let status =
        c.a.ui
            .runs
            .recovery
            .as_ref()
            .expect("the toolkit reported recovery");
    assert_eq!(status.marker, marker);
    assert!(
        c.a.ui
            .runs
            .undo
            .as_ref()
            .unwrap()
            .1
            .contains("stopped partway")
    );
    assert!(marker.is_file());
    c.a.key_event(Key::Name(KeyName::Escape), None, false);
    assert!(marker.is_file(), "Cancel keeps the recovery marker");

    // Reopening the same question before the next frame still presents its own buttons.
    c.a.run_undo_ask(run.clone());
    c.undo_enter();
    assert!(
        !marker.exists(),
        "dialog presented: {:?}; toast: {:?}",
        c.a.ui.dialog.as_ref().map(|d| d.presented),
        c.a.docs.toast_line().map(|line| line.text)
    );
    assert_eq!(fs::read(&run).unwrap(), record_bytes);
    assert_eq!(text(&group), listed);
    assert_eq!(text(&c.src), filed);
    assert!(
        c.new_note().is_file(),
        "clearing the marker did not start undo"
    );
}

#[test]
fn pin_final_undo_refuses_a_rewritten_record_even_if_its_plan_is_the_same() {
    let mut c = Case::new("parts-run-approved-record");
    c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let filed_source = text(&c.src);
    c.click_report(Hit::Undo);
    let run = c.report().run.clone();
    let mut changed = runs::load(&run, &c.library).unwrap();
    changed.instruction.push_str(" Edited after the question.");
    changed.close(&run, &c.library).unwrap();

    c.undo_enter();

    let why = c.a.docs.toast_line().unwrap().text;
    assert!(why.contains("record changed"), "{why}");
    assert!(c.new_note().is_file());
    assert_eq!(text(&c.src), filed_source);
}

#[test]
fn pin_final_the_verified_gate_refuses_group_text_that_changed_after_the_proof() {
    let mut c = Case::new("parts-run-verified-gate");
    let group = c.list_source();
    c.review_new();
    c.click_report(Hit::Apply);
    let run = record(&c.library).record;
    let plan = runs::prepare(&run, &c.library);
    let (file, lines) = plan.links.first().unwrap();
    let receipt = run.added.iter().find(|added| added.file == *file).unwrap();
    let edited = format!("{}\n## Added after the proof\n", text(&group));
    fs::write(&group, &edited).unwrap();

    let mut gate = crate::app::plan_write::PlanGate::new(&mut c.a, c.library.clone());
    let error = runs::Gate::remove_links_verified(&mut gate, file, lines, &[], receipt)
        .expect_err("the verified gate rereads the actual group text");
    assert!(error.contains("link receipt"), "{error}");
    assert_eq!(text(&group), edited);
}

#[test]
fn a_mixed_run_records_the_kept_copy_and_undo_restores_only_its_own_changes() {
    let mut c = Case::new("parts-mixed-keep");
    c.review(true, BREAD);
    c.a.parts_review
        .as_mut()
        .unwrap()
        .toggle_keep(crate::parts_ui::RowId::Part(0));
    c.a.parts_apply();
    assert_eq!(
        text(&c.src),
        "\u{feff}# Loose\r\n\r\nA tomato sauce.\r\n\r\nKeep this.\r\n"
    );
    assert!(text(&c.pasta).contains("A tomato sauce.\r\n"));
    assert!(text(&c.bread).contains("A sourdough loaf."));
    let report = c.report();
    assert!(report.rows[0].detail.contains("Kept in source (line 3)"));
    assert!(!report.rows[1].detail.contains("Kept in source"));
    assert_eq!(
        record(&c.library).record.parts_kept().collect::<Vec<_>>(),
        [(3, 3)]
    );

    c.click_report(Hit::Undo);
    c.undo_enter();
    c.all_original();
    assert_eq!(record(&c.library).record.state, runs::State::Undone);
}

#[test]
fn a_copy_only_run_does_not_write_the_source_on_apply_or_undo() {
    let mut c = Case::new("parts-keep-all");
    c.review(true, BREAD);
    let card = c.a.parts_review.as_mut().unwrap();
    for i in [0, 1] {
        card.toggle_keep(crate::parts_ui::RowId::Part(i));
    }
    fs::File::options()
        .write(true)
        .open(&c.src)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
        .unwrap();
    let time = fs::metadata(&c.src).unwrap().modified().unwrap();
    c.a.parts_apply_with(|step| {
        assert_ne!(step, Step::Source);
        Ok(())
    });
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(fs::metadata(&c.src).unwrap().modified().unwrap(), time);
    assert_eq!(
        record(&c.library).record.parts_kept().collect::<Vec<_>>(),
        [(3, 3), (7, 7)]
    );
    c.click_report(Hit::Undo);
    c.undo_enter();
    c.all_original();
    assert_eq!(fs::metadata(&c.src).unwrap().modified().unwrap(), time);
    assert_eq!(record(&c.library).record.state, runs::State::Undone);
}

#[test]
fn marking_a_duplicate_to_keep_leaves_no_work_for_that_part() {
    let mut c = Case::new("parts-keep-duplicate");
    let bread = "# Bread\n\nA sourdough loaf.\n";
    c.review(true, bread);
    let card = c.a.parts_review.as_mut().unwrap();
    card.toggle(crate::parts_ui::RowId::Part(0));
    assert_eq!(card.apply_label().as_deref(), Some("File 1 part"));
    card.toggle_keep(crate::parts_ui::RowId::Part(1));
    assert_eq!(card.apply_label(), None);
    assert!(
        card.rows
            .iter()
            .any(|r| r.id == crate::parts_ui::RowId::Part(1) && r.title.contains("nothing to add"))
    );
}

#[test]
fn keeping_a_part_in_a_new_note_preserves_its_source_and_undo_removes_the_new_note_and_link() {
    let mut c = Case::new("parts-keep-new");
    let group = c.list_source();
    let listed = text(&group);
    c.review_new();
    c.a.parts_review
        .as_mut()
        .unwrap()
        .toggle_keep(crate::parts_ui::RowId::Part(1));
    c.a.parts_apply();
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    assert!(text(&group).contains("bread-baking.md"));
    assert_eq!(
        text(&c.src),
        "\u{feff}# Loose\r\n\r\nKeep this.\r\n\r\nA sourdough loaf.\r\n"
    );
    assert!(
        c.report()
            .rows
            .iter()
            .any(|r| r.name == "bread-baking.md" && r.detail.contains("Kept in source (line 7)"))
    );
    assert_eq!(
        record(&c.library).record.parts_kept().collect::<Vec<_>>(),
        [(7, 7)]
    );

    c.click_report(Hit::Undo);
    c.undo_enter();
    assert!(!c.new_note().exists());
    assert_eq!(text(&group), listed);
    c.all_source_and_pasta();
}

/// Release review 1.8.0, 11: the library is read again before the new notes are placed: a
/// source another program listed since the pane last read the library gets its new note listed
/// beside it.
#[test]
fn a_new_note_is_listed_by_the_library_as_it_reads_at_the_write() {
    let mut c = Case::new("parts-new-fresh-library");
    // The window has read the library, which lists nothing yet.
    c.a.library_rows();
    c.review_new();
    // Another program lists the source now; the window is not told.
    let group = c.library.join("Recipes.md");
    let line = mdshared_app::library::link_line("Loose", &c.src);
    fs::write(&group, format!("# Recipes\n\n{line}\n")).unwrap();
    c.a.parts_apply();
    assert_eq!(text(&c.new_note()), NEW_NOTE);
    let listed = text(&group);
    assert!(listed.contains("bread-baking.md)"), "{listed}");
    assert!(c.report().warning.is_empty(), "{}", c.report().warning);
}

/// Release review 1.8.0, 11: a source in the library folder itself gets no new note beside
/// it, where a Markdown file is read as a group: the run is refused and nothing is written.
#[test]
fn a_new_note_is_never_made_in_the_library_folder_itself() {
    let mut c = Case::new("parts-new-in-root");
    c.src = c.library.join("uncategorized.md");
    c.review_new();
    c.a.parts_apply();
    let card = c.a.parts_review.as_ref().unwrap();
    assert!(card.report.is_none(), "nothing was written");
    let why = card.write_error.clone().unwrap_or_default();
    assert!(why.contains("library folder itself"), "{why}");
    assert!(!c.library.join("bread-baking.md").exists());
    assert_eq!(text(&c.src), SOURCE);
    assert_eq!(text(&c.pasta), PASTA);
}

/// Release review 1.8.0 (a Low): the library file a new note was listed in, open in a tab with
/// changes not saved, stops the undo before anything is put back.
#[test]
fn undo_is_refused_while_the_library_file_of_a_new_note_has_unsaved_changes() {
    let mut c = Case::new("parts-new-undo-group-busy");
    let group = c.list_source();
    c.review_new();
    c.a.parts_apply();
    let run = c.report().run.clone();
    let after = (text(&c.src), text(&c.pasta), text(&group));
    let tab = open_now(&mut c.a, &group);
    assert!(
        c.a.docs
            .edit_in(tab, crate::docs::EditOp::Insert("Unsaved"), None)
    );
    c.a.run_undo_for_test(run);
    assert!(c.new_note().exists(), "the new note stays");
    assert_eq!((text(&c.src), text(&c.pasta), text(&group)), after);
    assert_ne!(record(&c.library).record.state, runs::State::Undone);
}

#[test]
fn parts_undo_recovery_shot_requires_the_marker_dialog() {
    let mut case = Case::new("parts-undo-recovery-shot");
    let app = &mut case.a;
    app.args.shot = Some(case.dir.join("recovery.png"));
    app.split_background_in_test = true;
    assert!(app.parts_demo("parts-undo-recovery-new"));
    assert!(
        app.ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::RunUndo)
    );
    assert!(app.ui.runs.recovery.is_some());
}

#[test]
fn parts_undo_keeps_the_missing_paths_read_by_the_preparation_worker() {
    let mut c = Case::new("parts-undo-worker-gone");
    c.review(false, BREAD);
    c.a.parts_apply();
    let path = c.report().run.clone();
    fs::write(&c.pasta, PASTA).unwrap();
    fs::remove_file(&c.bread).unwrap();
    c.a.split_background_in_test = true;
    c.a.run_undo_ask(path);
    let answer = c.a.undo_check.as_ref().unwrap().wait().unwrap();
    fs::write(&c.bread, BREAD).unwrap();
    c.a.deliver_undo_check(answer);
    let (_, sentence, _) = c.a.ui.runs.undo.as_ref().unwrap();
    assert!(
        sentence.contains(&format!("Gone or unreadable: {}.", c.bread.display())),
        "{sentence}"
    );
}

#[test]
fn parts_apply_and_confirmed_undo_use_the_write_worker() {
    let mut c = Case::new("parts-apply-and-undo-worker");
    c.review(true, BREAD);
    c.a.split_background_in_test = true;
    c.a.parts_apply();
    let done = c.a.split_job.as_ref().unwrap().wait();
    let work = done.expect("the Parts write finished");
    c.a.split_job = None;
    let super::super::super::plan_write::SplitWork::Filed(result) = work else {
        panic!("the worker must file the parts");
    };
    c.a.parts_written(*result, true);
    let path = c.report().run.clone();
    c.a.run_undo_ask(path.clone());
    let answer = c.a.undo_check.as_ref().unwrap().wait().unwrap();
    c.a.deliver_undo_check(answer);
    assert!(!c.a.run_undo(path));
    assert!(c.a.split_job.is_some());
    let until = Instant::now() + std::time::Duration::from_secs(8);
    while c.a.split_job.is_some() {
        assert!(Instant::now() < until);
        c.a.split_take_written();
        std::thread::yield_now();
    }
    c.all_original();
}

#[test]
fn r11_parts_does_not_file_or_cut_when_the_listing_changes_during_its_read() {
    let mut c = Case::new("parts-unstable-listing");
    fs::write(&c.src, SOURCE).unwrap();
    let group = c.library.join("Group.md");
    fs::write(
        &group,
        format!("# Group\n- [From](<{}>)\n", c.src.display()),
    )
    .unwrap();
    let files = Files {
        source: snapshot(&c.src, SOURCE),
        notes: vec![],
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(
        files,
        r#"{"parts":[{"from":3,"to":3,"new":"A new note","confidence":0.9}]}"#,
    );
    assert!(
        c.a.parts_review
            .as_ref()
            .unwrap()
            .plan
            .new_notes()
            .next()
            .is_some()
    );
    let changed = group.clone();
    crate::library_pane::AFTER_COMMIT_READ.with(|hook| {
        hook.set(Some(Box::new(move || {
            fs::write(changed, "# A changed listing\n").unwrap();
        })))
    });
    c.a.parts_apply();
    c.refused("The library changed");
    assert_eq!(text(&c.src), SOURCE);
}

#[test]
fn r12_parts_refuses_an_unreadable_group_in_a_stable_listing() {
    let mut c = Case::new("parts-incomplete-listing");
    fs::write(&c.src, SOURCE).unwrap();
    fs::write(
        c.library.join("Too large.md"),
        vec![b'x'; mdshared_app::library::MAX_FILE_BYTES + 1],
    )
    .unwrap();
    let files = Files {
        source: snapshot(&c.src, SOURCE),
        notes: vec![],
        take: true,
        instruction: "File the recipes.".into(),
    };
    c.open(
        files,
        r#"{"parts":[{"from":3,"to":3,"new":"A new note","confidence":0.9}]}"#,
    );
    c.a.parts_apply();
    c.refused("The library changed");
    assert_eq!(text(&c.src), SOURCE);
}

#[test]
fn r13_parts_clears_filing_after_newer_navigation() {
    let mut c = Case::new("parts-stale-filing");
    c.a.task_open(crate::task_ui::TaskKind::Parts, Vec::new());
    c.review(true, BREAD);
    c.a.split_background_in_test = true;
    c.a.parts_apply();
    assert!(c.a.task.as_ref().unwrap().filing);
    c.a.docs.navigation_revision = c.a.docs.navigation_revision.wrapping_add(1);
    let until = Instant::now() + std::time::Duration::from_secs(6);
    while c.a.split_job.is_some() {
        assert!(Instant::now() < until);
        c.a.split_take_written();
        std::thread::yield_now();
    }
    assert!(!c.a.task.as_ref().unwrap().filing);
    assert!(c.a.parts_review.is_none());
    assert_ne!(fs::read_to_string(&c.bread).unwrap(), BREAD);
}
