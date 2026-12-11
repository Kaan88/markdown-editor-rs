//! The AI task window's prompt history (D-312): what is kept and when, per task, the file that
//! keeps it, the setting, and the list's keys, mouse and lost focus.

use super::ai_tests::engine;
use super::files_tests::{app, scratch};
use super::*;
use crate::keys::KeyName;
use crate::task_ui::{Focus, Hit, TaskKind};
use mdedit_core::ai::{Connection, PromptKind};
use mdedit_core::prompt_history::{self as history, History};
use mdshared_ui::gfx::Gfx;

/// A window over a scratch folder whose settings file is `dir/settings.ini`, with a file in it.
fn open(tag: &str, kind: TaskKind, ai: bool) -> (App, PathBuf) {
    if ai {
        engine();
    }
    let dir = scratch(tag);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    if ai {
        a.docs.prefs.ai_connection = Connection::ClaudeApi;
        a.docs.prefs.ai_review_preview = false;
    }
    a.task_open(kind, Vec::new());
    (a, dir)
}

/// File its parts, ready to run: a source and a note to file into, the source chosen.
fn ready_to_run(a: &mut App, dir: &Path) {
    let source = dir.join("uncategorized.md");
    std::fs::write(&source, "# Unfiled\n\nFirst sauce.\n").expect("source");
    let note = dir.join("pasta.md");
    std::fs::write(&note, "# Pasta\n\nBoil it.\n").expect("pasta");
    a.task_add_paths(vec![source, note]);
    let s = a.task.as_mut().expect("open");
    s.parts.select_source(0);
    s.recount_limit();
}

fn file(dir: &Path) -> PathBuf {
    dir.join(history::FILE)
}

fn kept(dir: &Path) -> History {
    History::parse(&std::fs::read_to_string(file(dir)).unwrap_or_default())
}

fn texts(h: &History, kind: PromptKind) -> Vec<String> {
    h.list(kind).iter().map(|e| e.text.clone()).collect()
}

fn type_in(a: &mut App, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        a.task_key(Some(KeyName::Char(c)), Some(&s));
    }
}

fn key(a: &mut App, name: KeyName) {
    a.task_key(Some(name), None);
}

fn alt_down(a: &mut App) {
    a.mods.alt = true;
    key(a, KeyName::Down);
    a.mods.alt = false;
}

fn shown(a: &App) -> Vec<String> {
    let s = a.task.as_ref().expect("open");
    s.history.iter().map(|e| e.text.clone()).collect()
}

fn is_open(a: &App) -> bool {
    a.task.as_ref().is_some_and(|s| s.history_open)
}

fn draw(a: &mut App, w: u32, h: u32) -> mdshared_text::Bitmap {
    let mut bm = mdshared_text::Bitmap::new(w, h);
    let mut gfx = Gfx::new();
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
    bm
}

/// Whether every pixel of `r` is the colour of its first.
fn plain(bm: &mdshared_text::Bitmap, r: mdshared_ui::gfx::Rect) -> bool {
    let (x0, y0) = (r.x.ceil() as u32, r.y.ceil() as u32);
    let (x1, y1) = (r.right().floor() as u32, r.bottom().floor() as u32);
    let at = |x: u32, y: u32| {
        let o = ((y * bm.width + x) * 4) as usize;
        bm.pixels[o..o + 3].to_vec()
    };
    let first = at(x0, y0);
    (y0..y1).all(|y| (x0..x1).all(|x| at(x, y) == first))
}

fn hit_rect(a: &App, hit: Hit) -> Option<mdshared_ui::gfx::Rect> {
    let s = a.task.as_ref()?;
    s.hits.iter().find(|(h, _)| *h == hit).map(|(_, r)| *r)
}

