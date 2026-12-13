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
fn an_ill_formed_utf8_history_can_still_list_its_well_formed_rows() {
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
    assert!(a.task.as_ref().unwrap().notice.is_some());
}

#[test]
fn with_the_setting_off_nothing_is_kept_and_the_box_has_no_button() {
    let (mut a, dir) = open("hist-off", TaskKind::Parts, true);
    ready_to_run(&mut a, &dir);
    draw(&mut a, 1000, 700);
    assert!(hit_rect(&a, Hit::HistoryButton).is_some(), "on by default");
    // Turned off in Settings while the window is open behind it.
    a.docs.prefs.ai_history = false;
    a.task_settings_closed();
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
    let past = draw(&mut a, history_no_dates() + 1, 600);
    assert!(
        !plain(&past, date_room(&a)),
        "just over 600 px it says when"
    );
    let narrow = draw(&mut a, history_no_dates(), 600);
    assert!(plain(&narrow, date_room(&a)), "at 600 px it does not");
    let narrower = draw(&mut a, 520, 600);
    assert!(plain(&narrower, date_room(&a)), "nor at 520 px");
    // The list is as wide as the box, its button included.
    let field = hit_rect(&a, Hit::Field).expect("field");
    let button = hit_rect(&a, Hit::HistoryButton).expect("button");
    let list = hit_rect(&a, Hit::HistoryList).expect("list");
    assert!((list.x - field.x).abs() < 0.5 && (list.right() - button.right()).abs() < 0.5);
}

/// The width at and under which the list says no dates: 600 px (the mock-up said 520).
fn history_no_dates() -> u32 {
    crate::task_ui::HISTORY_NO_DATES_W as u32
}

/// A Markdown file with headings, for Cut into notes.
fn trip(dir: &Path) -> PathBuf {
    let p = dir.join("kyoto.md");
    std::fs::write(
        &p,
        "# Kyoto\n\nintro\n\n## Old town\n\nthe lanes\n\n## Hills\n\nthe view\n",
    )
    .expect("trip");
    p
}

