//! The examples a task shows while it has no saved prompt (`task_examples.rs`): shown first,
//! a click fills the box and runs nothing, nothing is saved, and they go once a saved prompt of
//! the task's kind exists.

use super::files_tests::{app, scratch};
use super::*;
use crate::task_ui::{Focus, Hit, TaskKind, examples};

fn open(tag: &str, kind: TaskKind) -> (App, PathBuf) {
    let dir = scratch(tag);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.task_open(kind, Vec::new());
    (a, dir)
}

fn examples_drawn(a: &App) -> Vec<usize> {
    a.task
        .as_ref()
        .expect("open")
        .hits
        .iter()
        .filter_map(|(h, _)| match h {
            Hit::Example(k) => Some(*k),
            _ => None,
        })
        .collect()
}

#[test]
fn every_task_has_five_one_line_examples_of_its_own() {
    for task in TaskKind::ALL {
        let list = examples::of(task);
        assert_eq!(list.len(), examples::MAX, "{task:?}");
        for text in list {
            assert!(
                !text.trim().is_empty() && !text.contains('\n') && *text == text.trim(),
                "{task:?}: {text:?} is one clean line"
            );
        }
        // Sorted first: `dedup` drops only neighbours.
        let mut seen = list.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), list.len(), "{task:?}: none twice");
    }
}

#[test]
fn file_its_parts_first_example_is_the_owners_sentence() {
    assert_eq!(
        examples::of(TaskKind::Parts)[0],
        "Bullets that match no existing file go into a new file named for their topic, one per topic."
    );
}

#[test]
fn a_task_with_no_saved_prompt_shows_its_examples_and_a_click_fills_the_box() {
    for task in TaskKind::ALL {
        let (mut a, dir) = open(&format!("examples-{task:?}"), task);
        assert!(a.task.as_ref().expect("open").prompts.is_empty());
        a.compose();
        assert_eq!(examples_drawn(&a), vec![0, 1, 2, 3, 4], "{task:?}");
        let s = a.task.as_ref().expect("open");
        assert!(
            !s.hits.iter().any(|(h, _)| matches!(h, Hit::Prompt(_))),
            "no saved prompt is drawn"
        );
        a.task_act(Hit::Example(2));
        let s = a.task.as_ref().expect("open");
        assert_eq!(s.instruction.text(), examples::of(task)[2]);
        assert_eq!(s.focus, Focus::Instruction);
        assert!(s.prompt_sel.is_none());
        assert!(s.asking.is_none(), "a click fills the box and runs nothing");
        assert!(
            !dir.join("ai-prompts.md").exists(),
            "an example is never written"
        );
    }
}

#[test]
fn the_examples_go_once_the_task_has_a_saved_prompt() {
    let (mut a, _dir) = open("examples-gone", TaskKind::Parts);
    a.compose();
    assert!(!examples_drawn(&a).is_empty());
    a.task
        .as_mut()
        .expect("open")
        .prompts
        .push(mdedit_core::ai::SavedPrompt {
            kind: mdedit_core::ai::PromptKind::Parts,
            name: "Recipe".into(),
            instruction: "File recipes.".into(),
        });
    a.task.as_mut().expect("open").tick += 1;
    a.compose();
    assert!(
        examples_drawn(&a).is_empty(),
        "the saved prompt replaces them"
    );
    // A stale click on an example, once a saved prompt exists, fills nothing.
    a.task_act(Hit::Example(0));
    assert_eq!(a.task.as_ref().expect("open").instruction.text(), "");
}

#[test]
fn an_example_keeps_a_refused_run_refused_until_its_text_changes_like_a_saved_prompt() {
    // As a saved prompt does, a different text from the box's takes back a parts refusal.
    let (mut a, _dir) = open("examples-blocked", TaskKind::Parts);
    a.task.as_mut().expect("open").blocked = Some("refused".into());
    a.task_act(Hit::Example(1));
    assert!(a.task.as_ref().expect("open").blocked.is_none());
    // The same example again, its text already in the box: the refusal stays (review of #47,
    // 8: the test passed if every click cleared it).
    a.task.as_mut().expect("open").blocked = Some("refused".into());
    a.task_act(Hit::Example(1));
    assert_eq!(
        a.task.as_ref().expect("open").blocked.as_deref(),
        Some("refused"),
        "the same text keeps it"
    );
}