/// Seeds the file with these lines of `kind`, the first the newest.
fn seed(dir: &Path, kind: PromptKind, lines: &[&str]) {
    let mut h = kept(dir);
    for (i, t) in lines.iter().enumerate().rev() {
        h.record(kind, t, 1_796_126_400 - i as i64 * 86_400);
    }
    std::fs::write(file(dir), h.to_text()).expect("seed");
}

#[test]
fn an_instruction_is_kept_when_a_run_sends_it_not_while_typing() {
    let (mut a, dir) = open("hist-record", TaskKind::Parts, true);
    ready_to_run(&mut a, &dir);
    // PARTSSLOW: the test engine answers late, so the request is still out when looked at.
    type_in(&mut a, "PARTSSLOW by dish");
    assert!(!file(&dir).exists(), "nothing is kept while typing");
    a.task_run();
    assert!(a.task.as_ref().expect("open").busy(), "the run went out");
    assert_eq!(
        texts(&kept(&dir), PromptKind::Parts),
        ["PARTSSLOW by dish"],
        "kept when the run is sent"
    );
}

#[test]
fn a_run_that_sends_nothing_keeps_nothing() {
    // The AI is off: Edit each opens Settings and sends nothing.
    let (mut a, dir) = open("hist-unsent", TaskKind::Rewrite, false);
    let note = dir.join("pasta.md");
    std::fs::write(&note, "# Pasta\n\nBoil it.\n").expect("pasta");
    a.task_add_paths(vec![note]);
    type_in(&mut a, "Make it shorter");
    a.task_run();
    assert!(a.task.as_ref().is_some_and(|s| !s.busy()));
    assert!(!file(&dir).exists());
}

#[test]
fn a_repeat_moves_to_the_top_and_a_list_keeps_ten() {
    let (mut a, dir) = open("hist-dedupe", TaskKind::Rewrite, false);
    for i in 0..12 {
        a.task_history_record(TaskKind::Rewrite, &format!("p{i}"));
    }
    a.task_history_record(TaskKind::Rewrite, "p5");
    let list = texts(&kept(&dir), PromptKind::Rewrite);
    assert_eq!(list.len(), history::MAX);
    assert_eq!(list[0], "p5");
    assert_eq!(list.iter().filter(|t| *t == "p5").count(), 1);
    assert_eq!(list[1], "p11");
    assert!(
        !list.contains(&"p1".to_string()),
        "the oldest went: {list:?}"
    );
}

#[test]
fn each_task_lists_only_its_own() {
    let (mut a, dir) = open("hist-kinds", TaskKind::Parts, false);
    seed(&dir, PromptKind::Rewrite, &["a rewrite"]);
    seed(&dir, PromptKind::Parts, &["a part", "an older part"]);
    alt_down(&mut a);
    assert!(is_open(&a));
    assert_eq!(shown(&a), ["a part", "an older part"]);
    key(&mut a, KeyName::Escape);
    a.task_act(Hit::Kind(TaskKind::Rewrite));
    assert!(!is_open(&a), "a change of task closes the list");
    alt_down(&mut a);
    assert_eq!(shown(&a), ["a rewrite"]);
}

#[test]
fn a_damaged_or_huge_file_reads_as_what_it_can() {
    let (mut a, dir) = open("hist-damaged", TaskKind::Parts, false);
    let mut bytes = b"parts\t1\tstill here\n".to_vec();
    bytes.extend((0..=255u8).cycle().take(3000));
    bytes.extend(b"\nparts\tnope\tbad\nparts\n\t\t\n");
    std::fs::write(file(&dir), &bytes).expect("damaged");
    alt_down(&mut a);
    assert_eq!(shown(&a), ["still here"]);
    key(&mut a, KeyName::Escape);
    // Past the size the file is read up to, it reads as empty.
    let big = "parts\t1\tx\n".repeat(history::MAX_BYTES as usize / 9);
    std::fs::write(file(&dir), big).expect("big");
    alt_down(&mut a);
    assert!(is_open(&a));
    assert!(shown(&a).is_empty());
}