/// Fable's review, 1: Cut into notes parks the window behind the plan before its request goes
/// out, so the run itself cannot see it; the instruction is kept once the request has gone.
#[test]
fn cut_into_notes_keeps_its_instruction_when_its_request_goes_out() {
    let (mut a, dir) = open("hist-split", TaskKind::Split, true);
    a.task_add_paths(vec![trip(&dir)]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("SPLITSLOW one note per heading");
    a.task_run();
    assert!(a.plan.is_some(), "the file's plan");
    assert!(a.ai.split.is_some(), "the request went out");
    assert_eq!(
        texts(&kept(&dir), PromptKind::Split),
        ["SPLITSLOW one note per heading"]
    );
    // The window, back from the plan, lists it under its ▾.
    a.ai.cancel_split();
    a.plan_close();
    assert!(a.task.is_some(), "the window is back");
    a.task_history_open();
    assert_eq!(shown(&a), ["SPLITSLOW one note per heading"]);
}

#[test]
fn cut_into_notes_by_hand_keeps_nothing() {
    // The AI is off: the plan opens to be cut by hand, and nothing is sent.
    let (mut a, dir) = open("hist-split-hand", TaskKind::Split, false);
    a.task_add_paths(vec![trip(&dir)]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("one note per heading");
    a.task_run();
    assert!(a.plan.is_some());
    assert!(!file(&dir).exists());
}

/// Fable's review, 3: the pointer on its way to "Save this one…" passes over the lines under
/// it; Save saves the line the keys chose, or the newest, never the last one passed over.
#[test]
fn save_with_the_mouse_saves_the_keys_line_not_the_one_passed_over() {
    let (mut a, dir) = open("hist-save-mouse", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one", "two", "three"]);
    let saved = |dir: &Path| {
        let text =
            std::fs::read_to_string(dir.join(mdedit_core::ai::PROMPTS_FILE)).unwrap_or_default();
        mdedit_core::ai::parse_prompts(&text)
            .into_iter()
            .map(|p| p.instruction)
            .filter(|t| ["one", "two", "three"].contains(&t.as_str()))
            .collect::<Vec<_>>()
    };
    let save_by_mouse = |a: &mut App| {
        draw(a, 1000, 700);
        for k in 0..3 {
            let r = hit_rect(a, Hit::HistoryRow(k)).expect("a line");
            a.ui.mouse = (r.cx(), r.cy());
            a.task_pointer(r.cx(), r.cy());
        }
        assert_eq!(
            a.task.as_ref().unwrap().hover,
            Some(Hit::HistoryRow(2)),
            "the line under the pointer lights up"
        );
        let save = hit_rect(a, Hit::HistorySave).expect("Save this one");
        a.ui.mouse = (save.cx(), save.cy());
        a.task_pointer(save.cx(), save.cy());
        a.task_press();
        a.task_release();
    };
    alt_down(&mut a);
    save_by_mouse(&mut a);
    assert_eq!(saved(&dir), ["one"], "none chosen: the newest");
    alt_down(&mut a);
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Down);
    save_by_mouse(&mut a);
    assert_eq!(saved(&dir), ["one", "two"], "the line the keys are on");
}

/// Fable's review, 4: five full lists of the longest instructions, in four-byte characters,
/// read back whole; the old 64 KB limit read them as empty.
#[test]
fn a_full_history_of_long_instructions_reads_back() {
    let (mut a, dir) = open("hist-full", TaskKind::Parts, false);
    let mut h = History::default();
    for kind in [
        PromptKind::Notes,
        PromptKind::File,
        PromptKind::Split,
        PromptKind::Rewrite,
        PromptKind::Parts,
    ] {
        for i in 0..history::MAX {
            let first = char::from_u32(0x1F600 + i as u32).unwrap_or('x');
            let text: String = std::iter::once(first)
                .chain(std::iter::repeat_n('\u{1F642}', 1999))
                .collect();
            h.record(kind, &text, i64::MIN);
        }
    }
    let text = h.to_text();
    assert!(text.len() > 64 * 1024);
    std::fs::write(file(&dir), &text).expect("full");
    alt_down(&mut a);
    assert_eq!(shown(&a).len(), history::MAX);
    // A run keeps every other list as it was.
    a.task_history_record(TaskKind::Parts, "a new one");
    let back = kept(&dir);
    assert_eq!(back.list(PromptKind::Rewrite), h.list(PromptKind::Rewrite));
    assert_eq!(texts(&back, PromptKind::Parts)[0], "a new one");
}

/// Fable's review, 7: Settings changed while the window was parked behind a plan; the window
/// that comes back has its ▾ as the setting now says.
#[test]
fn a_window_back_from_its_plan_follows_the_setting() {
    for reopen in [false, true] {
        let (mut a, dir) = open(&format!("hist-parked-{reopen}"), TaskKind::Split, false);
        a.task_add_paths(vec![trip(&dir)]);
        assert!(a.task.as_ref().unwrap().history_on);
        a.task_run();
        assert!(a.task.is_none() && a.task_parked.is_some(), "parked");
        a.docs.prefs.ai_history = false;
        if reopen {
            // "AI task…" again while the window is parked brings it back.
            a.task_open(TaskKind::Split, Vec::new());
        } else {
            a.plan_close();
        }
        let s = a.task.as_ref().expect("back");
        assert!(!s.history_on, "no ▾ (reopen: {reopen})");
    }
}

/// Fable's review, 8: files arriving close the open list.
#[test]
fn files_added_close_the_list() {
    let (mut a, dir) = open("hist-add", TaskKind::Parts, false);
    seed(&dir, PromptKind::Parts, &["one"]);
    alt_down(&mut a);
    assert!(is_open(&a));
    let note = dir.join("pasta.md");
    std::fs::write(&note, "# Pasta\n\nBoil it.\n").expect("pasta");
    a.task_add_paths(vec![note]);
    assert!(!is_open(&a));
}

/// Fable's review, 9: in a window too short for every line the list stays inside the window
/// and off the box, its foot always seen; the keys and the wheel move through the rest.
#[test]
fn a_short_window_shows_fewer_lines_and_its_foot() {
    let (mut a, dir) = open("hist-short", TaskKind::Parts, false);
    let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    seed(&dir, PromptKind::Parts, &refs);
    alt_down(&mut a);
    for (w, h) in [
        (1000u32, 700u32),
        (1000, 460),
        (1000, 400),
        (1000, 360),
        (520, 360),
    ] {
        draw(&mut a, w, h);
        assert!(
            a.task.as_ref().unwrap().history_rows >= 1,
            "{w} x {h}: a line at least"
        );
        let field = hit_rect(&a, Hit::Field).expect("the box");
        let list = hit_rect(&a, Hit::HistoryList).expect("the list");
        assert!(list.y >= 0.0 && list.bottom() <= h as f32, "{h}: {list:?}");
        assert!(
            list.bottom() <= field.y || list.y >= field.bottom(),
            "{h}: off the box: {list:?} {field:?}"
        );
        for foot in [Hit::HistorySave, Hit::HistoryClear] {
            let r = hit_rect(&a, foot).expect("the foot");
            assert!(
                r.y >= list.y && r.bottom() <= list.bottom(),
                "{h}: {foot:?}"
            );
        }
    }
    // At 400 px not all ten fit.
    draw(&mut a, 1000, 400);
    let rows = a.task.as_ref().unwrap().history_rows;
    assert!((1..10).contains(&rows), "{rows} lines");
    assert!(hit_rect(&a, Hit::HistoryRow(0)).is_some());
    assert!(hit_rect(&a, Hit::HistoryRow(9)).is_none());
    // The keys go down to the last line and the list follows them.
    for _ in 0..10 {
        key(&mut a, KeyName::Down);
    }
    draw(&mut a, 1000, 400);
    assert_eq!(a.task.as_ref().unwrap().history_sel, Some(9));
    assert!(hit_rect(&a, Hit::HistoryRow(9)).is_some());
    assert!(hit_rect(&a, Hit::HistoryRow(0)).is_none());
    // The wheel goes back up; it never moves the keys' line.
    a.task_wheel(-1000.0);
    draw(&mut a, 1000, 400);
    assert!(hit_rect(&a, Hit::HistoryRow(0)).is_some());
    assert_eq!(a.task.as_ref().unwrap().history_sel, Some(9));
    a.task_wheel(1000.0);
    draw(&mut a, 1000, 400);
    assert!(hit_rect(&a, Hit::HistoryRow(9)).is_some());
}

/// Fable's second review: a window too short even for the heading, the foot and one line (below
/// the 520 x 360 minimum) still shows one line, the list inside the window.
#[test]
fn a_window_too_short_for_one_line_still_shows_one_inside_it() {
    let field = mdshared_ui::gfx::Rect::new(20.0, 60.0, 600.0, 36.0);
    for win_h in [150.0, 120.0, 60.0] {
        let place = crate::task_ui::history_place(field, 10, 0, win_h);
        assert_eq!(place.rows, 1, "{win_h}");
        assert!(place.rect.y >= 8.0, "{win_h}: {place:?}");
        if win_h >= 8.0 + place.rect.h + 8.0 {
            assert!(place.rect.bottom() <= win_h - 8.0, "{win_h}: {place:?}");
        }
    }
    // With room, nothing changes: all ten under the box.
    let place = crate::task_ui::history_place(field, 10, 0, 800.0);
    assert_eq!((place.rows, place.first), (10, 0));
    assert_eq!(place.rect.y, field.bottom() + 4.0);
}

/// Fable's second review: the wheel moves a line for each line's height of movement, halves
/// added up; and the line lit under the pointer is let go when the lines slide under it.
#[test]
fn the_wheel_adds_up_halves_and_lets_go_of_the_lit_line() {
    let (mut a, dir) = open("hist-wheel", TaskKind::Parts, false);
    let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    seed(&dir, PromptKind::Parts, &refs);
    alt_down(&mut a);
    draw(&mut a, 1000, 400);
    let row = hit_rect(&a, Hit::HistoryRow(1)).expect("a line");
    a.ui.mouse = (row.cx(), row.cy());
    a.task_pointer(row.cx(), row.cy());
    assert_eq!(a.task.as_ref().unwrap().hover, Some(Hit::HistoryRow(1)));
    let half = crate::task_ui::HISTORY_ROW_H / 2.0;
    a.task_wheel(half);
    assert_eq!(a.task.as_ref().unwrap().history_top, 0, "half a line");
    assert_eq!(a.task.as_ref().unwrap().hover, Some(Hit::HistoryRow(1)));
    a.task_wheel(half);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.history_top, 1, "two halves are a line");
    assert_eq!(s.hover, None, "the line that slid away is not left lit");
}

/// Fable's second review: a resize that changes how many lines fit keeps the keys' line in
/// view, without a key pressed.
#[test]
fn a_resize_keeps_the_keys_line_in_view() {
    let (mut a, dir) = open("hist-resize", TaskKind::Parts, false);
    let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    seed(&dir, PromptKind::Parts, &refs);
    alt_down(&mut a);
    draw(&mut a, 1000, 700);
    for _ in 0..10 {
        key(&mut a, KeyName::Down);
    }
    assert_eq!(a.task.as_ref().unwrap().history_sel, Some(9));
    assert_eq!(a.task.as_ref().unwrap().history_top, 0, "all ten fit");
    draw(&mut a, 1000, 400);
    assert!(
        hit_rect(&a, Hit::HistoryRow(9)).is_some(),
        "the keys' line is still seen"
    );
}

/// Fable's second review: Cut into notes with the AI on, its request refused before it goes
/// (an outline too long for one request), keeps nothing.
#[test]
fn cut_into_notes_refused_before_its_request_keeps_nothing() {
    let (mut a, dir) = open("hist-split-long", TaskKind::Split, true);
    let p = dir.join("long.md");
    let mut text = String::from("# Long\n\n");
    // Past the outline's size even as headings alone.
    let words = "a heading long enough that a few thousand of them are past the outline's size";
    for i in 0..3000 {
        text.push_str(&format!("## {i} {words}\n\nA line.\n\n"));
    }
    std::fs::write(&p, text).expect("long");
    a.task_add_paths(vec![p]);
    a.task
        .as_mut()
        .expect("open")
        .instruction
        .set_text("SPLITSLOW one note per heading");
    a.task_run();
    assert!(a.plan.is_some(), "the file's plan");
    assert!(a.ai.split.is_none(), "nothing went out");
    assert!(!file(&dir).exists(), "nothing kept");
}

/// Release review 1.8.0, 13: a history file too large to be one, or one that cannot be read, is
/// not taken for an empty history and written over: Clear, Delete and a run's own record leave
/// its bytes as they are, and the window says why.
#[test]
fn a_history_that_cannot_be_read_is_never_written_over() {
    let (mut a, dir) = open("hist-unread", TaskKind::Parts, false);
    let big = "parts\t1\tx\n".repeat(history::MAX_BYTES as usize / 9);
    std::fs::write(file(&dir), &big).expect("big");
    alt_down(&mut a);
    assert!(
        a.task
            .as_ref()
            .and_then(|s| s.notice.as_deref())
            .is_some_and(|n| n.contains(history::FILE)),
        "the window says the file was not read"
    );
    a.task_act(Hit::HistoryClear);
    assert_eq!(std::fs::read_to_string(file(&dir)).expect("there"), big);
    a.task_history_record(TaskKind::Parts, "a new instruction");
    assert_eq!(std::fs::read_to_string(file(&dir)).expect("there"), big);
    // A folder at its name does not read either, and is not replaced.
    std::fs::remove_file(file(&dir)).expect("removed");
    std::fs::create_dir(file(&dir)).expect("a folder");
    a.task_history_record(TaskKind::Parts, "a new instruction");
    assert!(file(&dir).is_dir());
}

#[test]
fn non_utf8_history_is_reported_and_never_reencoded() {
    let (mut a, dir) = open("hist-invalid-utf8", TaskKind::Parts, false);
    let bytes = b"parts\t1\tbad\xff text\n";
    std::fs::write(file(&dir), bytes).unwrap();
    alt_down(&mut a);
    assert!(
        a.task
            .as_ref()
            .unwrap()
            .notice
            .as_ref()
            .is_some_and(|n| n.contains("UTF-8"))
    );
    a.task_history_record(TaskKind::Parts, "a new instruction");
    a.task_act(Hit::HistoryClear);
    assert_eq!(std::fs::read(file(&dir)).unwrap(), bytes);
}

#[test]
fn updating_bom_marked_history_keeps_its_first_instruction() {
    let (mut a, dir) = open("hist-bom", TaskKind::Parts, false);
    std::fs::write(
        file(&dir),
        "\u{FEFF}parts\t1\tfirst instruction\nparts\t2\tsecond instruction\n",
    )
    .unwrap();
    a.task_history_record(TaskKind::Parts, "new instruction");
    alt_down(&mut a);
    assert_eq!(
        shown(&a),
        ["new instruction", "first instruction", "second instruction"]
    );
}

/// Release review 1.8.0, High 4: a file that grew past what the window takes after it was
/// added is not read whole when its plan is asked for: the window says it could not be read.
#[test]
fn a_file_grown_past_the_limit_since_it_was_added_is_not_read_for_its_plan() {
    let (mut a, dir) = open("hist-grown", TaskKind::Split, false);
    let p = trip(&dir);
    a.task_add_paths(vec![p.clone()]);
    let mut grown = std::fs::read(&p).expect("trip");
    grown.resize(crate::task_ui::ADD_MAX as usize + 1, b'x');
    std::fs::write(&p, &grown).expect("grown");
    a.task_split_start();
    assert!(a.plan.is_none(), "no plan is made from it");
    let said = a
        .task
        .as_ref()
        .and_then(|s| s.notice.clone())
        .unwrap_or_default();
    assert!(said.contains("could not be read"), "{said}");
}

/// Release review 1.8.0, 15: Ctrl+Z in the AI task window's instruction box undoes what was
/// typed in it, and Ctrl+Y brings it back.
#[test]
fn ctrl_z_in_the_task_windows_instruction_box_undoes_its_text() {
    let (mut a, _dir) = open("task-ctrl-z", TaskKind::Parts, false);
    type_in(&mut a, "by dish and season");
    let said = |a: &App| {
        a.task
            .as_ref()
            .expect("open")
            .instruction
            .text()
            .to_string()
    };
    assert_eq!(said(&a), "by dish and season");
    a.mods.ctrl = true;
    key(&mut a, KeyName::Char('z'));
    assert_eq!(said(&a), "by dish and ");
    key(&mut a, KeyName::Char('y'));
    a.mods = Default::default();
    assert_eq!(said(&a), "by dish and season");
}

#[test]
fn gap_bomless_utf16_history_survives_update_and_clear() {
    let (mut a, dir) = open("gap-utf16-history", TaskKind::Parts, false);
    for be in [false, true] {
        let bytes: Vec<u8> = "parts\t1\tkeep me\n"
            .encode_utf16()
            .flat_map(|u| if be { u.to_be_bytes() } else { u.to_le_bytes() })
            .collect();
        std::fs::write(file(&dir), &bytes).unwrap();
        a.task_history_record(TaskKind::Parts, "new instruction");
        alt_down(&mut a);
        assert!(
            a.task
                .as_ref()
                .unwrap()
                .notice
                .as_deref()
                .unwrap_or_default()
                .contains("UTF-16")
        );
        a.task_act(Hit::HistoryClear);
        assert_eq!(std::fs::read(file(&dir)).unwrap(), bytes);
    }
}

#[test]
fn gap_split_refuses_a_stream_at_the_source() {
    let (mut a, dir) = open("gap-split-fifo", TaskKind::Split, false);
    let path = trip(&dir);
    a.task_add_paths(vec![path.clone()]);
    crate::library_pane::test_read::with_fifo(&path, || {
        a.task_split_start();
        assert!(
            a.task
                .as_ref()
                .unwrap()
                .notice
                .as_deref()
                .unwrap_or_default()
                .contains("could not be read")
        );
        assert!(a.plan.is_none());
    });
}
#[test]
fn gap_split_request_preview_omits_a_stream() {
    let (mut a, dir) = open("gap-split-sent-fifo", TaskKind::Split, true);
    let path = trip(&dir);
    a.task_add_paths(vec![path.clone()]);
    a.task
        .as_mut()
        .unwrap()
        .instruction
        .set_text("Cut by place");
    let preview = a.task_request_text().unwrap();
    assert!(preview.contains("=== REQUEST"), "{preview}");
    crate::library_pane::test_read::with_fifo(&path, || {
        assert!(!a.task_request_text().unwrap().contains("=== REQUEST"));
    });
}
#[test]
fn gap_saved_prompts_load_refuses_a_stream() {
    let (mut a, dir) = open("gap-prompts-load", TaskKind::Parts, false);
    let path = dir.join(mdedit_core::ai::PROMPTS_FILE);
    std::fs::write(&path, mdedit_core::ai::PROMPTS_TEMPLATE).unwrap();
    a.ai_load_prompts();
    assert!(!a.docs.ai_prompts.is_empty());
    a.ai.prompts_stamp = None;
    crate::library_pane::test_read::with_fifo(&path, || {
        a.ai_load_prompts();
        assert!(a.docs.ai_prompts.is_empty());
    });
}
#[test]
fn gap_saved_prompt_append_refuses_a_stream() {
    let dir = scratch("gap-prompts-append");
    let path = dir.join(mdedit_core::ai::PROMPTS_FILE);
    std::fs::write(&path, mdedit_core::ai::PROMPTS_TEMPLATE).unwrap();
    crate::library_pane::test_read::with_fifo(&path, || {
        assert!(
            super::ai_events::save_workflow_prompt(&path, "one new instruction", PromptKind::Parts)
                .unwrap_err()
                .contains("not a regular file")
        );
    });
}

#[test]
fn r11_history_is_ordered_and_leaves_the_editor_write_barrier_idle() {
    let (mut a, dir) = open("history-worker-no-busy", TaskKind::Parts, false);
    a.split_background_in_test = true;
    let (release, stalled) = std::sync::mpsc::channel::<()>();
    let (entered, waiting) = std::sync::mpsc::channel();
    a.history_worker
        .submit(
            |_| {},
            move || {
                entered.send(()).unwrap();
                let _ = stalled.recv();
            },
            |_, ()| {},
        )
        .unwrap();
    waiting.recv_timeout(Duration::from_secs(2)).unwrap();
    a.task_history_record(TaskKind::Parts, "first instruction");
    a.task_history_record(TaskKind::Parts, "second instruction");
    assert!(!a.disk_busy());
    type_in(&mut a, "keys still work");
    assert_eq!(
        a.task.as_ref().unwrap().instruction.text(),
        "keys still work"
    );
    assert!(!file(&dir).exists());
    let (finished, ready) = std::sync::mpsc::channel();
    a.history_worker
        .submit(|_| {}, move || finished.send(()).unwrap(), |_, ()| {})
        .unwrap();
    release.send(()).unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        texts(&kept(&dir), PromptKind::Parts),
        ["second instruction", "first instruction"]
    );
}

