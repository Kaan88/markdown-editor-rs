use super::*;
use crate::{
    app::files_tests::{app, open_now, scratch},
    keys::{Key, KeyName},
    parts_ui::{Files, Hit},
    replace_ui::OutRow,
};
use std::fs;

const SOURCE: &str =
    "\u{feff}# Loose\r\n\r\nA tomato sauce.\r\n\r\nKeep this.\r\n\r\nA sourdough loaf.\r\n";
const PASTA: &str = "\u{feff}# Pasta\r\n\r\nBoil gently.\r\n";
const BREAD: &str = "# Bread\n\nRest the dough.\n";
const ANSWER: &str = r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":1},{"from":7,"to":7,"note":1,"heading":"Starter care","confidence":1}]}"#;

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
        self.a.key_pressed(Key::Name(KeyName::Enter), None);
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
                assert_ne!(rec.originals[0].sha256, rec.originals[0].written);
            }
            _ => {}
        }
        if step != Step::Close {
            assert_eq!(text(&c.src), SOURCE);
        }
        Ok(())
    });
    assert_eq!(
        steps,
        [
            Step::Start,
            Step::Note(0),
            Step::Note(1),
            Step::SaveOutcome,
            Step::Source,
            Step::Close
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
        if step == Step::Source {
            let rec = record(&c.library).record;
            assert_eq!(rec.notes.len(), 1, "outcome saved before the source");
            assert_eq!(rec.originals.len(), 2);
        }
        Ok(())
    });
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
    c.a.run_undo(run.clone());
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
        Step::Source | Step::Close => panic!("no source write or close after a record failure"),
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
    c.a.run_undo(run.path);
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

#[test]
fn a_failed_close_keeps_actual_digests_and_undo_still_works() {
    let mut c = Case::new("parts-run-close-fails");
    c.review(true, BREAD);
    c.a.parts_apply_with(|step| {
        if step == Step::Close {
            Err("record is busy".into())
        } else {
            Ok(())
        }
    });
    let run = record(&c.library);
    assert_eq!(run.record.state, runs::State::Writing);
    assert_eq!(
        run.record.originals[0].written,
        sha256_hex(text(&c.src).as_bytes())
    );
    assert_ne!(text(&c.src), SOURCE);
    assert!(c.report().warning.contains("could not be marked done"));
    c.a.run_undo(run.path);
    c.all_original();
}

#[test]
fn leave_it_whole_does_not_write_the_source_even_after_note_success() {
    let mut c = Case::new("parts-run-leave");
    c.review(false, BREAD);
    c.a.parts_apply_with(|step| {
        assert_ne!(step, Step::Source);
        Ok(())
    });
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
    c.a.run_undo(run.clone());
    assert_eq!(c.a.parts_review.as_ref().unwrap().tick, tick);
    fs::write(&c.src, filed).unwrap();
    c.a.run_undo(run);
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
        assert!(!matches!(step, Step::Source | Step::Close));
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
        assert!(!matches!(step, Step::Source | Step::Close));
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
    c.a.run_undo(disk.path);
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
            Step::Note(0),
            Step::SaveOutcome,
            Step::Source,
            Step::Close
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
    c.a.run_undo(run);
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
