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
        let mut seen = list.to_vec();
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
}