#[test]
fn r12_exit_waits_for_an_acknowledged_history_change_without_blocking_keys() {
    let (mut a, dir) = open("history-exit-receipt", TaskKind::Parts, false);
    a.task_history_record(TaskKind::Parts, "one to clear");
    a.split_background_in_test = true;
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    a.history_worker
        .submit(
            |_| {},
            move || {
                let _ = blocked.recv();
            },
            |_, ()| {},
        )
        .unwrap();
    a.task_history_clear();
    a.request(After::Exit);
    assert!(!a.exit && a.history_exit_waiting && !a.disk_busy());
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !a.exit && Instant::now() < deadline {
        a.woken(Wake::HistoryReady);
        std::thread::yield_now();
    }
    assert!(a.exit);
    assert!(texts(&kept(&dir), PromptKind::Parts).is_empty());
}

#[test]
fn r13_a_locked_history_file_fails_then_exit_can_continue() {
    let (mut a, dir) = open("history-held-lock", TaskKind::Parts, false);
    a.task_history_record(TaskKind::Parts, "keep this");
    let lock = super::disk_scan::lock_settings_file(&file(&dir)).unwrap();
    let (held, release) = std::sync::mpsc::channel::<()>();
    let guard = std::thread::spawn(move || {
        let _ = release.recv_timeout(Duration::from_secs(7));
        drop(lock);
    });
    a.split_background_in_test = true;
    a.task_history_clear();
    a.request(After::Exit);
    let deadline = Instant::now() + Duration::from_secs(6);
    while a.history_exit_waiting && Instant::now() < deadline {
        a.woken(Wake::HistoryReady);
        std::thread::yield_now();
    }
    let timed_out_before_unlock = !a.history_exit_waiting;
    held.send(()).ok();
    guard.join().unwrap();
    assert!(
        timed_out_before_unlock,
        "Exit waited for the suspended holder"
    );
    assert!(!a.exit);
    assert!(
        a.docs
            .toast_line()
            .unwrap()
            .text
            .contains("close again to exit")
    );
    assert_eq!(texts(&kept(&dir), PromptKind::Parts), ["keep this"]);
    a.request(After::Exit);
    assert!(a.exit);
}