#[test]
fn with_the_setting_off_nothing_is_kept_and_the_box_has_no_button() {
    let (mut a, dir) = open("hist-off", TaskKind::Parts, true);
    ready_to_run(&mut a, &dir);
    draw(&mut a, 1000, 700);
    assert!(hit_rect(&a, Hit::HistoryButton).is_some(), "on by default");
    a.docs.prefs.ai_history = false;
    a.task_history_sync();
    draw(&mut a, 1000, 700);
    assert!(hit_rect(&a, Hit::HistoryButton).is_none());
    alt_down(&mut a);
    assert!(!is_open(&a), "Alt+Down opens nothing");
    type_in(&mut a, "PARTSSLOW by dish");
    a.task_run();
    assert!(a.task.as_ref().expect("open").busy());
    assert!(!file(&dir).exists(), "nothing kept");
}

#[test]
fn clear_this_list_empties_only_this_tasks_list() {
    let (mut a, dir) = open("hist-clear", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["a part"]);
    seed(&dir, PromptKind::Split, &["a cut"]);
    alt_down(&mut a);
    a.task_act(Hit::HistoryClear);
    assert!(shown(&a).is_empty());
    let h = kept(&dir);
    assert!(h.list(PromptKind::Parts).is_empty());
    assert_eq!(texts(&h, PromptKind::Split), ["a cut"]);
}

#[test]
fn the_keys_move_fill_delete_and_close() {
    let (mut a, dir) = open("hist-keys", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one", "two", "three"]);
    alt_down(&mut a);
    assert!(is_open(&a));
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Down);
    assert_eq!(a.task.as_ref().unwrap().history_sel, Some(1));
    key(&mut a, KeyName::Up);
    key(&mut a, KeyName::Up);
    assert_eq!(
        a.task.as_ref().unwrap().history_sel,
        Some(0),
        "Up stops at the top"
    );
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Enter);
    assert!(!is_open(&a));
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.instruction.text(), "two", "Enter fills the box");
    assert!(!s.busy(), "and runs nothing");
    assert_eq!(s.focus, Focus::Instruction);
    // Delete takes the highlighted line out of the list and the file.
    alt_down(&mut a);
    key(&mut a, KeyName::Up);
    assert_eq!(
        a.task.as_ref().unwrap().history_sel,
        Some(2),
        "Up from none is the last"
    );
    key(&mut a, KeyName::Delete);
    assert_eq!(shown(&a), ["one", "two"]);
    assert_eq!(texts(&kept(&dir), PromptKind::Parts), ["one", "two"]);
    assert_eq!(
        a.task.as_ref().unwrap().instruction.text(),
        "two",
        "Delete leaves the box alone"
    );
    key(&mut a, KeyName::Escape);
    assert!(!is_open(&a), "Esc closes the list");
    assert!(a.task.is_some(), "and only the list");
    // A typed character closes it and goes to the box.
    alt_down(&mut a);
    type_in(&mut a, "!");
    assert!(!is_open(&a));
    assert_eq!(a.task.as_ref().unwrap().instruction.text(), "two!");
}