/// The window drawn at `w` × `h`, as the screen draws it.
fn draw(a: &mut App, w: u32, h: u32) {
    let mut bm = mdshared_text::Bitmap::new(w, h);
    let mut gfx = mdshared_ui::gfx::Gfx::new();
    let mut p = mdshared_ui::gfx::Painter::new(&mut bm, &mut gfx, 1.0);
    let s = a.task.as_mut().expect("open");
    crate::task_draw::draw(
        &mut p,
        &mdshared_ui::theme::LIGHT,
        s,
        w as f32,
        h as f32,
        false,
        false,
    );
}

/// The examples' list as drawn: under the heading SAVED PROMPTS.
fn examples_list(a: &App) -> mdshared_ui::gfx::Rect {
    let s = a.task.as_ref().expect("open");
    let g = crate::task_ui::geo_with_rows(
        crate::task_ui::card(s.win.0, s.win.1),
        s.files_row,
        s.parts.stacked,
    );
    let p = g.prompts;
    mdshared_ui::gfx::Rect::new(p.x, p.y + 16.0, p.w, p.h - 16.0)
}

/// Review of #47, 2: in the stacked 520 px window, scrolled half a row, an example takes a click
/// only where it is drawn: not over the heading above the list, nor over what is under it.
#[test]
fn a_scrolled_example_takes_a_click_only_inside_the_list() {
    let (mut a, _dir) = open("examples-clip", TaskKind::Parts);
    draw(&mut a, 520, 600);
    let list = examples_list(&a);
    let fit = (list.h / crate::task_ui::EXAMPLE_ROW).floor() as usize;
    assert!(
        fit < examples::MAX,
        "fewer than five fit, so the list scrolls"
    );
    a.task.as_mut().expect("open").prompt_scroll = crate::task_ui::EXAMPLE_ROW / 2.0;
    draw(&mut a, 520, 600);
    let s = a.task.as_ref().expect("open");
    let rows: Vec<_> = s
        .hits
        .iter()
        .filter(|(h, _)| matches!(h, Hit::Example(_)))
        .map(|(_, r)| *r)
        .collect();
    assert!(!rows.is_empty());
    for r in &rows {
        assert!(
            r.y >= list.y && r.bottom() <= list.bottom() + 0.01 && r.h > 0.0,
            "{r:?} inside {list:?}"
        );
    }
    // Just over the list, on its heading's line, and just under it: no example.
    let x = list.x + 40.0;
    for y in [list.y - 3.0, list.bottom() + 3.0] {
        assert!(
            !matches!(s.hit_at(x, y), Some(Hit::Example(_))),
            "y {y}: {:?}",
            s.hit_at(x, y)
        );
    }
}

/// Review of #47, 3: the window reads the saved prompts file when it opens, so one opened before
/// the AI menu or the palette ever read it (a tab's "AI task on this file…" right after launch)
/// shows the file's prompts and no example; and a switch of task reads the file again when it
/// has changed since.
#[test]
fn the_saved_prompts_on_disk_are_read_when_the_window_opens_and_on_a_switch() {
    let dir = scratch("examples-on-disk");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let file = dir.join(mdedit_core::ai::PROMPTS_FILE);
    std::fs::write(
        &file,
        "# Prompts\n\n## By dish\n\nkind: parts\n\nKeep lists.\n",
    )
    .expect("saved");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    // Nothing has read the file yet.
    assert!(a.docs.ai_parts_prompts.is_empty());
    a.task_open(TaskKind::Parts, Vec::new());
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.prompts.len(), 1, "the file's prompt");
    assert_eq!(s.prompts[0].name, "By dish");
    a.compose();
    assert!(
        examples_drawn(&a).is_empty(),
        "no example over a saved prompt"
    );
    // A prompt of Edit each saved since, by another window: a switch shows it.
    std::fs::write(
        &file,
        "# Prompts\n\n## By dish\n\nkind: parts\n\nKeep lists.\n\n## Tidy\n\nKeep the meaning.\n",
    )
    .expect("saved again");
    a.task_act(Hit::Kind(TaskKind::Rewrite));
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.task, TaskKind::Rewrite);
    assert_eq!(s.prompts.len(), 1, "the prompt saved since");
    assert_eq!(s.prompts[0].name, "Tidy");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of #47, 6: File them records the instruction its plan was made with. An example