#[test]
fn r13_saving_from_a_departed_task_still_updates_the_shared_prompt_cache() {
    let (mut a, _) = open("history-save-stale-task", TaskKind::File, false);
    a.task_history_record(TaskKind::File, "Saved from the earlier task");
    a.task_history_open();
    assert!(!a.task.as_ref().unwrap().history.is_empty());
    a.split_background_in_test = true;
    let revision = a.prompt_cache_revision;
    a.task_history_save();
    a.task_close();
    let deadline = Instant::now() + Duration::from_secs(6);
    while a.history_worker.saves > 0 {
        assert!(Instant::now() < deadline);
        a.woken(Wake::HistoryReady);
        std::thread::yield_now();
    }
    assert_ne!(a.prompt_cache_revision, revision);
    assert!(
        a.docs
            .ai_file_prompts
            .iter()
            .any(|p| p.instruction == "Saved from the earlier task")
    );
}

#[test]
fn r14_a_late_save_snapshot_cannot_replace_a_newer_prompt_read() {
    use super::disk_scan::ReadLane;

    let (mut a, _) = open("history-save-prompt-sequence", TaskKind::File, false);
    a.task_history_record(TaskKind::File, "Saved before the external edit");
    a.task_history_open();
    a.split_background_in_test = true;
    a.task_history_save();

    let deadline = Instant::now() + Duration::from_secs(5);
    let saved = loop {
        if let Some(result) = a.history_worker.take() {
            break result;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    };
    let path = a.ai_prompts_path().unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("Saved before the external edit")
    );
    std::fs::write(path, "## External edit\nNew instruction\n").unwrap();
    a.open_settings();
    let index = a
        .workflow_reads
        .iter()
        .position(|(lane, _)| *lane == ReadLane::AiPrompts)
        .unwrap();
    a.workflow_reads.remove(index).1.wait().unwrap()(&mut a);
    assert_eq!(a.docs.ai_prompts[0].name, "External edit");
    let revision = a.prompt_cache_revision;

    saved(&mut a);
    assert_eq!(a.history_worker.saves, 0);
    assert!(a.prompt_cache_revision > revision);
    assert_eq!(a.docs.ai_prompts[0].name, "External edit");
    assert!(a.docs.ai_file_prompts.is_empty());
}

#[test]
fn r14_exit_can_leave_a_stalled_history_save_and_preserve_the_previous_session() {
    let (mut a, dir) = open("history-stalled-exit", TaskKind::Parts, false);
    a.save = true;
    let settings = dir.join("settings.ini");
    std::fs::write(&settings, "previous session").unwrap();
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    a.split_background_in_test = true;
    a.history_save_work(
        move || {
            let _ = blocked.recv_timeout(Duration::from_secs(9));
            Ok::<_, String>(())
        },
        |_, _| {},
    );
    a.request(After::Exit);
    let due = a.history_exit_due.expect("a deadline for the choice");
    assert!(!a.exit);
    a.timers(due);
    assert_eq!(
        a.docs.toast_line().unwrap().text,
        super::commands::HISTORY_EXIT_CHOICE
    );
    a.request(After::Exit);
    assert!(a.exit && a.history_worker.saves == 1);
    a.finish_session(true);
    release.send(()).ok();
    assert_eq!(
        std::fs::read_to_string(settings).unwrap(),
        "previous session"
    );
}