#[test]
fn the_button_and_a_line_work_with_the_mouse_and_a_press_outside_closes() {
    let (mut a, dir) = open("hist-mouse", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one", "two"]);
    draw(&mut a, 1000, 700);
    let button = hit_rect(&a, Hit::HistoryButton).expect("the button");
    let field = hit_rect(&a, Hit::Field).expect("the field");
    assert!(
        field.right() <= button.x + 0.5,
        "the field ends at the button"
    );
    let click = |a: &mut App, x: f32, y: f32| {
        a.ui.mouse = (x, y);
        a.task_press();
        a.task_release();
    };
    click(&mut a, button.cx(), button.cy());
    assert!(is_open(&a));
    draw(&mut a, 1000, 700);
    let row = hit_rect(&a, Hit::HistoryRow(1)).expect("the second line");
    assert!(row.y >= field.bottom(), "under the box");
    click(&mut a, row.cx(), row.cy());
    assert!(!is_open(&a));
    assert_eq!(a.task.as_ref().unwrap().instruction.text(), "two");
    // Open again, and a press outside it only closes it.
    click(&mut a, button.cx(), button.cy());
    draw(&mut a, 1000, 700);
    let list = hit_rect(&a, Hit::HistoryList).expect("the list");
    let before = a.task.as_ref().unwrap().focus;
    click(&mut a, list.x + 5.0, list.bottom() + 40.0);
    assert!(!is_open(&a));
    assert_eq!(a.task.as_ref().unwrap().focus, before);
    // The button closes it too.
    click(&mut a, button.cx(), button.cy());
    assert!(is_open(&a));
    click(&mut a, button.cx(), button.cy());
    assert!(!is_open(&a));
}

#[test]
fn a_lost_focus_closes_the_list_and_lets_go_of_a_press() {
    let (mut a, dir) = open("hist-focus", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one"]);
    draw(&mut a, 1000, 700);
    let button = hit_rect(&a, Hit::HistoryButton).expect("the button");
    a.ui.mouse = (button.cx(), button.cy());
    a.task_press();
    a.task_release();
    draw(&mut a, 1000, 700);
    let row = hit_rect(&a, Hit::HistoryRow(0)).expect("a line");
    a.ui.mouse = (row.cx(), row.cy());
    a.task_press();
    assert_eq!(a.task.as_ref().unwrap().pressed, Some(Hit::HistoryRow(0)));
    a.end_held();
    let s = a.task.as_ref().unwrap();
    assert!(!s.history_open);
    assert_eq!(s.pressed, None);
    // The release that comes after picks nothing.
    a.task_release();
    assert_eq!(a.task.as_ref().unwrap().instruction.text(), "");
}

#[test]
fn save_this_one_adds_a_saved_prompt_of_the_tasks_kind() {
    let (mut a, dir) = open("hist-save", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["File each line under its note"]);
    alt_down(&mut a);
    a.task_act(Hit::HistorySave);
    let saved = std::fs::read_to_string(dir.join(mdedit_core::ai::PROMPTS_FILE)).expect("saved");
    let prompts = mdedit_core::ai::parse_prompts(&saved);
    let p = prompts
        .iter()
        .find(|p| p.instruction == "File each line under its note")
        .expect("the prompt");
    assert_eq!(p.kind, PromptKind::Parts);
    let s = a.task.as_ref().unwrap();
    assert!(!s.history_open);
    assert!(
        s.prompts
            .iter()
            .any(|p| p.instruction == "File each line under its note")
    );
    assert!(
        s.notice
            .as_deref()
            .is_some_and(|n| n.starts_with("Saved as"))
    );
}

#[test]
fn the_dates_go_in_a_narrow_window() {
    let (mut a, dir) = open("hist-narrow", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one"]);
    alt_down(&mut a);
    let date_room = |a: &App| {
        let row = hit_rect(a, Hit::HistoryRow(0)).expect("a line");
        mdshared_ui::gfx::Rect::new(row.right() - 80.0, row.y + 2.0, 76.0, row.h - 4.0)
    };
    let wide = draw(&mut a, 1000, 700);
    assert!(!plain(&wide, date_room(&a)), "a wide window says when");
    let narrow = draw(&mut a, 520, 600);
    assert!(plain(&narrow, date_room(&a)), "at 520 px it does not");
    // The list is as wide as the box, its button included.
    let field = hit_rect(&a, Hit::Field).expect("field");
    let button = hit_rect(&a, Hit::HistoryButton).expect("button");
    let list = hit_rect(&a, Hit::HistoryList).expect("list");
    assert!((list.x - field.x).abs() < 0.5 && (list.right() - button.right()).abs() < 0.5);
}