/// clicked once the plan is made fills the box, and the record still keeps the plan's.
#[test]
fn file_them_records_the_plans_instruction_not_an_example_clicked_after() {
    let dir = scratch("examples-file-record");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = dir.join("pasta.md");
    std::fs::write(&text, "# Pasta\n\nBoil it.\n").expect("pasta");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text]);
    a.docs.prefs.ai_files = mdedit_core::prefs::FilesGo::Link;
    if let Some(s) = a.task.as_mut() {
        s.files_go = mdedit_core::prefs::FilesGo::Link;
        s.dest = crate::task_ui::DestChoice::New("Recipes".to_string());
        s.new_group = Some(mdshared_ui::textfield::TextField::new());
        s.new_group.as_mut().expect("field").set_text("Recipes");
        s.instruction.set_text("By course");
    }
    a.task_new_group_commit();
    a.task_run();
    assert!(
        a.task.as_ref().expect("open").planned,
        "planned with the AI off"
    );
    a.task_act(Hit::Example(0));
    assert_eq!(
        a.task.as_ref().expect("open").instruction.text(),
        examples::of(TaskKind::File)[0]
    );
    a.task_file_write();
    assert!(a.task.is_none(), "written");
    let runs = mdedit_core::runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1, "the run's record");
    assert_eq!(runs[0].record.instruction, "By course");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of #47, 6: Write them up records the instruction its plan was made with, not an
/// example clicked into the box after it.
#[test]
fn write_them_up_records_the_plans_instruction_not_an_example_clicked_after() {
    let dir = scratch("examples-notes-record");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let shot = dir.join("Shot.png");
    std::fs::write(&shot, b"picture bytes").expect("picture");
    a.task_open(TaskKind::Notes, vec![shot]);
    if let Some(s) = a.task.as_mut() {
        s.dest = crate::task_ui::DestChoice::New("Shots".to_string());
        s.new_group = Some(mdshared_ui::textfield::TextField::new());
        s.new_group.as_mut().expect("field").set_text("Shots");
        s.notes.how_many = mdedit_core::notes_ai::HowMany::PerPicture;
        s.instruction.set_text("One note per shot");
    }
    a.task_new_group_commit();
    a.task_run();
    assert!(
        a.task
            .as_ref()
            .and_then(|s| s.notes_run.as_ref())
            .is_some_and(|r| r.arranged.is_some()),
        "the plan is made here"
    );
    a.task_act(Hit::Example(1));
    assert_eq!(
        a.task.as_ref().expect("open").instruction.text(),
        examples::of(TaskKind::Notes)[1]
    );
    a.notes_write();
    let runs = mdedit_core::runs::list_all(&dir.join("library")).0;
    assert_eq!(runs.len(), 1, "the run's record");
    assert_eq!(runs[0].record.instruction, "One note per shot");
    let _ = std::fs::remove_dir_all(&dir);
}

fn hit_of(a: &App, hit: Hit) -> mdshared_ui::gfx::Rect {
    a.task
        .as_ref()
        .expect("open")
        .hits
        .iter()
        .find(|(h, _)| *h == hit)
        .map(|(_, r)| *r)
        .expect("drawn")
}

/// Review of #47, 7: an example lit under a still pointer goes dark when the task switches or
/// the list scrolls under it: the row under the pointer is another one now.
#[test]
fn an_example_lit_under_a_still_pointer_goes_dark_on_a_switch_or_a_scroll() {
    let (mut a, _dir) = open("examples-hover", TaskKind::Parts);
    draw(&mut a, 520, 600);
    let r = hit_of(&a, Hit::Example(1));
    a.ui.mouse = (r.cx(), r.cy());
    a.task_pointer(r.cx(), r.cy());
    assert_eq!(a.task.as_ref().expect("open").hover, Some(Hit::Example(1)));
    a.task_wheel(crate::task_ui::EXAMPLE_ROW);
    let s = a.task.as_ref().expect("open");
    assert!(s.prompt_scroll > 0.0, "the list scrolled");
    assert_eq!(s.hover, None, "the row lit is not under the pointer now");
    draw(&mut a, 520, 600);
    let r = hit_of(&a, Hit::Example(2));
    a.task_pointer(r.cx(), r.cy());
    assert_eq!(a.task.as_ref().expect("open").hover, Some(Hit::Example(2)));
    a.task_act(Hit::Kind(TaskKind::Rewrite));
    assert_eq!(
        a.task.as_ref().expect("open").hover,
        None,
        "another task's list"
    );
}

/// Review of #47, 7: the destination menu takes every click on it. Its disabled line
/// ("Decide on the plan" outside Cut into notes) passes none to an example drawn under it.
#[test]
fn a_disabled_line_of_the_destination_menu_passes_no_click_under_it() {
    let (mut a, _dir) = open("examples-dest", TaskKind::File);
    a.task.as_mut().expect("open").dest_open = true;
    // A window low enough that the menu opens above its row, over the examples.
    let mut under = None;
    for h in (360..=800).rev().step_by(10) {
        draw(&mut a, 1280, h);
        let s = a.task.as_ref().expect("open");
        // Its last line is the disabled one: no hit of its own, 15 px under the last that has.
        let menu = s
            .hits
            .iter()
            .filter(|(h, _)| matches!(h, Hit::DestItem(_)))
            .map(|(_, r)| *r)
            .next_back()
            .expect("the menu's lines");
        let (x, y) = (menu.cx(), menu.bottom() + 15.0);
        if s.hits
            .iter()
            .any(|(h, r)| matches!(h, Hit::Example(_)) && r.contains(x, y))
        {
            under = Some((x, y));
            break;
        }
    }
    let (x, y) = under.expect("an example is drawn under the disabled line");
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.hit_at(x, y), Some(Hit::Popover));
    a.ui.mouse = (x, y);
    a.task_press();
    a.task_release();
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.instruction.text(), "", "no example was clicked");
    assert!(s.dest_open, "the menu stays open");
}

/// Review of #47, 8: a click on an example runs nothing and saves nothing, seen by a window that
/// would show both: the AI on, a source chosen so a run could go out, and the prompt history
/// kept. Run then, the example's text goes out and into the history as any instruction does.
#[test]
fn a_click_on_an_example_runs_and_saves_nothing_where_a_run_would_show() {
    super::ai_tests::engine();
    let dir = scratch("examples-ai-on");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.docs.prefs.ai_connection = mdedit_core::ai::Connection::ClaudeApi;
    a.docs.prefs.ai_review_preview = false;
    a.task_open(TaskKind::Parts, Vec::new());
    let source = dir.join("uncategorized.md");
    std::fs::write(&source, "# Unfiled\n\nFirst sauce.\n").expect("source");
    let note = dir.join("pasta.md");
    std::fs::write(&note, "# Pasta\n\nBoil it.\n").expect("pasta");
    a.task_add_paths(vec![source, note]);
    {
        let s = a.task.as_mut().expect("open");
        s.parts.select_source(0);
        s.recount_limit();
        assert!(
            s.ai_on && s.history_on,
            "a run and its history would both show"
        );
    }
    let history = dir.join(mdedit_core::prompt_history::FILE);
    a.task_act(Hit::Example(2));
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.instruction.text(), examples::of(TaskKind::Parts)[2]);
    assert!(!s.busy(), "nothing is asked");
    assert!(!history.exists(), "nothing goes into the history");
    assert!(
        !dir.join(mdedit_core::ai::PROMPTS_FILE).exists(),
        "nor the saved prompts"
    );
    // Run: now it goes out, and into the history.
    a.task_run();
    let kept = std::fs::read_to_string(&history).unwrap_or_default();
    assert!(
        kept.contains(examples::of(TaskKind::Parts)[2]),
        "a run keeps it: {kept:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
